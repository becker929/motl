# Tutorial: an HTTP server in MotL

This builds the [http_server](README.md) target step by step. It serves the files in `www` over HTTP/1.0, one connection at a time.

The finished server is about 600 lines in four modules. This tutorial shows about half of them and explains each piece. The rest is yours. Those parts are marked **Your turn**, and each comes with its signature, a description, and usually the tests it must pass. Your version doesn't have to match anyone else's. It only has to pass the tests and the checker.

You'll meet most of MotL v0.1 on the way: handles, error unions, optionals, slices, structs, choices, `match`, modules and tests.

## 0. Set up

1. In the IDE, open the menu and tap **New program**. Name it `http_server`. You get `motl.toml` and `source/main.motl`.
2. Tap **New module** three times, for `bytes`, `request` and `response`. Each becomes a file in `source/`.
3. Delete the hello-world code in `source/main.motl`. Step 1 replaces it.

`motl.toml` should read:

```toml
name = "http_server"
kind = "program"
stack_budget = 262144
lexicons = ["net"]
```

`lexicons = ["net"]` lets your names use networking words like `request`, `response` and `server`. Every name in MotL is made of words from the files in `lexicon/`. If you need a word that isn't there, define it in a `glossary.txt` next to `motl.toml`, one `word: what it means` per line.

Two buttons give you feedback:

- **Test** runs every `test` block in the package. Each test runs in its own process, so a trap fails only that test.
- **Check targets**, in the menu under the workspace, runs [check.py](../check.py) with all three compilers. It starts your server, sends it 14 requests and a silent client, and prints PASS or FAIL for each, with what it got and what it wanted. The output is under **Jobs**.

Run is less useful here. The server never exits, so the IDE stops it after 10 seconds, and nothing has connected to it in that time. To try it by hand on the Mac, copy the fixtures into the package and run it from a shell:

```bash
cp -R ~/Desktop/motl/targets/http_server/fixtures/* ~/Desktop/motl/workspace/http_server/
```

```bash
cd ~/Desktop/motl/workspace/http_server && python3 -I ../../tools/motl.py run .
```

Then `curl -i http://127.0.0.1:8089/` from another shell.

## 1. A server that says one thing

The first version answers every request with `404 Not Found`. Put this in `source/main.motl`:

```motl
constant localhost: [4]u8 = [127, 0, 0, 1];
constant reply: [86]u8 = bytes_of("HTTP/1.0 404 Not Found\u{d}\nContent-Type: text/plain\u{d}\nContent-Length: 14\u{d}\n\u{d}\n404 Not Found\n");

function main() {
    mutable server: listener = tcp_listen(localhost, 8089, 16) else failure {
        print("can't listen on 127.0.0.1:8089\n");
        exit(add(as(i64, failure), 1));
    }
    while true {
        mutable peer: connection = tcp_accept(inout server) else _ {
            continue;
        }
        answer(inout peer);
        connection_close(sink peer) else _ {
            continue;
        }
    }
    listener_close(sink server) else _ {
        return;
    }
}

function answer(inout peer: connection) {
    mutable buffer: [4096]u8 = fill(0);
    let got: u64 = connection_read(inout peer, inout buffer[0..4096], 5000) else _ {
        return;
    }
    _ = got;
    let sent: u64 = connection_write(inout peer, reply[0..86], 5000) else _ {
        return;
    }
    _ = sent;
}
```

Tap **Check targets**. Two cases pass: "a missing file" and "a folder". Everything else fails, and the FAIL lines show you what each request expects.

Here's what's going on.

**Errors are handled where they happen.** `tcp_listen` returns a `listener` or fails with a `net_error`. The `else failure { ... }` clause runs on failure, with `failure` bound to the error. The block must leave: by `return`, `fail`, `break`, `continue` or `exit`. Leave off the `else` and you get:

```
error: unhandled_error at src/main.motl:25:20: `connection_read` can fail with `net_error`, and this call doesn't handle it.
```

Write `else _ { ... }` when you don't need the error. `exit(add(as(i64, failure), 1))` turns the error's ordinal into an exit status. `as` is the exact conversion, and choice to integer is always exact.

