# Tutorial: an HTTP server in MotL

This builds the [http_server](README.md) target step by step. It serves the files in `www` over HTTP/1.0, one connection at a time.

The finished server is about 570 lines in four modules. This tutorial shows about half of them and explains each piece. The rest is yours. Those parts are marked **Your turn**, and each comes with its signature, a description, and usually the tests it must pass. Your version doesn't have to match anyone else's. It only has to pass the tests and the checker.

You'll meet most of MotL v0.1 on the way: handles, error unions, optionals, slices, structs, enums, `match`, modules and tests.

## 0. Set up

1. In the IDE, open the menu and tap **New program**. Name it `http_server`. You get `motl.toml` and `src/main.motl`.
2. Tap **New module** three times, for `bytes`, `request` and `response`. Each becomes a file in `src/`.
3. Delete the hello-world code in `src/main.motl`. Step 1 replaces it.

`motl.toml` should read:

```toml
name = "http_server"
kind = "program"
stack_budget = 262144
```

Two buttons give you feedback:

- **Test** runs every `test` block in the package. Each test runs in its own process, so a trap fails only that test.
- **Check targets**, in the menu under the workspace, runs [check.py](../check.py) with all three compilers. It starts your server, sends it 17 requests and a silent client, and prints PASS or FAIL for each, with what it got and what it wanted. The output is under **Jobs**.

Run is less useful here. The server never exits, so the IDE stops it after 10 seconds, and nothing has connected to it in that time. To try it by hand on the Mac, copy the fixtures into the package and run it from a shell:

```bash
cp -R ~/Desktop/motl/targets/http_server/fixtures/* ~/Desktop/motl/workspace/http_server/
```

```bash
cd ~/Desktop/motl/workspace/http_server && python3 -I ../../tools/motl.py run .
```

Then `curl -i http://127.0.0.1:8089/` from another shell.

## 1. A server that says one thing

The first version answers every request with `404 Not Found`. Put this in `src/main.motl`:

```motl
const localhost: [4]u8 = [127, 0, 0, 1];
const reply: [86]u8 = bytes_of("HTTP/1.0 404 Not Found\u{d}\nContent-Type: text/plain\u{d}\nContent-Length: 14\u{d}\n\u{d}\n404 Not Found\n");

fn main() {
    var server: listener = tcp_listen(localhost, 8089, 16) else err {
        print("can't listen on 127.0.0.1:8089\n");
        exit(add(as(i64, err), 1));
    }
    while true {
        var peer: conn = tcp_accept(inout server) else _ {
            continue;
        }
        answer(inout peer);
        conn_close(sink peer, 2000) else _ {
            continue;
        }
    }
    listener_close(sink server) else _ {
        return;
    }
}

fn answer(inout peer: conn) {
    var buf: [4096]u8 = fill(0);
    let got: u64 = conn_read(inout peer, inout buf[0..4096], 5000) else _ {
        return;
    }
    _ = got;
    let sent: u64 = conn_write(inout peer, reply[0..86], 5000) else _ {
        return;
    }
    _ = sent;
}
```

Tap **Check targets**. Five cases pass, the ones whose answer is 404. Everything else fails, and the FAIL lines show you what each request expects.

Here's what's going on.

**Errors are handled where they happen.** `tcp_listen` returns a `listener` or fails with a `net_error`. The `else err { ... }` clause runs on failure, with `err` bound to the error. The block must leave: by `return`, `fail`, `break`, `continue` or `exit`. Leave off the `else` and you get:

```
error: unhandled_error at src/main.motl:25:20: `conn_read` can fail with `net_error`, and this call doesn't handle it.
```

Write `else _ { ... }` when you don't need the error. `exit(add(as(i64, err), 1))` turns the error's ordinal into an exit status. `as` is the exact conversion, and enum to integer is always exact.

**Handles are move-only.** `listener` and `conn` live only in a `var`, and only a call can create one. You use one by passing it `inout`, and give it up by passing it `sink`. `conn_close(sink peer, 2000)` consumes `peer`, and the compiler checks that every handle is consumed exactly once on every path. That's why `listener_close` comes after a loop that never ends. The compiler doesn't reason about `while true`, and nothing is silent, so the handle has to be closed at the end of its block. Delete those three lines and you get:

