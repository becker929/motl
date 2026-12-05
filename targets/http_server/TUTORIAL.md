# Tutorial: an HTTP server in MotL

This builds the [http_server](README.md) target step by step. It serves the files in `www` over HTTP/1.0, one connection at a time.

The finished server is about 600 lines in four modules. This tutorial shows about half of them and explains each piece. The rest is yours. Those parts are marked **Your turn**, and each comes with its signature, a description, and usually the tests it must pass. Your version doesn't have to match anyone else's. It only has to pass the tests and the checker.

You'll meet most of MotL v0.2 on the way: handles, error unions, optionals, slices, structs, choices, `match`, modules and tests.

## 0. Set up

1. In the IDE, open the menu and tap **New program**. Name it `http_server`. You get `motl.toml` and `src/main.motl`.
2. Tap **New module** three times, for `bytes`, `request` and `response`. Each becomes a file in `src/`.
3. Delete the hello-world code in `src/main.motl`. Step 1 replaces it.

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

The first version answers every request with `404 Not Found`. Put this in `src/main.motl`:

```motl
constant localhost: array 4 of u8 = array(127, 0, 0, 1);

constant reply: array 86 of u8 = bytes_of(text: "HTTP/1.0 404 Not Found\u{d}\nContent-Type: text/plain\u{d}\nContent-Length: 14\u{d}\n\u{d}\n404 Not Found\n");

function main
    mutable server: listener = tcp_listen(address: localhost, port: 8089, backlog: 16) else as failure
        print(text: "can't listen on 127.0.0.1:8089\n");
        exit(code: add(left: convert failure to i64, right: 1));
    end else
    while true do
        mutable peer: connection = tcp_accept(server: inout server) else
            continue;
        end else
        answer(peer: inout peer);
        connection_close(peer: sink peer) else
            continue;
        end else
    end while
    listener_close(server: sink server) else
        return;
    end else
end function

function answer takes inout peer: connection
    mutable buffer: array 4096 of u8 = fill(value: 0);
    let got: u64 = connection_read(peer: inout peer, buffer: inout buffer from 0 to 4096, timeout_milliseconds: 5000) else
        return;
    end else
    _ = got;
    let sent: u64 = connection_write(peer: inout peer, bytes: reply from 0 to 86, timeout_milliseconds: 5000) else
        return;
    end else
    _ = sent;
end function
```

Tap **Check targets**. Two cases pass: "a missing file" and "a folder". Everything else fails, and the FAIL lines show you what each request expects.

Here's what's going on.

**Errors are handled where they happen.** `tcp_listen` returns a `listener` or fails with a `net_error`. The `else as failure` clause runs on failure, with `failure` bound to the error, and closes with `end else`. Its statements must leave: by `return`, `fail`, `break`, `continue` or `exit`. Leave off the `else` and you get:

```
error: unhandled_error at src/main.motl:25:20: `connection_read` can fail with `net_error`, and this call doesn't handle it.
```

Write `else` alone when you don't need the error. `exit(code: add(left: convert failure to i64, right: 1))` turns the error's ordinal into an exit status. `convert` is the exact conversion, and choice to integer is always exact.

**Handles are move-only.** `listener` and `connection` live only in a `mutable`, and only a call can create one. You use one by passing it `inout`, and give it up by passing it `sink`. `connection_close(sink peer)` consumes `peer`, and the compiler checks that every handle is consumed exactly once on every path. That's why `listener_close` comes after a loop that never ends. The compiler doesn't reason about `while true`, and nothing is silent, so the handle has to be closed at the end of its block. Delete those three lines and you get:

```
error: handle_not_closed at src/main.motl:18:1: `server` is still open here, where it goes out of reach.
```

Look at `answer`'s early `return`s too. `answer` borrows the connection `inout` and never closes it, so it can leave on any path. Closing happens in exactly one place, in `main`. The rest of the server keeps that shape.

**A failed accept or close doesn't end the server.** `continue` goes back to the top of the loop. The `listener` was only borrowed by `tcp_accept`, so it's in the same state at every `continue`, and the compiler checks that too (`handle_closed_in_loop`).