**Handles are move-only.** `listener` and `connection` live only in a `mutable`, and only a call can create one. You use one by passing it `inout`, and give it up by passing it `sink`. `connection_close(sink peer)` consumes `peer`, and the compiler checks that every handle is consumed exactly once on every path. That's why `listener_close` comes after a loop that never ends. The compiler doesn't reason about `while true`, and nothing is silent, so the handle has to be closed at the end of its block. Delete those three lines and you get:

```
error: handle_not_closed at src/main.motl:18:1: `server` is still open here, where it goes out of reach.
```

Look at `answer`'s early `return`s too. `answer` borrows the connection `inout` and never closes it, so it can leave on any path. Closing happens in exactly one place, in `main`. The rest of the server keeps that shape.

**A failed accept or close doesn't end the server.** `continue` goes back to the top of the loop. The `listener` was only borrowed by `tcp_accept`, so it's in the same state at every `continue`, and the compiler checks that too (`handle_closed_in_loop`).

**Values that come back must be used.** `connection_read` and `connection_write` return a byte count. A call statement must return nothing (`unused_result`), and a failing call must be the whole initializer of a `let` with an `else`. So you name the count and then discard it with `_ = sent;`. (The `unused_result` help suggests `_ = connection_write(...);`. That doesn't work for a call that can fail, because `_ = ...` takes no `else`. The `let` form is the one that does.)

**Strings exist only inside `print` and `bytes_of`.** `bytes_of` makes a `[N]u8` constant, and N must be exactly right. You don't have to count: write any size and the error tells you the real one.

```
error: type_mismatch at src/main.motl:2:23: `reply` is declared `[80]u8`, but its value is `[86]u8`.
```

There's no `\r` escape. The escapes are `\n`, `\t`, `\\`, `\"` and `\u{...}`, so a carriage return is `\u{d}`.

**Slices are made at the call.** `buffer[0..4096]` and `reply[0..86]` are slices: views of part of an array, half-open, `u64` positions. In MotL a slice exists only as an argument. You can't keep one in a variable or a struct. That shapes the rest of this program: positions are kept as pairs of `u64`, and slices are made from them when a function needs one.

## 2. Searching bytes

HTTP parsing is mostly looking for bytes: a space, `\r\n`, `\r\n\r\n`, `..`. That goes in `source/bytes.motl`.

```motl
// Byte searches over slices. Every position is a u64 index into the slice.

// True if needle appears in hay starting at pos.
public function has_at(haystack: []u8, position: u64, needle: []u8): bool {
    if greater(add(position, length(needle)), length(haystack)) {
        return false;
    }
    for index in 0..length(needle) {
        if not_equal(haystack[add(position, index)], needle[index]) {
            return false;
        }
    }
    return true;
}
```

- `public` makes it visible to other modules. Without it, other modules get `not_public`.
- `for index in 0..length(needle)` counts from 0 up to, but not including, `length(needle)`. The literal `0` takes the type of `length(...)`, which is `u64`. Names need at least two characters, so `index` instead of `i`.
- Indexing takes a `u64`. An index out of range traps `bounds`.

**There's no short-circuit evaluation.** `and(left, right)` always evaluates both arguments. So this traps on an empty slice, even though it looks guarded:

```motl
return and(greater(length(haystack), 0), equal(haystack[0], want));
```

That's why `has_at` checks the length first with an early `return`. Guard with an `if`, not with `and`.

Tests sit next to the code. Add these to `bytes.motl` and tap **Test**:

```motl
constant hello: [11]u8 = bytes_of("hello world");
constant world: [5]u8 = bytes_of("world");
constant letter: [1]u8 = bytes_of("o");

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
public function find(haystack: []u8, from: u64, needle: []u8): ?u64 {

public function ends_with(haystack: []u8, needle: []u8): bool {
```

`?u64` is an optional: either `some(value)` or `none`. Here's what you need for them:

- Build one with `return some(position);` or `return none;`.
- Unwrap one with `let value: u64 = maybe else { ... };`. The block runs when it's `none` and must leave.
- `is_some(maybe)` tells you which it is.
- `find` should return `none` when the needle isn't there. Don't let it read past the end.
- `ends_with` is one `has_at` call, once you've handled a needle longer than the hay.

They must pass these tests:

```motl
test "find returns the first match at or after from" {
    let first: u64 = find(hello[0..11], 0, letter[0..1]) else {
        expect(false);
        return;
    }
    expect_equal(first, 4);
    let second: u64 = find(hello[0..11], 5, letter[0..1]) else {
        expect(false);
        return;
    }
    expect_equal(second, 7);
}

test "find returns none when there is no match" {
    expect(not(is_some(find(hello[0..11], 8, letter[0..1]))));
    expect(not(is_some(find(letter[0..1], 0, world[0..5]))));
}

test "ends_with" {
    expect(ends_with(hello[0..11], world[0..5]));
    expect(not(ends_with(world[0..5], hello[0..11])));
    expect(not(ends_with(hello[0..11], letter[0..1])));
}
```

The last `find` test passes a needle longer than the hay. Make sure that's `none` and not a trap. In `find`'s loop, `add(position, length(needle))` should be compared before anything is indexed.

## 3. Reading the request

A request is a head (a request line and headers) that ends with a blank line: the bytes `\r\n\r\n`. The server reads until it sees them, at most 4096 bytes. This goes in `source/request.motl`, which uses `bytes`:

```motl
// Reading a request and parsing its first line.
use bytes;

constant blank_line: [4]u8 = bytes_of("\u{d}\n\u{d}\n");

// Reads into buf until the blank line that ends the head. Returns the
// head's length, blank line included, or none if buf filled up or the
// client closed first.
public function read_head(inout peer: connection, inout buffer: []u8): ?u64 fails net_error {
    mutable got: u64 = 0;
    while less(got, length(buffer)) {
        let count: u64 = connection_read(inout peer, inout buffer[got..length(buffer)], 5000) else read_failure {
            fail read_failure;
        }
        if equal(count, 0) {
            return none;
        }
        got = add(got, count);
        let found: u64 = bytes.find(buffer[0..got], 0, blank_line[0..4]) else {
            continue;
        }
        return some(add(found, 4));
    }
    return none;
}
```

- `use bytes;` makes the module available as `bytes`, and its `public` items as `bytes.find`. A `use` that nothing mentions is an error (`unused_use`), so the `use` line won't compile until `bytes.find` appears below it.
- **The result is `?u64 fails net_error`.** It has three outcomes, and the caller handles each one. A network error comes through `fail`. A full buffer or an early close comes back as `none`. A complete head comes back as `some(length)`.
- `inout buffer: []u8` is a slice the function may write into. The caller's array changes. `buffer[got..length(buffer)]` hands `connection_read` the part not yet filled.
- `fail read_failure;` passes the error on. You can't write `else { fail; }` or let it pass silently. Every error is named where it goes.
- `let found ... else { continue; }` unwraps an optional. If there's no blank line yet, it reads more.

## 4. Parsing the request line

The first line is `METHOD SP PATH SP VERSION CRLF`. The parser doesn't copy anything. It records where the path is:

```motl
constant crlf: [2]u8 = bytes_of("\u{d}\n");
constant space: [1]u8 = bytes_of(" ");
constant slash: [1]u8 = bytes_of("/");
constant get_word: [3]u8 = bytes_of("GET");
constant http_10: [8]u8 = bytes_of("HTTP/1.0");
constant http_11: [8]u8 = bytes_of("HTTP/1.1");

// The request line, as positions in the buffer it was read into.
public struct request_line {
    is_get: bool,
    path_low: u64,
    path_high: u64
}

// Parses METHOD SP PATH SP VERSION CRLF at the start of head. none if the
// line doesn't have that shape or the path doesn't start with a slash.
public function parse_request_line(head: []u8): ?request_line {
    let line_end: u64 = bytes.find(head, 0, crlf[0..2]) else {
        return none;
    }
    let first_space: u64 = bytes.find(head[0..line_end], 0, space[0..1]) else {
        return none;
    }
    let path_low: u64 = add(first_space, 1);
    let second_space: u64 = bytes.find(head[0..line_end], path_low, space[0..1]) else {
        return none;
    }
    let version_low: u64 = add(second_space, 1);
    if not_equal(subtract(line_end, version_low), 8) {
        return none;
    }
    let is_10: bool = bytes.has_at(head, version_low, http_10[0..8]);
    let is_11: bool = bytes.has_at(head, version_low, http_11[0..8]);
    if not(or(is_10, is_11)) {
        return none;
    }
    if equal(first_space, 0) {
        return none;
    }
    if not(bytes.has_at(head, path_low, slash[0..1])) {
        return none;
    }
    let is_get: bool = and(equal(first_space, 3), bytes.has_at(head, 0, get_word[0..3]));
    return some(request_line { is_get: is_get, path_low: path_low, path_high: second_space });
}
```

- **`request_line` holds positions, not slices.** The caller makes the slice when it needs it: `buffer[line.path_low..line.path_high]`. This is the "index pairs" the brief asks for.
- A struct literal names every field, in declaration order. A field out of order is `field_order`, and a missing one is `missing_field`.
- Searching `head[0..line_end]` keeps the spaces from being found in the headers.
- The version check covers a third space too. `GET / HTTP/1.0 ` leaves 9 bytes after the second space, not 8.
- `and(equal(first_space, 3), bytes.has_at(...))` is safe without short-circuiting, because `has_at` checks its own bounds.

The tests use constants for whole requests. Count nothing: write any size and let the error tell you.

```motl
constant simple: [18]u8 = bytes_of("GET / HTTP/1.0\u{d}\n\u{d}\n");
constant posted: [38]u8 = bytes_of("POST /docs/a.txt HTTP/1.1\u{d}\nHost: x\u{d}\n\u{d}\n");
constant garbage: [11]u8 = bytes_of("GARBAGE\u{d}\n\u{d}\n");
constant no_slash: [27]u8 = bytes_of("GET index.html HTTP/1.0\u{d}\n\u{d}\n");
constant bad_version: [18]u8 = bytes_of("GET / HTTP/2.0\u{d}\n\u{d}\n");
constant extra_space: [19]u8 = bytes_of("GET / HTTP/1.0 \u{d}\n\u{d}\n");

test "parses a GET" {
    let line: request_line = parse_request_line(simple[0..18]) else {
        expect(false);
        return;
    }
    expect(line.is_get);
    expect_equal(line.path_low, 4);
    expect_equal(line.path_high, 5);
}

test "parses another method and finds its path" {
    let line: request_line = parse_request_line(posted[0..38]) else {
        expect(false);
        return;
    }
    expect(not(line.is_get));
    expect_equal(line.path_low, 5);
    expect_equal(line.path_high, 16);
}

test "rejects lines of the wrong shape" {
    expect(not(is_some(parse_request_line(garbage[0..11]))));
    expect(not(is_some(parse_request_line(no_slash[0..27]))));
    expect(not(is_some(parse_request_line(bad_version[0..18]))));
    expect(not(is_some(parse_request_line(extra_space[0..19]))));
}
```

A failing `expect_equal` prints both values and the line, like `trap: expect_equal at source/request.motl:101:5: got 6, expected 5`. To watch a test run, tap **Debug this test** under it in the Tests panel. Tap line numbers to set breakpoints, then step through.

### Your turn: `has_dot_dot`

```motl
public function has_dot_dot(path: []u8): bool {
```

True if `..` appears anywhere in the path. It's one line with `bytes.find`. Write a test for `/docs/../../secret.txt` too.

## 5. Writing the response

`source/response.motl` builds responses into byte buffers. It starts with two choices:

```motl
// Building responses: the file path, the content type and the head.
use bytes;

public choice status { ok, bad_request, not_found, not_allowed }

public choice content { html, text, png, binary }
```

A function can't return a slice, so it can't return "the text for this status". Instead each piece is written into the caller's buffer at a position, and the function returns how many bytes it wrote. `copy_bytes(inout out, position, source)` does that for a slice, and fails with `format_error.no_room` if it doesn't fit.

```motl
constant ok_text: [6]u8 = bytes_of("200 OK");
constant bad_request_text: [15]u8 = bytes_of("400 Bad Request");
constant not_found_text: [13]u8 = bytes_of("404 Not Found");
constant not_allowed_text: [22]u8 = bytes_of("405 Method Not Allowed");

// Writes the status's code and reason, like "404 Not Found", at pos.
// Returns the length written.
public function write_status(inout out: []u8, position: u64, outcome: status): u64 fails format_error {
    match outcome {
        when status.ok {
            let ok_length: u64 = copy_bytes(inout out, position, ok_text[0..6]) else _ {
                fail format_error.no_room;
            }
            return ok_length;
        }
        when status.bad_request {
            let bad_length: u64 = copy_bytes(inout out, position, bad_request_text[0..15]) else _ {
                fail format_error.no_room;
            }
            return bad_length;
        }
        when status.not_found {
            let missing_length: u64 = copy_bytes(inout out, position, not_found_text[0..13]) else _ {
                fail format_error.no_room;
            }
            return missing_length;
        }
        when status.not_allowed {
            let method_length: u64 = copy_bytes(inout out, position, not_allowed_text[0..22]) else _ {
                fail format_error.no_room;
            }
            return method_length;
        }
    }
}
```

Three things here are MotL being strict on purpose:

- **A `match` on a choice names every variant, and has no `else`.** Add a variant to `status` later and every `match` on it fails to compile (`missing_arm`) until you handle it.
- **`return copy_bytes(...) else _ { ... }` doesn't parse.** A call that can fail must be the whole initializer of a `let`, or a statement of its own. So each arm has a `let`.
- **Each arm's `let` has its own name.** A name means one thing in the whole function, even in separate blocks. Reusing one gives, for example:

```
error: shadowing at src/main.motl:6:9: `size` is already declared in this function, on line 3.
```

Since the only `format_error` is `no_room`, `else _ { fail format_error.no_room; }` reads better than binding and re-failing the error.

The head is built by moving a position along, one piece at a time:

```motl
constant version: [9]u8 = bytes_of("HTTP/1.0 ");
constant type_label: [16]u8 = bytes_of("\u{d}\nContent-Type: ");
constant length_label: [18]u8 = bytes_of("\u{d}\nContent-Length: ");
constant end_of_head: [4]u8 = bytes_of("\u{d}\n\u{d}\n");

// Writes the response head into out:
//     HTTP/1.0 STATUS\r\nContent-Type: TYPE\r\nContent-Length: N\r\n\r\n
// Returns its length.
public function write_head(inout out: []u8, outcome: status, kind: content, body_length: u64): u64 fails format_error {
    mutable position: u64 = copy_bytes(inout out, 0, version[0..9]) else _ {
        fail format_error.no_room;
    }
    let status_length: u64 = write_status(inout out, position, outcome) else _ {
        fail format_error.no_room;
    }
    position = add(position, status_length);
    let type_label_length: u64 = copy_bytes(inout out, position, type_label[0..16]) else _ {
        fail format_error.no_room;
    }
    position = add(position, type_label_length);
    let type_length: u64 = write_type(inout out, position, kind) else _ {
        fail format_error.no_room;
    }
    position = add(position, type_length);
    let length_label_length: u64 = copy_bytes(inout out, position, length_label[0..18]) else _ {
        fail format_error.no_room;
    }
    position = add(position, length_label_length);
    let digits: u64 = format_u64(inout out, position, body_length) else _ {
        fail format_error.no_room;
    }
    position = add(position, digits);
    let end_length: u64 = copy_bytes(inout out, position, end_of_head[0..4]) else _ {
        fail format_error.no_room;
    }
    return add(position, end_length);
}
```

`write_head` calls `write_type`, which you write below, so the module compiles once that exists. `format_u64` writes a number's decimal digits at a position, the same way. Passing `out` on to `write_status` with `inout` works because `out` is itself an `inout` parameter.

### Your turn: four functions in `response.motl`

```motl
public function content_type(path: []u8): content {
```

The content type from the path's extension: `.html` is `content.html`, `.txt` is `content.text`, `.png` is `content.png`, and anything else is `content.binary`. Use `bytes.ends_with`.

```motl
// Writes the content type's name at pos. Returns the length written.
public function write_type(inout out: []u8, position: u64, kind: content): u64 fails format_error {
```

Like `write_status`. The names are `text/html`, `text/plain`, `image/png` and `application/octet-stream`.

```motl
// Writes www and then the path into out, with / meaning /index.html.
// Returns the length written.
public function file_path(inout out: []u8, path: []u8): u64 fails format_error {
```

This turns the URL path into the path to open: `/docs/notes.txt` becomes `www/docs/notes.txt`, and `/` becomes `www/index.html`.

```motl
// Writes a whole error response, head and body, into out. The body is the
// status and a newline, like "404 Not Found\n". Returns its length.
public function write_error(inout out: []u8, outcome: status): u64 fails format_error {
```

Build the body in a small local buffer first, with `write_status` and a newline, so you know its length. Then write the head with that length, then copy the body after it.

These tests check all four. They use one helper, `same`, that's worth keeping:

```motl
constant root: [1]u8 = bytes_of("/");
constant notes: [15]u8 = bytes_of("/docs/notes.txt");
constant notes_path: [18]u8 = bytes_of("www/docs/notes.txt");
constant index_full: [14]u8 = bytes_of("www/index.html");
constant logo: [9]u8 = bytes_of("/logo.png");
constant folder: [5]u8 = bytes_of("/docs");
constant ok_head: [66]u8 = bytes_of("HTTP/1.0 200 OK\u{d}\nContent-Type: text/html\u{d}\nContent-Length: 1234\u{d}\n\u{d}\n");
constant missing: [86]u8 = bytes_of("HTTP/1.0 404 Not Found\u{d}\nContent-Type: text/plain\u{d}\nContent-Length: 14\u{d}\n\u{d}\n404 Not Found\n");

function same(left: []u8, right: []u8): bool {
    return and(equal(length(left), length(right)), bytes.has_at(left, 0, right));
}

test "the root means index.html" {
    mutable out: [64]u8 = fill(0);
    let out_length: u64 = file_path(inout out[0..64], root[0..1]) else _ {
        expect(false);
        return;
    }
    expect(same(out[0..out_length], index_full[0..14]));
}

test "a path goes under www" {
    mutable out: [64]u8 = fill(0);
    let out_length: u64 = file_path(inout out[0..64], notes[0..15]) else _ {
        expect(false);
        return;
    }
    expect(same(out[0..out_length], notes_path[0..18]));
}

test "a path that doesn't fit fails" {
    mutable out: [8]u8 = fill(0);
    let out_length: u64 = file_path(inout out[0..8], notes[0..15]) else failure {
        expect(equal(failure, format_error.no_room));
        return;
    }
    _ = out_length;
    expect(false);
}

test "content types come from the extension" {
    expect(equal(content_type(index_full[0..14]), content.html));
    expect(equal(content_type(notes[0..15]), content.text));
    expect(equal(content_type(logo[0..9]), content.png));
    expect(equal(content_type(folder[0..5]), content.binary));
}

test "writes a 200 head" {
    mutable out: [128]u8 = fill(0);
    let head_length: u64 = write_head(inout out[0..128], status.ok, content.html, 1234) else _ {
        expect(false);
        return;
    }
    expect(same(out[0..head_length], ok_head[0..66]));
}

test "writes a whole error response" {
    mutable out: [128]u8 = fill(0);
    let reply_length: u64 = write_error(inout out[0..128], status.not_found) else _ {
        expect(false);
        return;
    }
    expect(same(out[0..reply_length], missing[0..86]));
}
```

`mutable out: [64]u8 = fill(0);` makes an array with every byte 0. `fill` takes its size from the declared type.

## 6. Serving files

Back in `source/main.motl`. Replace `answer` and the `reply` constant with the real thing. `main` stays as it was in step 1, except it calls `serve(inout peer);`. Its `use` lines go at the top:

```motl
// A static file server: HTTP/1.0 on 127.0.0.1:8089, files from ./www.
use request;
use response;
```

`serve` reads the request and hands it to `respond`. `respond` follows the brief's table from top to bottom. Each check that fails sends an error and returns, and `main` closes the connection.

```motl
// Reads one request and answers it. A client that fails or times out gets
// no reply; main closes the connection either way.
function serve(inout peer: connection) {
    mutable buffer: [4096]u8 = fill(0);
    let head: ?u64 = request.read_head(inout peer, inout buffer[0..4096]) else _ {
        return;
    }
    respond(inout peer, buffer[0..4096], head);
}

// Answers the request in buf. Any failure just ends the reply.
function respond(inout peer: connection, buffer: []u8, head: ?u64) {
    let head_length: u64 = head else {
        send_error(inout peer, response.status.bad_request);
        return;
    }
    let line: request.request_line = request.parse_request_line(buffer[0..head_length]) else {
        send_error(inout peer, response.status.bad_request);
        return;
    }
    if request.has_dot_dot(buffer[line.path_low..line.path_high]) {
        send_error(inout peer, response.status.bad_request);
        return;
    }
    if not(line.is_get) {
        send_error(inout peer, response.status.not_allowed);
        return;
    }
    mutable path: [1024]u8 = fill(0);
    let path_length: u64 = response.file_path(inout path[0..1024], buffer[line.path_low..line.path_high]) else _ {
        send_error(inout peer, response.status.not_found);
        return;
    }
    let size: u64 = file_size(path[0..path_length]) else _ {
        send_error(inout peer, response.status.not_found);
        return;
    }
    mutable out: [256]u8 = fill(0);
    let kind: response.content = response.content_type(path[0..path_length]);
    let out_length: u64 = response.write_head(inout out[0..256], response.status.ok, kind, size) else _ {
        return;
    }
    send_all(inout peer, out[0..out_length]) else _ {
        return;
    }
    send_file(inout peer, path[0..path_length], size) else _ {
        return;
    }
}
```

- `send_error`, `send_all` and `send_file` are yours, below. The package compiles once they exist.
- `read_head`'s three outcomes are handled in two places. A network error (a silent client times out) ends the connection with no reply. `none` reaches `respond`, which sends a 400.
- `respond` takes `buffer` as a plain `[]u8`, because it only reads it. The caller's `mutable` is passed as a slice.
- Types and variants from another module are written `request.request_line` and `response.status.bad_request`.
- `buffer[line.path_low..line.path_high]` is where the index pairs become a slice again.
- Folders need no special case. Opening one fails with `file_error.is_directory`, which becomes a 404 like any failed open.

The header needs `Content-Length` before the body is sent. v0.1 has no `stat`, so `file_size` counts by reading the file once:

```motl
// Counts a file's bytes by reading it to the end. MotL v0.1 has no stat.
function file_size(path: []u8): u64 fails file_error {
    mutable input: file = file_open_read(path) else open_failure {
        fail open_failure;
    }
    mutable chunk: [4096]u8 = fill(0);
    mutable total: u64 = 0;
    while true {
        let got: u64 = file_read(inout input, inout chunk[0..4096]) else read_failure {
            file_close(sink input) else _ {
                fail read_failure;
            }
            fail read_failure;
        }
        if equal(got, 0) {
            break;
        }
        total = add(total, got);
    }
    file_close(sink input) else close_failure {
        fail close_failure;
    }
    return total;
}
```

Read the `file_read` failure branch slowly. `input` is still open there, so it has to be closed before the function fails. Closing can fail too, and that needs its own `else`. Either way, the function then fails with the read error, the one that matters. The compiler would reject any version that leaks `input`. The three error names are different because they're all in one function.

### Your turn: `send_all`, `send_error` and `send_file`

```motl
function send_all(inout peer: connection, bytes: []u8) fails net_error {
```

Write all of `bytes` with `connection_write`, with a 5000 ms timeout, and pass any error on. (`connection_write` already loops until every byte is written. This wrapper is here so callers have no count to discard.)

```motl
function send_error(inout peer: connection, outcome: response.status) {
```

Build the response with `response.write_error` into a local buffer and send it. If anything fails, just return.

```motl
// Sends at most size bytes of the file, so the body matches the
// Content-Length already sent even if the file grew.
function send_file(inout peer: connection, path: []u8, size: u64) fails ...
```

Open the file again and send it in chunks. The loop has the same shape as `file_size`, but there are now two handles. `input` is yours to close on every path. `peer` belongs to `main`. And there are two kinds of failure, `file_error` and `net_error`, and one function can fail with only one choice. Declare a choice of your own for it, like `choice send_failure { file, net }`, and fail with its variants.

When those compile, tap **Check targets**. Every case should pass but one:

```
FAIL a request over 4096 bytes: [Errno 54] Connection reset by peer
```

## 7. The reset

The server did reply `400 Bad Request` to the oversized request. The client never saw it.

The client sent more than 5000 bytes, and the server read only 4096. Closing a TCP socket with unread bytes still waiting makes the OS send a reset (RST) instead of a normal close. When the reset arrives, the client's side can throw away the reply that was already sent. The brief doesn't mention this, and MotL can't catch it. It's TCP's behavior, not a type error.

It isn't only oversized requests. A client can send bytes after the blank line, like a body on a GET, and a 200 reply gets reset the same way. ([fuzz_http.py](../fuzz_http.py) found that one.)

The fix is to read and drop what's left before every close. That should take a moment, not seconds. The client has usually finished sending and closed its side, and then `connection_read` returns 0 right away.

### Your turn: `drain`

```motl
// Reads and drops what the client sent that wasn't read, until it closes
// its side, goes quiet for 100 milliseconds, or 2 seconds pass.
function drain(inout peer: connection) {
```

Call it at the end of `serve`, after `respond`. Every reply is then followed by a drain, whatever `respond` sent. A client that failed or timed out returns earlier and never drains. It got no reply, so there's nothing to lose, and draining would only give a trickling client 2 more seconds.

Some hints:

- Stop when `connection_read` returns 0, or fails. With a 100 ms timeout, failing usually means the client went quiet.
- Bound it by time, not by a count of reads. A client trickling a body in small pieces can outlast any fixed number of reads. Take a deadline with `clock_monotonic_nanoseconds()`, as in step 8.
- Reuse one scratch buffer for every read.

Check targets again. All 15 cases should pass with all three compilers.

Then fuzz it. The checker sends 15 fixed requests. The fuzzer generates thousands: mutated request lines, paths near the length limits, heads that end right at byte 4096, requests split into tiny pieces, bursts of connections, clients that hang up or reset. It compares every response with a model of the brief:

```bash
python3 -I targets/fuzz_http.py workspace/http_server -n 5000
```

Add `--compiler ocaml` or `--compiler rust` for the other builds, and `--slow` for the trickling clients of step 8. A failure prints the request and saves it to `fuzz-http-failure.bin`.

## 8. Your turn: a real deadline

The brief says to read the request "for up to 5 seconds". `read_head` waits up to 5 seconds per read. A client that sends one byte every 4 seconds would hold the server forever, and nobody else gets served. Make the 5 seconds a total:

- `clock_monotonic_nanoseconds()` returns nanoseconds as a `u64`. Take a deadline before the loop: `add(clock_monotonic_nanoseconds(), 5000000000)`.
- Before each read, work out the milliseconds left. If none are left, `fail net_error.timed_out;`. A function can fail with any variant of its error choice, not just ones it received.
- `connection_read` takes the timeout as `u32`, so convert with `as(u32, ...)`. `as` traps if the value doesn't fit, and it always fits here. Round up, because a timeout of 0 means "wait forever".

The checker's silent client still passes. To see the difference by hand, run the server and type a request slowly into `nc 127.0.0.1 8089`.

## 9. Done

When Check targets passes everywhere, you've written a server where every error is handled where it happens, every handle is closed on every path, and no buffer can overflow. The compiler checked the first two. Bounds checks trap on the third.

One more thing is worth doing while it's fresh. Write down where MotL got in your way: the repeated `let` names in `match` arms, `_ = sent;`, counting bytes for constants, making a choice just to merge two errors. The design doc says v0.2 relaxes rules based on evidence from writing these targets, and your notes are that evidence.

A complete reference solution, which passes the checker with all three compilers, is in `~/_agent_scratch/motl-tutorial/http_server`, outside the repo. Look only once you're done, or truly stuck.