```
error: handle_not_closed at src/main.motl:18:1: `server` is still open here, where it goes out of reach.
```

The `2000` is how long `conn_close` may wait for the client to finish, in milliseconds. Step 7 explains why closing a connection needs one.

Look at `answer`'s early `return`s too. `answer` borrows the connection `inout` and never closes it, so it can leave on any path. Closing happens in exactly one place, in `main`. The rest of the server keeps that shape.

**A failed accept or close doesn't end the server.** `continue` goes back to the top of the loop. The `listener` was only borrowed by `tcp_accept`, so it's in the same state at every `continue`, and the compiler checks that too (`handle_closed_in_loop`).

**Values that come back must be used.** `conn_read` and `conn_write` return a byte count. A call statement must return nothing (`unused_result`), and a failing call must be the whole initializer of a `let` with an `else`. So you name the count and then discard it with `_ = sent;`. (The `unused_result` help suggests `_ = conn_write(...);`. That doesn't work for a call that can fail, because `_ = ...` takes no `else`. The `let` form is the one that does.)

**Strings exist only inside `print` and `bytes_of`.** `bytes_of` makes a `[N]u8` constant, and N must be exactly right. You don't have to count: write any size and the error tells you the real one.

```
error: type_mismatch at src/main.motl:2:23: `reply` is declared `[80]u8`, but its value is `[86]u8`.
```

There's no `\r` escape. The escapes are `\n`, `\t`, `\\`, `\"` and `\u{...}`, so a carriage return is `\u{d}`.

**Slices are made at the call.** `buf[0..4096]` and `reply[0..86]` are slices: views of part of an array, half-open, `u64` positions. In MotL a slice exists only as an argument. You can't keep one in a variable or a struct. That shapes the rest of this program: positions are kept as pairs of `u64`, and slices are made from them when a function needs one.

## 2. Searching bytes

HTTP parsing is mostly looking for bytes: a space, `\r\n`, `\r\n\r\n`, `..`. That goes in `src/bytes.motl`.

```motl
// Byte searches over slices. Every position is a u64 index into the slice.

// True if needle appears in hay starting at pos.
pub fn has_at(hay: []u8, pos: u64, needle: []u8): bool {
    if gt(add(pos, len(needle)), len(hay)) {
        return false;
    }
    for ii in 0..len(needle) {
        if ne(hay[add(pos, ii)], needle[ii]) {
            return false;
        }
    }
    return true;
}
```

- `pub` makes it visible to other modules. Without it, other modules get `not_public`.
- `for ii in 0..len(needle)` counts from 0 up to, but not including, `len(needle)`. The literal `0` takes the type of `len(...)`, which is `u64`. Names need at least two characters, so `ii` instead of `i`.
- Indexing takes a `u64`. An index out of range traps `bounds`.

**There's no short-circuit evaluation.** `and(aa, bb)` always evaluates both arguments. So this traps on an empty slice, even though it looks guarded:

```motl
return and(gt(len(hay), 0), eq(hay[0], want));
```

That's why `has_at` checks the length first with an early `return`. Guard with an `if`, not with `and`.

Tests sit next to the code. Add these to `bytes.motl` and tap **Test**:

```motl
const hello: [11]u8 = bytes_of("hello world");
const world: [5]u8 = bytes_of("world");
const oo: [1]u8 = bytes_of("o");

test "has_at matches at a position" {
    expect(has_at(hello[0..11], 6, world[0..5]));
    expect(not(has_at(hello[0..11], 5, world[0..5])));
}

test "has_at is false past the end" {
    expect(not(has_at(hello[0..11], 8, world[0..5])));
}
```

### Your turn: `find` and `ends_with`

Write these two in `bytes.motl`:

```motl
// The first position at or after from where needle appears in hay.
pub fn find(hay: []u8, from: u64, needle: []u8): ?u64 {

pub fn ends_with(hay: []u8, needle: []u8): bool {
```

`?u64` is an optional: either `some(value)` or `none`. Here's what you need for them:

- Build one with `return some(pos);` or `return none;`.
- Unwrap one with `let value: u64 = maybe else { ... };`. The block runs when it's `none` and must leave.
- `is_some(maybe)` tells you which it is.
- `find` should return `none` when the needle isn't there. Don't let it read past the end.
- `ends_with` is one `has_at` call, once you've handled a needle longer than the hay.

They must pass these tests:

```motl
test "find returns the first match at or after from" {
    let first: u64 = find(hello[0..11], 0, oo[0..1]) else {
        expect(false);
        return;
    }
    expect_eq(first, 4);
    let second: u64 = find(hello[0..11], 5, oo[0..1]) else {
        expect(false);
        return;
    }
    expect_eq(second, 7);
}

test "find returns none when there is no match" {
    expect(not(is_some(find(hello[0..11], 8, oo[0..1]))));
    expect(not(is_some(find(oo[0..1], 0, world[0..5]))));
}

test "ends_with" {
    expect(ends_with(hello[0..11], world[0..5]));
    expect(not(ends_with(world[0..5], hello[0..11])));
    expect(not(ends_with(hello[0..11], oo[0..1])));
}
```

The last `find` test passes a needle longer than the hay. Make sure that's `none` and not a trap. In `find`'s loop, `add(pos, len(needle))` should be compared before anything is indexed.

## 3. Reading the request

A request is a head (a request line and headers) that ends with a blank line: the bytes `\r\n\r\n`. The server reads until it sees them, at most 4096 bytes. This goes in `src/request.motl`, which uses `bytes`:

```motl
// Reading a request and parsing its first line.
use bytes;

const blank_line: [4]u8 = bytes_of("\u{d}\n\u{d}\n");

// Reads into buf until the blank line that ends the head. Returns the
// head's length, blank line included, or none if buf filled up or the
// client closed first.
pub fn read_head(inout peer: conn, inout buf: []u8): ?u64 fails net_error {
    var got: u64 = 0;
    while lt(got, len(buf)) {
        let count: u64 = conn_read(inout peer, inout buf[got..len(buf)], 5000) else read_err {
            fail read_err;
        }
        if eq(count, 0) {
            return none;
        }
        got = add(got, count);
        let found: u64 = bytes.find(buf[0..got], 0, blank_line[0..4]) else {
            continue;
        }
        return some(add(found, 4));
    }
    return none;
}
```

- `use bytes;` makes the module available as `bytes`, and its `pub` items as `bytes.find`. A `use` that nothing mentions is an error (`unused_use`), so the `use` line won't compile until `bytes.find` appears below it.
- **The result is `?u64 fails net_error`.** It has three outcomes, and the caller handles each one. A network error comes through `fail`. A full buffer or an early close comes back as `none`. A complete head comes back as `some(length)`.
- `inout buf: []u8` is a slice the function may write into. The caller's array changes. `buf[got..len(buf)]` hands `conn_read` the part not yet filled.
- `fail read_err;` passes the error on. You can't write `else { fail; }` or let it pass silently. Every error is named where it goes.
- `let found ... else { continue; }` unwraps an optional. If there's no blank line yet, it reads more.

## 4. Parsing the request line

The first line is `METHOD SP PATH SP VERSION CRLF`. The parser doesn't copy anything. It records where the path is:

```motl
const crlf: [2]u8 = bytes_of("\u{d}\n");
const space: [1]u8 = bytes_of(" ");
const slash: [1]u8 = bytes_of("/");
const get_word: [3]u8 = bytes_of("GET");
const http_10: [8]u8 = bytes_of("HTTP/1.0");
const http_11: [8]u8 = bytes_of("HTTP/1.1");

// The request line, as positions in the buffer it was read into.
pub struct request_line {
    is_get: bool,
    path_lo: u64,
    path_hi: u64
}

// Parses METHOD SP PATH SP VERSION CRLF at the start of head. none if the
// line doesn't have that shape or the path doesn't start with a slash.
pub fn parse_request_line(head: []u8): ?request_line {
    let line_end: u64 = bytes.find(head, 0, crlf[0..2]) else {
        return none;
    }
    let first_space: u64 = bytes.find(head[0..line_end], 0, space[0..1]) else {
        return none;
    }
    let path_lo: u64 = add(first_space, 1);
    let second_space: u64 = bytes.find(head[0..line_end], path_lo, space[0..1]) else {
        return none;
    }
    let version_lo: u64 = add(second_space, 1);
    if ne(sub(line_end, version_lo), 8) {
        return none;
    }
    let is_10: bool = bytes.has_at(head, version_lo, http_10[0..8]);
    let is_11: bool = bytes.has_at(head, version_lo, http_11[0..8]);
    if not(or(is_10, is_11)) {
        return none;
    }
    if eq(first_space, 0) {
        return none;
    }
    if not(bytes.has_at(head, path_lo, slash[0..1])) {
        return none;
    }
    let is_get: bool = and(eq(first_space, 3), bytes.has_at(head, 0, get_word[0..3]));
    return some(request_line { is_get: is_get, path_lo: path_lo, path_hi: second_space });
}
```

- **`request_line` holds positions, not slices.** The caller makes the slice when it needs it: `buf[line.path_lo..line.path_hi]`. This is the "index pairs" the brief asks for.
- A struct literal names every field, in declaration order. A field out of order is `field_order`, and a missing one is `missing_field`.
- Searching `head[0..line_end]` keeps the spaces from being found in the headers.
- The version check covers a third space too. `GET / HTTP/1.0 ` leaves 9 bytes after the second space, not 8.
- `and(eq(first_space, 3), bytes.has_at(...))` is safe without short-circuiting, because `has_at` checks its own bounds.

The tests use constants for whole requests. Count nothing: write any size and let the error tell you.

```motl
const simple: [18]u8 = bytes_of("GET / HTTP/1.0\u{d}\n\u{d}\n");
const posted: [38]u8 = bytes_of("POST /docs/a.txt HTTP/1.1\u{d}\nHost: x\u{d}\n\u{d}\n");
const garbage: [11]u8 = bytes_of("GARBAGE\u{d}\n\u{d}\n");
const no_slash: [27]u8 = bytes_of("GET index.html HTTP/1.0\u{d}\n\u{d}\n");
const bad_version: [18]u8 = bytes_of("GET / HTTP/2.0\u{d}\n\u{d}\n");
const extra_space: [19]u8 = bytes_of("GET / HTTP/1.0 \u{d}\n\u{d}\n");

test "parses a GET" {
    let line: request_line = parse_request_line(simple[0..18]) else {
        expect(false);
        return;
    }
    expect(line.is_get);
    expect_eq(line.path_lo, 4);
    expect_eq(line.path_hi, 5);
}

test "parses another method and finds its path" {
    let line: request_line = parse_request_line(posted[0..38]) else {
        expect(false);
        return;
    }
    expect(not(line.is_get));
    expect_eq(line.path_lo, 5);
    expect_eq(line.path_hi, 16);
}

test "rejects lines of the wrong shape" {
    expect(not(is_some(parse_request_line(garbage[0..11]))));
    expect(not(is_some(parse_request_line(no_slash[0..27]))));
    expect(not(is_some(parse_request_line(bad_version[0..18]))));
    expect(not(is_some(parse_request_line(extra_space[0..19]))));
}
```

A failing `expect_eq` prints both values and the line, like `trap: expect_eq at src/request.motl:101:5: got 6, expected 5`. To watch a test run, tap **Debug this test** under it in the Tests panel. Tap line numbers to set breakpoints, then step through.

### Your turn: `has_dot_dot`

```motl
pub fn has_dot_dot(path: []u8): bool {
```

True if `..` appears anywhere in the path. It's one line with `bytes.find`. Write a test for `/docs/../../secret.txt` too.

## 5. Writing the response

`src/response.motl` builds responses into byte buffers. It starts with two enums:

```motl
// Building responses: the file path, the content type and the head.
use bytes;

pub enum status { ok, bad_request, not_found, not_allowed }

pub enum content { html, text, png, binary }
```

A function can't return a slice, so it can't return "the text for this status". Instead each piece is written into the caller's buffer at a position, and the function returns how many bytes it wrote. `copy_bytes(inout out, pos, src)` does that for a slice, and fails with `format_error.no_room` if it doesn't fit.

```motl
const ok_text: [6]u8 = bytes_of("200 OK");
const bad_request_text: [15]u8 = bytes_of("400 Bad Request");
const not_found_text: [13]u8 = bytes_of("404 Not Found");
const not_allowed_text: [22]u8 = bytes_of("405 Method Not Allowed");

// Writes the status's code and reason, like "404 Not Found", at pos.
// Returns the length written.
pub fn write_status(inout out: []u8, pos: u64, st: status): u64 fails format_error {
    match st {
        when status.ok {
            let ok_len: u64 = copy_bytes(inout out, pos, ok_text[0..6]) else _ {
                fail format_error.no_room;
            }
            return ok_len;
        }
        when status.bad_request {
            let bad_len: u64 = copy_bytes(inout out, pos, bad_request_text[0..15]) else _ {
                fail format_error.no_room;
            }
            return bad_len;
        }
        when status.not_found {
            let missing_len: u64 = copy_bytes(inout out, pos, not_found_text[0..13]) else _ {
                fail format_error.no_room;
            }
            return missing_len;
        }
        when status.not_allowed {
            let method_len: u64 = copy_bytes(inout out, pos, not_allowed_text[0..22]) else _ {
                fail format_error.no_room;
            }
            return method_len;
        }
    }
}
```

Three things here are MotL being strict on purpose:

- **A `match` on an enum names every variant, and has no `else`.** Add a variant to `status` later and every `match` on it fails to compile (`missing_arm`) until you handle it.
- **`return copy_bytes(...) else _ { ... }` doesn't parse.** A call that can fail must be the whole initializer of a `let`, or a statement of its own. So each arm has a `let`.
- **Each arm's `let` has its own name.** A name means one thing in the whole function, even in separate blocks. Reusing one gives, for example:

```
error: shadowing at src/main.motl:6:9: `size` is already declared in this function, on line 3.
```

Since the only `format_error` is `no_room`, `else _ { fail format_error.no_room; }` reads better than binding and re-failing the error.

The head is built by moving a position along, one piece at a time:

```motl
const version: [9]u8 = bytes_of("HTTP/1.0 ");
const type_label: [16]u8 = bytes_of("\u{d}\nContent-Type: ");
const length_label: [18]u8 = bytes_of("\u{d}\nContent-Length: ");
const end_of_head: [4]u8 = bytes_of("\u{d}\n\u{d}\n");

// Writes the response head into out:
//     HTTP/1.0 STATUS\r\nContent-Type: TYPE\r\nContent-Length: N\r\n\r\n
// Returns its length.
pub fn write_head(inout out: []u8, st: status, kind: content, body_len: u64): u64 fails format_error {
    var pos: u64 = copy_bytes(inout out, 0, version[0..9]) else _ {
        fail format_error.no_room;
    }
    let status_len: u64 = write_status(inout out, pos, st) else _ {
        fail format_error.no_room;
    }
    pos = add(pos, status_len);
    let type_label_len: u64 = copy_bytes(inout out, pos, type_label[0..16]) else _ {
        fail format_error.no_room;
    }
    pos = add(pos, type_label_len);
    let type_len: u64 = write_type(inout out, pos, kind) else _ {
        fail format_error.no_room;
    }
    pos = add(pos, type_len);
    let length_label_len: u64 = copy_bytes(inout out, pos, length_label[0..18]) else _ {
        fail format_error.no_room;
    }
    pos = add(pos, length_label_len);
    let digits: u64 = format_u64(inout out, pos, body_len) else _ {
        fail format_error.no_room;
    }
    pos = add(pos, digits);
    let end_len: u64 = copy_bytes(inout out, pos, end_of_head[0..4]) else _ {
        fail format_error.no_room;
    }
    return add(pos, end_len);
}
```

`write_head` calls `write_type`, which you write below, so the module compiles once that exists. `format_u64` writes a number's decimal digits at a position, the same way. Passing `out` on to `write_status` with `inout` works because `out` is itself an `inout` parameter.

### Your turn: four functions in `response.motl`

```motl
pub fn content_type(path: []u8): content {
```

The content type from the path's extension: `.html` is `content.html`, `.txt` is `content.text`, `.png` is `content.png`, and anything else is `content.binary`. Use `bytes.ends_with`.

```motl
// Writes the content type's name at pos. Returns the length written.
pub fn write_type(inout out: []u8, pos: u64, kind: content): u64 fails format_error {
```

Like `write_status`. The names are `text/html`, `text/plain`, `image/png` and `application/octet-stream`.

```motl
// Writes the name to open under www for a URL path: the path without its
// first slash, with / meaning index.html. Returns the length written.
pub fn page_name(inout out: []u8, path: []u8): u64 fails format_error {
```

This turns the URL path into the name `file_open_under` takes in step 6: `/docs/notes.txt` becomes `docs/notes.txt`, and `/` becomes `index.html`. A slice of a slice parameter, like `path[1..len(path)]`, is still a slice.

```motl
// Writes a whole error response, head and body, into out. The body is the
// status and a newline, like "404 Not Found\n". Returns its length.
pub fn write_error(inout out: []u8, st: status): u64 fails format_error {
```

Build the body in a small local buffer first, with `write_status` and a newline, so you know its length. Then write the head with that length, then copy the body after it.

These tests check all four. They use one helper, `same`, that's worth keeping:

```motl
const root: [1]u8 = bytes_of("/");
const notes: [15]u8 = bytes_of("/docs/notes.txt");
const notes_name: [14]u8 = bytes_of("docs/notes.txt");
const index_full: [10]u8 = bytes_of("index.html");
const logo: [9]u8 = bytes_of("/logo.png");
const folder: [5]u8 = bytes_of("/docs");
const ok_head: [66]u8 = bytes_of("HTTP/1.0 200 OK\u{d}\nContent-Type: text/html\u{d}\nContent-Length: 1234\u{d}\n\u{d}\n");
const missing: [86]u8 = bytes_of("HTTP/1.0 404 Not Found\u{d}\nContent-Type: text/plain\u{d}\nContent-Length: 14\u{d}\n\u{d}\n404 Not Found\n");

fn same(aa: []u8, bb: []u8): bool {
    return and(eq(len(aa), len(bb)), bytes.has_at(aa, 0, bb));
}

test "the root means index.html" {
    var out: [64]u8 = fill(0);
    let out_len: u64 = page_name(inout out[0..64], root[0..1]) else _ {
        expect(false);
        return;
    }
    expect(same(out[0..out_len], index_full[0..10]));
}

test "a path loses its first slash" {
    var out: [64]u8 = fill(0);
    let out_len: u64 = page_name(inout out[0..64], notes[0..15]) else _ {
        expect(false);
        return;
    }
    expect(same(out[0..out_len], notes_name[0..14]));
}

test "a path that doesn't fit fails" {
    var out: [8]u8 = fill(0);
    let out_len: u64 = page_name(inout out[0..8], notes[0..15]) else err {
        expect(eq(err, format_error.no_room));
        return;
    }
    _ = out_len;
    expect(false);
}

test "content types come from the extension" {
    expect(eq(content_type(index_full[0..10]), content.html));
    expect(eq(content_type(notes[0..15]), content.text));
    expect(eq(content_type(logo[0..9]), content.png));
    expect(eq(content_type(folder[0..5]), content.binary));
}

test "writes a 200 head" {
    var out: [128]u8 = fill(0);
    let head_len: u64 = write_head(inout out[0..128], status.ok, content.html, 1234) else _ {
        expect(false);
        return;
    }
    expect(same(out[0..head_len], ok_head[0..66]));
}

test "writes a whole error response" {
    var out: [128]u8 = fill(0);
    let reply_len: u64 = write_error(inout out[0..128], status.not_found) else _ {
        expect(false);
        return;
    }
    expect(same(out[0..reply_len], missing[0..86]));
}
```

`var out: [64]u8 = fill(0);` makes an array with every byte 0. `fill` takes its size from the declared type.

## 6. Serving files

Back in `src/main.motl`. Replace `answer` and the `reply` constant with the real thing. Its `use` lines and two constants go at the top:

```motl
// A static file server: HTTP/1.0 on 127.0.0.1:8089, files from ./www.
use request;
use response;

const localhost: [4]u8 = [127, 0, 0, 1];
const www: [3]u8 = bytes_of("www");
```

`serve` reads the request and hands it to `respond`. It returns whether the client got a reply, which step 7 uses. `respond` follows the brief's table from top to bottom. Each check that fails sends an error and returns, and `main` closes the connection.

```motl
// Reads one request and answers it. Returns false if the client failed or
// timed out before sending a whole head, so it got no reply.
fn serve(inout peer: conn): bool {
    var buf: [4096]u8 = fill(0);
    let head: ?u64 = request.read_head(inout peer, inout buf[0..4096]) else _ {
        return false;
    }
    respond(inout peer, buf[0..4096], head);
    return true;
}

// Answers the request in buf. Any failure just ends the reply.
fn respond(inout peer: conn, buf: []u8, head: ?u64) {
    let head_len: u64 = head else {
        send_error(inout peer, response.status.bad_request);
        return;
    }
    let line: request.request_line = request.parse_request_line(buf[0..head_len]) else {
        send_error(inout peer, response.status.bad_request);
        return;
    }
    if request.has_dot_dot(buf[line.path_lo..line.path_hi]) {
        send_error(inout peer, response.status.bad_request);
        return;
    }
    if not(line.is_get) {
        send_error(inout peer, response.status.not_allowed);
        return;
    }
    var name: [1024]u8 = fill(0);
    let name_len: u64 = response.page_name(inout name[0..1024], buf[line.path_lo..line.path_hi]) else _ {
        send_error(inout peer, response.status.not_found);
        return;
    }
    var input: file = file_open_under(www[0..3], name[0..name_len]) else _ {
        send_error(inout peer, response.status.not_found);
        return;
    }
    let size: u64 = file_size(inout input) else _ {
        file_close(sink input) else _ {
            return;
        }
        send_error(inout peer, response.status.not_found);
        return;
    }
    var out: [256]u8 = fill(0);
    let kind: response.content = response.content_type(name[0..name_len]);
    let out_len: u64 = response.write_head(inout out[0..256], response.status.ok, kind, size) else _ {
        file_close(sink input) else _ {
            return;
        }
        return;
    }
    send_all(inout peer, out[0..out_len]) else _ {
        file_close(sink input) else _ {
            return;
        }
        return;
    }
    send_body(inout peer, inout input, size) else _ {
        file_close(sink input) else _ {
            return;
        }
        return;
    }
    file_close(sink input) else _ {
        return;
    }
}
```

- `send_error`, `send_all` and `send_body` are yours, below. The package compiles once they exist.
- `read_head`'s three outcomes are handled in two places. A network error (a silent client times out) means no reply, and `serve` returns `false`. `none` reaches `respond`, which sends a 400.
- `respond` takes `buf` as a plain `[]u8`, because it only reads it. The caller's `var` is passed as a slice.
- Types and variants from another module are written `request.request_line` and `response.status.bad_request`.
- `buf[line.path_lo..line.path_hi]` is where the index pairs become a slice again.
- **`input` is closed on every path out of `respond`.** Count them: after `file_size`, `write_head`, `send_all` and `send_body` fail, and at the end. Closing can fail too, and that needs its own `else`. Delete any one of those `file_close` calls and the compiler names the line where `input` leaks.

**Why `file_open_under`, not `file_open_read`.** `file_open_read("www/" + path)` would pass the checker's `..` cases and still be wrong in three ways. An earlier version of this tutorial used it, and [fuzz_http.py](../fuzz_http.py) found all three:

- A symbolic link inside `www` that points outside it, like `escape.txt -> ../secret.txt`, served `secret.txt`. The `..` check only sees the request, not the disk.
- A FIFO named `pipe.txt` in `www` hung the whole server. Opening a FIFO waits for a writer, forever.
- This Mac's volume ignores case, so `/INDEX.HTML` opened `index.html` and was served as `application/octet-stream`.

`file_open_under(root, name)` never leaves `root`. It matches every name byte for byte against the names on disk, refuses symbolic links (`is_link`), and refuses anything that isn't a regular file without opening it (`not_regular`, `is_directory`). Folders need no special case: they fail with `is_directory`, which becomes a 404 like any failed open. `file_size` reads the length from the open file, so the file is opened once.

### Your turn: `send_all`, `send_error` and `send_body`

```motl
fn send_all(inout peer: conn, bytes: []u8) fails net_error {
```

Write all of `bytes` with `conn_write`, with a 5000 ms timeout, and pass any error on. (`conn_write` already loops until every byte is written. This wrapper is here so callers have no count to discard.)

```motl
fn send_error(inout peer: conn, st: response.status) {
```

Build the response with `response.write_error` into a local buffer and send it. If anything fails, just return.

```motl
// Sends at most size bytes of the file, so the body matches the
// Content-Length already sent even if the file grew.
fn send_body(inout peer: conn, inout input: file, size: u64) fails ...
```

Read `input` in chunks with `file_read` and send each with `send_all`, until `size` bytes are sent or the file ends. Both handles are borrowed `inout`, so neither is yours to close. But there are two kinds of failure, `file_error` and `net_error`, and one function can fail with only one enum. Declare an enum of your own for it, like `enum send_failure { file, net }`, and fail with its variants.

Then change one line in `main`. `serve` returns a `bool` now, and a result can't be dropped:

```motl
        let replied: bool = serve(inout peer);
        _ = replied;
```

When it compiles, tap **Check targets**. All 18 cases should pass. Step 7 is about the one thing they can't see.

## 7. Closing a connection

`main` still closes every connection with `conn_close(sink peer, 2000)`. That's right for a client that got a reply, and wrong for one that didn't.

**What `conn_close` does.** It sends the end of data, then reads and drops whatever the client sent that the server never read, until the client closes its side. It waits at most the linger time, here 2000 ms. Only then does it close the socket.

The reading matters. A plain OS close with unread bytes still waiting doesn't end the connection cleanly: it sends a reset, and the client can throw away the reply it was already sent. An earlier version of this tutorial hit exactly that. The 400 for a request over 4096 bytes never arrived, and neither did a 200 for a GET with bytes after its blank line. You had to write a `drain` function to fix it, and the first two versions of `drain` were still wrong. MotL's rule is that nothing is silent, so the runtime now does this itself, and the time limit is an argument you can see.

**What `conn_abort` does.** It resets the connection at once, with no waiting. That's right for a client that never got a reply, like one that went silent for 5 seconds. There's nothing to protect. And lingering hands a client that ignores the end of data 2 more seconds of a server that serves one connection at a time.

### Your turn: close or abort

Replace the two lines from step 6 with an `if` on `replied`. Close the connection with `conn_close` if the client got a reply, and abort it with `conn_abort` if it didn't. `conn_abort` can't fail, so it takes no `else`.

The compiler checks the shape. Each branch must consume `peer` exactly once, or you get `handle_maybe_closed` at the `if`.

The checker can't tell the two apart, but the fuzzer can. It sends thousands of generated requests and compares every response with a model of the brief. That includes mutated request lines, paths near the length limits, links, FIFOs, wrong-case names, heads that end right at byte 4096, requests split into tiny pieces, bursts of connections, and clients that hang up or reset. `--slow` adds clients that trickle a byte every 1.2 seconds. Each must be dropped at 5 seconds, and dropped for good: the fuzzer keeps the dropped client's socket open and times the next request.

```bash
python3 -I targets/fuzz_http.py workspace/http_server -n 5000 --slow
```

Before your change, that next request waits 2 seconds. `conn_close` sent the end of data, but the dropped client ignored it, so the server sat out the whole linger time with nobody else served. After your change, it waits for nothing. Add `--compiler ocaml` or `--compiler rust` for the other builds. A failure prints the request and saves it to `fuzz-http-failure.bin`.

## 8. Your turn: a real deadline

The brief says to read the request "for up to 5 seconds". `read_head` waits up to 5 seconds per read. A client that sends one byte every 4 seconds would hold the server forever, and nobody else gets served. Make the 5 seconds a total:

- `clock_mono_ns()` returns nanoseconds as a `u64`. Take a deadline before the loop: `add(clock_mono_ns(), 5000000000)`.
- Before each read, work out the milliseconds left. If none are left, `fail net_error.timed_out;`. A function can fail with any variant of its error enum, not just ones it received.
- `conn_read` takes the timeout as `u32`, so convert with `as(u32, ...)`. `as` traps if the value doesn't fit, and it always fits here. Round up, because a timeout of 0 means "wait forever".

The checker's silent client still passes. To see the difference by hand, run the server and type a request slowly into `nc 127.0.0.1 8089`.

## 9. Done

When Check targets passes everywhere, you've written a server where every error is handled where it happens, every handle is closed on every path, and no buffer can overflow. The compiler checked the first two. Bounds checks trap on the third.

One more thing is worth doing while it's fresh. Write down where MotL got in your way: the repeated `let` names in `match` arms, `_ = sent;`, counting bytes for constants, making an enum just to merge two errors, closing `input` on five paths. The design doc says v0.2 relaxes rules based on evidence from writing these targets, and your notes are that evidence.

A complete reference solution, which passes the checker with all three compilers, is in `~/_agent_scratch/motl-tutorial/http_server`, outside the repo. Look only once you're done, or truly stuck.