**Values that come back must be used.** `connection_read` and `connection_write` return a byte count. A call statement must return nothing (`unused_result`), and a failing call must be the whole initializer of a `let` with an `else`. So you name the count and then discard it with `_ = sent;`. (The `unused_result` help suggests `_ = connection_write(...);`. That doesn't work for a call that can fail, because `_ = ...` takes no `else`. The `let` form is the one that does.)

**Strings exist only inside `print` and `bytes_of`.** `bytes_of` makes an `array N of u8` constant, and N must be exactly right. You don't have to count: write any size and the error tells you the real one.

```
error: type_mismatch at src/main.motl:2:23: `reply` is declared `[80]u8`, but its value is `[86]u8`.
```

There's no `\r` escape. The escapes are `\n`, `\t`, `\\`, `\"` and `\u{...}`, so a carriage return is `\u{d}`.

**Slices are made at the call.** `buffer from 0 to 4096` and `reply from 0 to 86` are slices: views of part of an array, half-open, `u64` positions. In MotL a slice exists only as an argument. You can't keep one in a variable or a struct. That shapes the rest of this program: positions are kept as pairs of `u64`, and slices are made from them when a function needs one.

## 2. Searching bytes

HTTP parsing is mostly looking for bytes: a space, `\r\n`, `\r\n\r\n`, `..`. That goes in `src/bytes.motl`.

```motl
// Byte searches over slices. Every position is a u64 index into the slice.
// True if needle appears in hay starting at pos.
public function has_at takes haystack: slice of u8, position: u64, needle: slice of u8 returns bool
    if greater(left: add(left: position, right: length(values: needle)), right: length(values: haystack)) then
        return false;
    end if
    for index in 0 to length(values: needle) do
        if not_equal(left: haystack at add(left: position, right: index), right: needle at index) then
            return false;
        end if
    end for
    return true;
end function
```

- `public` makes it visible to other modules. Without it, other modules get `not_public`.
- `for index in 0 to length(values: needle) do` counts from 0 up to, but not including, `length(values: needle)`. The literal `0` takes the type of `length(...)`, which is `u64`. Names need at least two characters, so `index` instead of `i`.
- Indexing takes a `u64`. An index out of range traps `bounds`.

**There's no short-circuit evaluation.** `and(left: ..., right: ...)` always evaluates both arguments. So this traps on an empty slice, even though it looks guarded:

```motl
return and(left: greater(left: length(values: haystack), right: 0), right: equal(left: haystack at 0, right: want));
```

That's why `has_at` checks the length first with an early `return`. Guard with an `if`, not with `and`.

Tests sit next to the code. Add these to `bytes.motl` and tap **Test**:

```motl
constant hello: array 11 of u8 = bytes_of(text: "hello world");

constant world: array 5 of u8 = bytes_of(text: "world");

constant letter: array 1 of u8 = bytes_of(text: "o");

test "has_at matches at a position"
    expect(condition: has_at(haystack: hello from 0 to 11, position: 6, needle: world from 0 to 5));
    expect(condition: not(value: has_at(haystack: hello from 0 to 11, position: 5, needle: world from 0 to 5)));
end test

test "has_at is false past the end"
    expect(condition: not(value: has_at(haystack: hello from 0 to 11, position: 8, needle: world from 0 to 5)));
end test
```

### Your turn: `find` and `ends_with`

Write these two in `bytes.motl`:

```motl
// The first position at or after start where needle appears in haystack.
public function find takes haystack: slice of u8, start: u64, needle: slice of u8 returns optional u64

public function ends_with takes haystack: slice of u8, needle: slice of u8 returns bool
```

`optional u64` is an optional: either `some value` or `none`. Here's what you need for them:

- Build one with `return some position;` or `return none;`.
- Unwrap one with `let value: u64 = maybe else`, its statements, and `end else`. They run when it's `none` and must leave.
- `is_some(value: maybe)` tells you which it is.
- `find` should return `none` when the needle isn't there. Don't let it read past the end.
- `ends_with` is one `has_at` call, once you've handled a needle longer than the hay.

They must pass these tests:

```motl
test "find returns the first match at or after start"
    let first: u64 = find(haystack: hello from 0 to 11, start: 0, needle: letter from 0 to 1) else
        expect(condition: false);
        return;
    end else
    expect_equal(got: first, expected: 4);
    let second: u64 = find(haystack: hello from 0 to 11, start: 5, needle: letter from 0 to 1) else
        expect(condition: false);
        return;
    end else
    expect_equal(got: second, expected: 7);
end test

test "find returns none when there is no match"
    expect(condition: not(value: is_some(value: find(haystack: hello from 0 to 11, start: 8, needle: letter from 0 to 1))));
    expect(condition: not(value: is_some(value: find(haystack: letter from 0 to 1, start: 0, needle: world from 0 to 5))));
end test

test "ends_with"
    expect(condition: ends_with(haystack: hello from 0 to 11, needle: world from 0 to 5));
    expect(condition: not(value: ends_with(haystack: world from 0 to 5, needle: hello from 0 to 11)));
    expect(condition: not(value: ends_with(haystack: hello from 0 to 11, needle: letter from 0 to 1)));
end test
```

The last `find` test passes a needle longer than the hay. Make sure that's `none` and not a trap. In `find`'s loop, `add(left: position, right: length(values: needle))` should be compared before anything is indexed.

## 3. Reading the request

A request is a head (a request line and headers) that ends with a blank line: the bytes `\r\n\r\n`. The server reads until it sees them, at most 4096 bytes. This goes in `src/request.motl`, which uses `bytes`:

```motl
// Reading a request and parsing its first line.
use bytes;

constant blank_line: array 4 of u8 = bytes_of(text: "\u{d}\n\u{d}\n");

// Reads into buf until the blank line that ends the head. Returns the
// head's length, blank line included, or none if buf filled up or the
// client closed first.
public function read_head takes inout peer: connection, inout buffer: slice of u8 returns optional u64 fails net_error
    mutable got: u64 = 0;
    while less(left: got, right: length(values: buffer)) do
        let count: u64 = connection_read(peer: inout peer, buffer: inout buffer from got to length(values: buffer), timeout_milliseconds: 5000) else as read_failure
            fail read_failure;
        end else
        if equal(left: count, right: 0) then
            return none;
        end if
        set got to add(left: got, right: count);
        let found: u64 = bytes.find(haystack: buffer from 0 to got, start: 0, needle: blank_line from 0 to 4) else
            continue;
        end else
        return some add(left: found, right: 4);
    end while
    return none;
end function
```

- `use bytes;` makes the module available as `bytes`, and its `public` items as `bytes.find`. A `use` that nothing mentions is an error (`unused_use`), so the `use` line won't compile until `bytes.find` appears below it.
- **The result is `optional u64 fails net_error`.** It has three outcomes, and the caller handles each one. A network error comes through `fail`. A full buffer or an early close comes back as `none`. A complete head comes back as `some(length)`.
- `inout buffer: slice of u8` is a slice the function may write into. The caller's array changes. `buffer from got to length(values: buffer)` hands `connection_read` the part not yet filled.
- `fail read_failure;` passes the error on. You can't write `fail;` with no error, or let it pass silently. Every error is named where it goes.
- `let found ... else` with `continue;` inside unwraps an optional. If there's no blank line yet, it reads more.

## 4. Parsing the request line

The first line is `METHOD SP PATH SP VERSION CRLF`. The parser doesn't copy anything. It records where the path is:

```motl
constant crlf: array 2 of u8 = bytes_of(text: "\u{d}\n");

constant space: array 1 of u8 = bytes_of(text: " ");

constant slash: array 1 of u8 = bytes_of(text: "/");

constant get_word: array 3 of u8 = bytes_of(text: "GET");

constant http_10: array 8 of u8 = bytes_of(text: "HTTP/1.0");

constant http_11: array 8 of u8 = bytes_of(text: "HTTP/1.1");

// The request line, as positions in the buffer it was read into.
public struct request_line
    is_get: bool
    path_low: u64
    path_high: u64
end struct

// Parses METHOD SP PATH SP VERSION CRLF at the start of head. none if the
// line doesn't have that shape or the path doesn't start with a slash.
public function parse_request_line takes head: slice of u8 returns optional request_line
    let line_end: u64 = bytes.find(haystack: head, start: 0, needle: crlf from 0 to 2) else
        return none;
    end else
    let first_space: u64 = bytes.find(haystack: head from 0 to line_end, start: 0, needle: space from 0 to 1) else
        return none;
    end else
    let path_low: u64 = add(left: first_space, right: 1);
    let second_space: u64 = bytes.find(haystack: head from 0 to line_end, start: path_low, needle: space from 0 to 1) else
        return none;
    end else
    let version_low: u64 = add(left: second_space, right: 1);
    if not_equal(left: subtract(left: line_end, right: version_low), right: 8) then
        return none;
    end if
    let is_10: bool = bytes.has_at(haystack: head, position: version_low, needle: http_10 from 0 to 8);
    let is_11: bool = bytes.has_at(haystack: head, position: version_low, needle: http_11 from 0 to 8);
    if not(value: or(left: is_10, right: is_11)) then
        return none;
    end if
    if equal(left: first_space, right: 0) then
        return none;
    end if
    if not(value: bytes.has_at(haystack: head, position: path_low, needle: slash from 0 to 1)) then
        return none;
    end if
    let is_get: bool = and(left: equal(left: first_space, right: 3), right: bytes.has_at(haystack: head, position: 0, needle: get_word from 0 to 3));
    return some request_line(is_get: is_get, path_low: path_low, path_high: second_space);
end function
```

- **`request_line` holds positions, not slices.** The caller makes the slice when it needs it: `buffer from line.path_low to line.path_high`. This is the "index pairs" the brief asks for.
- A struct literal names every field, in declaration order. A field out of order is `field_order`, and a missing one is `missing_field`.
- Searching `head from 0 to line_end` keeps the spaces from being found in the headers.
- The version check covers a third space too. `GET / HTTP/1.0 ` leaves 9 bytes after the second space, not 8.
- `and(left: equal(left: first_space, right: 3), right: bytes.has_at(...))` is safe without short-circuiting, because `has_at` checks its own bounds.

The tests use constants for whole requests. Count nothing: write any size and let the error tell you.

```motl
constant simple: array 18 of u8 = bytes_of(text: "GET / HTTP/1.0\u{d}\n\u{d}\n");

constant posted: array 38 of u8 = bytes_of(text: "POST /docs/a.txt HTTP/1.1\u{d}\nHost: x\u{d}\n\u{d}\n");

constant garbage: array 11 of u8 = bytes_of(text: "GARBAGE\u{d}\n\u{d}\n");

constant no_slash: array 27 of u8 = bytes_of(text: "GET index.html HTTP/1.0\u{d}\n\u{d}\n");

constant bad_version: array 18 of u8 = bytes_of(text: "GET / HTTP/2.0\u{d}\n\u{d}\n");

constant extra_space: array 19 of u8 = bytes_of(text: "GET / HTTP/1.0 \u{d}\n\u{d}\n");

test "parses a GET"
    let line: request_line = parse_request_line(head: simple from 0 to 18) else
        expect(condition: false);
        return;
    end else
    expect(condition: line.is_get);
    expect_equal(got: line.path_low, expected: 4);
    expect_equal(got: line.path_high, expected: 5);
end test

test "parses another method and finds its path"
    let line: request_line = parse_request_line(head: posted from 0 to 38) else
        expect(condition: false);
        return;
    end else
    expect(condition: not(value: line.is_get));
    expect_equal(got: line.path_low, expected: 5);
    expect_equal(got: line.path_high, expected: 16);
end test

test "rejects lines of the wrong shape"
    expect(condition: not(value: is_some(value: parse_request_line(head: garbage from 0 to 11))));
    expect(condition: not(value: is_some(value: parse_request_line(head: no_slash from 0 to 27))));
    expect(condition: not(value: is_some(value: parse_request_line(head: bad_version from 0 to 18))));
    expect(condition: not(value: is_some(value: parse_request_line(head: extra_space from 0 to 19))));
end test
```

A failing `expect_equal` prints both values and the line, like `trap: expect_equal at src/request.motl:101:5: got 6, expected 5`. To watch a test run, tap **Debug this test** under it in the Tests panel. Tap line numbers to set breakpoints, then step through.

### Your turn: `has_dot_dot`

```motl
public function has_dot_dot takes path: slice of u8 returns bool
```

True if `..` appears anywhere in the path. It's one line with `bytes.find`. Write a test for `/docs/../../secret.txt` too.

## 5. Writing the response

`src/response.motl` builds responses into byte buffers. It starts with two choices:

```motl
// Building responses: the file path, the content type and the head.
use bytes;

public choice status
    ok
    bad_request
    not_found
    not_allowed
end choice

public choice content
    html
    text
    png
    binary
end choice
```

A function can't return a slice, so it can't return "the text for this status". Instead each piece is written into the caller's buffer at a position, and the function returns how many bytes it wrote. `copy_bytes(inout out, position, source)` does that for a slice, and fails with `format_error.no_room` if it doesn't fit.

```motl
constant ok_text: array 6 of u8 = bytes_of(text: "200 OK");

constant bad_request_text: array 15 of u8 = bytes_of(text: "400 Bad Request");

constant not_found_text: array 13 of u8 = bytes_of(text: "404 Not Found");

constant not_allowed_text: array 22 of u8 = bytes_of(text: "405 Method Not Allowed");

// Writes the status's code and reason, like "404 Not Found", at pos.
// Returns the length written.
public function write_status takes inout out: slice of u8, position: u64, outcome: status returns u64 fails format_error
    match outcome
        when status.ok then
            let ok_length: u64 = copy_bytes(destination: inout out, position: position, source: ok_text from 0 to 6) else
                fail format_error.no_room;
            end else
            return ok_length;
        when status.bad_request then
            let bad_length: u64 = copy_bytes(destination: inout out, position: position, source: bad_request_text from 0 to 15) else
                fail format_error.no_room;
            end else
            return bad_length;
        when status.not_found then
            let missing_length: u64 = copy_bytes(destination: inout out, position: position, source: not_found_text from 0 to 13) else
                fail format_error.no_room;
            end else
            return missing_length;
        when status.not_allowed then
            let method_length: u64 = copy_bytes(destination: inout out, position: position, source: not_allowed_text from 0 to 22) else
                fail format_error.no_room;
            end else
            return method_length;
    end match
end function
```

Three things here are MotL being strict on purpose:

- **A `match` on a choice names every variant, and has no `else`.** Add a variant to `status` later and every `match` on it fails to compile (`missing_arm`) until you handle it.
- **`return copy_bytes(...) else` doesn't parse.** A call that can fail must be the whole initializer of a `let`, or a statement of its own. So each arm has a `let`.
- **Each arm's `let` has its own name.** A name means one thing in the whole function, even in separate blocks. Reusing one gives, for example:

```
error: shadowing at src/main.motl:6:9: `size` is already declared in this function, on line 3.
```

Since the only `format_error` is `no_room`, `else` with `fail format_error.no_room;` inside reads better than binding and re-failing the error.

The head is built by moving a position along, one piece at a time:

```motl
constant version: array 9 of u8 = bytes_of(text: "HTTP/1.0 ");

constant type_label: array 16 of u8 = bytes_of(text: "\u{d}\nContent-Type: ");

constant length_label: array 18 of u8 = bytes_of(text: "\u{d}\nContent-Length: ");

constant end_of_head: array 4 of u8 = bytes_of(text: "\u{d}\n\u{d}\n");

// Writes the response head into out:
//     HTTP/1.0 STATUS\r\nContent-Type: TYPE\r\nContent-Length: N\r\n\r\n
// Returns its length.
public function write_head takes inout out: slice of u8, outcome: status, kind: content, body_length: u64 returns u64 fails format_error
    mutable position: u64 = copy_bytes(destination: inout out, position: 0, source: version from 0 to 9) else
        fail format_error.no_room;
    end else
    let status_length: u64 = write_status(out: inout out, position: position, outcome: outcome) else
        fail format_error.no_room;
    end else
    set position to add(left: position, right: status_length);
    let type_label_length: u64 = copy_bytes(destination: inout out, position: position, source: type_label from 0 to 16) else
        fail format_error.no_room;
    end else
    set position to add(left: position, right: type_label_length);
    let type_length: u64 = write_type(out: inout out, position: position, kind: kind) else
        fail format_error.no_room;
    end else
    set position to add(left: position, right: type_length);
    let length_label_length: u64 = copy_bytes(destination: inout out, position: position, source: length_label from 0 to 18) else
        fail format_error.no_room;
    end else
    set position to add(left: position, right: length_label_length);
    let digits: u64 = format_u64(buffer: inout out, position: position, value: body_length) else
        fail format_error.no_room;
    end else
    set position to add(left: position, right: digits);
    let end_length: u64 = copy_bytes(destination: inout out, position: position, source: end_of_head from 0 to 4) else
        fail format_error.no_room;
    end else
    return add(left: position, right: end_length);
end function
```

`write_head` calls `write_type`, which you write below, so the module compiles once that exists. `format_u64` writes a number's decimal digits at a position, the same way. Passing `out` on to `write_status` with `inout` works because `out` is itself an `inout` parameter.

### Your turn: four functions in `response.motl`

```motl
public function content_type takes path: slice of u8 returns content
```

The content type from the path's extension: `.html` is `content.html`, `.txt` is `content.text`, `.png` is `content.png`, and anything else is `content.binary`. Use `bytes.ends_with`.

```motl
// Writes the content type's name at position. Returns the length written.
public function write_type takes inout out: slice of u8, position: u64, kind: content returns u64 fails format_error
```

Like `write_status`. The names are `text/html`, `text/plain`, `image/png` and `application/octet-stream`.

```motl
// Writes www and then the path into out, with / meaning /index.html.
// Returns the length written.
public function file_path takes inout out: slice of u8, path: slice of u8 returns u64 fails format_error
```

This turns the URL path into the path to open: `/docs/notes.txt` becomes `www/docs/notes.txt`, and `/` becomes `www/index.html`.

```motl
// Writes a whole error response, head and body, into out. The body is the
// status and a newline, like "404 Not Found\n". Returns its length.
public function write_error takes inout out: slice of u8, outcome: status returns u64 fails format_error
```

Build the body in a small local buffer first, with `write_status` and a newline, so you know its length. Then write the head with that length, then copy the body after it.

These tests check all four. They use one helper, `same`, that's worth keeping:

```motl
constant root: array 1 of u8 = bytes_of(text: "/");

constant notes: array 15 of u8 = bytes_of(text: "/docs/notes.txt");

constant notes_path: array 18 of u8 = bytes_of(text: "www/docs/notes.txt");

constant index_full: array 14 of u8 = bytes_of(text: "www/index.html");

constant logo: array 9 of u8 = bytes_of(text: "/logo.png");

constant folder: array 5 of u8 = bytes_of(text: "/docs");

constant ok_head: array 66 of u8 = bytes_of(text: "HTTP/1.0 200 OK\u{d}\nContent-Type: text/html\u{d}\nContent-Length: 1234\u{d}\n\u{d}\n");

constant missing: array 86 of u8 = bytes_of(text: "HTTP/1.0 404 Not Found\u{d}\nContent-Type: text/plain\u{d}\nContent-Length: 14\u{d}\n\u{d}\n404 Not Found\n");

function same takes left: slice of u8, right: slice of u8 returns bool
    return and(left: equal(left: length(values: left), right: length(values: right)), right: bytes.has_at(haystack: left, position: 0, needle: right));
end function

test "the root means index.html"
    mutable out: array 64 of u8 = fill(value: 0);
    let out_length: u64 = file_path(out: inout out from 0 to 64, path: root from 0 to 1) else
        expect(condition: false);
        return;
    end else
    expect(condition: same(left: out from 0 to out_length, right: index_full from 0 to 14));
end test

test "a path goes under www"
    mutable out: array 64 of u8 = fill(value: 0);
    let out_length: u64 = file_path(out: inout out from 0 to 64, path: notes from 0 to 15) else
        expect(condition: false);
        return;
    end else
    expect(condition: same(left: out from 0 to out_length, right: notes_path from 0 to 18));
end test

test "a path that doesn't fit fails"
    mutable out: array 8 of u8 = fill(value: 0);
    let out_length: u64 = file_path(out: inout out from 0 to 8, path: notes from 0 to 15) else as failure
        expect(condition: equal(left: failure, right: format_error.no_room));
        return;
    end else
    _ = out_length;
    expect(condition: false);
end test

test "content types come from the extension"
    expect(condition: equal(left: content_type(path: index_full from 0 to 14), right: content.html));
    expect(condition: equal(left: content_type(path: notes from 0 to 15), right: content.text));
    expect(condition: equal(left: content_type(path: logo from 0 to 9), right: content.png));
    expect(condition: equal(left: content_type(path: folder from 0 to 5), right: content.binary));
end test

test "writes a 200 head"
    mutable out: array 128 of u8 = fill(value: 0);
    let head_length: u64 = write_head(out: inout out from 0 to 128, outcome: status.ok, kind: content.html, body_length: 1234) else
        expect(condition: false);
        return;
    end else
    expect(condition: same(left: out from 0 to head_length, right: ok_head from 0 to 66));
end test

test "writes a whole error response"
    mutable out: array 128 of u8 = fill(value: 0);
    let reply_length: u64 = write_error(out: inout out from 0 to 128, outcome: status.not_found) else
        expect(condition: false);
        return;
    end else
    expect(condition: same(left: out from 0 to reply_length, right: missing from 0 to 86));
end test
```

`mutable out: array 64 of u8 = fill(value: 0);` makes an array with every byte 0. `fill` takes its size from the declared type.

## 6. Serving files

Back in `src/main.motl`. Replace `answer` and the `reply` constant with the real thing. `main` stays as it was in step 1, except it calls `serve(inout peer);`. Its `use` lines go at the top:

```motl
// A static file server: HTTP/1.0 on 127.0.0.1:8089, files from ./www.
use request;
use response;
```

`serve` reads the request and hands it to `respond`. `respond` follows the brief's table from top to bottom. Each check that fails sends an error and returns, and `main` closes the connection.

```motl
// Reads one request and answers it. A client that fails or times out gets
// no reply; main closes the connection either way.
function serve takes inout peer: connection
    mutable buffer: array 4096 of u8 = fill(value: 0);
    let head: optional u64 = request.read_head(peer: inout peer, buffer: inout buffer from 0 to 4096) else
        return;
    end else
    respond(peer: inout peer, buffer: buffer from 0 to 4096, head: head);
end function

// Answers the request in buf. Any failure just ends the reply.
function respond takes inout peer: connection, buffer: slice of u8, head: optional u64
    let head_length: u64 = head else
        send_error(peer: inout peer, outcome: response.status.bad_request);
        return;
    end else
    let line: request.request_line = request.parse_request_line(head: buffer from 0 to head_length) else
        send_error(peer: inout peer, outcome: response.status.bad_request);
        return;
    end else
    if request.has_dot_dot(path: buffer from line.path_low to line.path_high) then
        send_error(peer: inout peer, outcome: response.status.bad_request);
        return;
    end if
    if not(value: line.is_get) then
        send_error(peer: inout peer, outcome: response.status.not_allowed);
        return;
    end if
    mutable path: array 1024 of u8 = fill(value: 0);
    let path_length: u64 = response.file_path(out: inout path from 0 to 1024, path: buffer from line.path_low to line.path_high) else
        send_error(peer: inout peer, outcome: response.status.not_found);
        return;
    end else
    let size: u64 = file_size(path: path from 0 to path_length) else
        send_error(peer: inout peer, outcome: response.status.not_found);
        return;
    end else
    mutable out: array 256 of u8 = fill(value: 0);
    let kind: response.content = response.content_type(path: path from 0 to path_length);
    let out_length: u64 = response.write_head(out: inout out from 0 to 256, outcome: response.status.ok, kind: kind, body_length: size) else
        return;
    end else
    send_all(peer: inout peer, bytes: out from 0 to out_length) else
        return;
    end else
    send_file(peer: inout peer, path: path from 0 to path_length, size: size) else
        return;
    end else
end function
```

- `send_error`, `send_all` and `send_file` are yours, below. The package compiles once they exist.
- `read_head`'s three outcomes are handled in two places. A network error (a silent client times out) ends the connection with no reply. `none` reaches `respond`, which sends a 400.
- `respond` takes `buffer` as a plain `slice of u8`, because it only reads it. The caller's `mutable` is passed as a slice.
- Types and variants from another module are written `request.request_line` and `response.status.bad_request`.
- `buffer from line.path_low to line.path_high` is where the index pairs become a slice again.
- Folders need no special case. Opening one fails with `file_error.is_directory`, which becomes a 404 like any failed open.

The header needs `Content-Length` before the body is sent. v0.1 has no `stat`, so `file_size` counts by reading the file once:

```motl
// Counts a file's bytes by reading it to the end. MotL v0.1 has no stat.
function file_size takes path: slice of u8 returns u64 fails file_error
    mutable input: file = file_open_read(path: path) else as open_failure
        fail open_failure;
    end else
    mutable chunk: array 4096 of u8 = fill(value: 0);
    mutable total: u64 = 0;
    while true do
        let got: u64 = file_read(handle: inout input, buffer: inout chunk from 0 to 4096) else as read_failure
            file_close(handle: sink input) else
                fail read_failure;
            end else
            fail read_failure;
        end else
        if equal(left: got, right: 0) then
            break;
        end if
        set total to add(left: total, right: got);
    end while
    file_close(handle: sink input) else as close_failure
        fail close_failure;
    end else
    return total;
end function
```

Read the `file_read` failure branch slowly. `input` is still open there, so it has to be closed before the function fails. Closing can fail too, and that needs its own `else`. Either way, the function then fails with the read error, the one that matters. The compiler would reject any version that leaks `input`. The three error names are different because they're all in one function.

### Your turn: `send_all`, `send_error` and `send_file`

```motl
function send_all takes inout peer: connection, bytes: slice of u8 fails net_error
```

Write all of `bytes` with `connection_write`, with a 5000 ms timeout, and pass any error on. (`connection_write` already loops until every byte is written. This wrapper is here so callers have no count to discard.)

```motl
function send_error takes inout peer: connection, outcome: response.status
```

Build the response with `response.write_error` into a local buffer and send it. If anything fails, just return.

```motl
// Sends at most size bytes of the file, so the body matches the
// Content-Length already sent even if the file grew.
function send_file takes inout peer: connection, path: slice of u8, size: u64 fails ...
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
function drain takes inout peer: connection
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

- `clock_monotonic_nanoseconds()` returns nanoseconds as a `u64`. Take a deadline before the loop: `add(left: clock_monotonic_nanoseconds(), right: 5000000000)`.
- Before each read, work out the milliseconds left. If none are left, `fail net_error.timed_out;`. A function can fail with any variant of its error choice, not just ones it received.
- `connection_read` takes the timeout as `u32`, so convert with `convert ... to u32`. `convert` traps if the value doesn't fit, and it always fits here. Round up, because a timeout of 0 means "wait forever".

The checker's silent client still passes. To see the difference by hand, run the server and type a request slowly into `nc 127.0.0.1 8089`.

## 9. Done

When Check targets passes everywhere, you've written a server where every error is handled where it happens, every handle is closed on every path, and no buffer can overflow. The compiler checked the first two. Bounds checks trap on the third.

One more thing is worth doing while it's fresh. Write down where MotL got in your way: the repeated `let` names in `match` arms, `_ = sent;`, counting bytes for constants, making a choice just to merge two errors. The design doc says v0.2 relaxes rules based on evidence from writing these targets, and your notes are that evidence.

A complete reference solution, which passes the checker with all three compilers, is in `~/_agent_scratch/motl-tutorial/http_server`, outside the repo. Look only once you're done, or truly stuck.
