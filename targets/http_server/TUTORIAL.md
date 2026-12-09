# Tutorial: an HTTP server in MotL

This builds the [http_server](README.md) target step by step. It serves the files in `www` over HTTP/1.0, one connection at a time.

The finished server is about 570 lines in four modules. This tutorial shows about half of them and explains each piece. The rest is yours. Those parts are marked **Your turn**, and each comes with its signature, a description, and usually the tests it must pass. Your version doesn't have to match anyone else's. It only has to pass the tests and the checker.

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
lexicons = ["net", "parse", "time"]
```

`lexicons` lets your names use words beyond the core ones: `net` for words like `request`, `response` and `server`, `parse` for `parse`, and `time` for `deadline` in step 8. Every name in MotL is made of words from the files in `lexicon/`. If you need a word that isn't there, define it in a `glossary.txt` next to `motl.toml`, one `word: what it means` per line.

Two buttons give you feedback:

- **Test** runs every `test` block in the package. Each test runs in its own process, so a trap fails only that test.
- **Check targets**, in the menu under the workspace, runs [check.py](../check.py) with the Rust compiler. It starts your server, sends it 17 requests and a silent client, and prints PASS or FAIL for each, with what it got and what it wanted. The output is under **Jobs**.

Run is less useful here. The server never exits, so the IDE stops it after 10 seconds, and nothing has connected to it in that time. To try it by hand on the Mac, copy the fixtures into the package and run it from a shell:

```bash
cp -R targets/http_server/fixtures/* workspace/http_server/
```

```bash
cd workspace/http_server && python3 -I ../../tools/motl.py run .
```

Then `curl -i http://127.0.0.1:8089/` from another shell.

## 1. A server that says one thing

The first version answers every request with `404 Not Found`. Put this in `src/main.motl`:

```motl
constant localhost: array 4 of u8 = array(127, 0, 0, 1);

constant reply: array 86 of u8 = bytes_of(text: "HTTP/1.0 404 Not Found\u{d}\nContent-Type: text/plain\u{d}\nContent-Length: 14\u{d}\n\u{d}\n404 Not Found\n");

function main
 mutable server: listener = tcp_listen(address: localhost, port: 8089, backlog: 16) otherwise
  print(text: "can't listen on 127.0.0.1:8089\n");
  exit(code: add(convert failure to i64, 1));
 end otherwise
 while true do
  mutable peer: connection = tcp_accept(inout server) otherwise
   continue;
  end otherwise
  answer(inout peer);
  connection_close(sink peer, linger_milliseconds: 2000) otherwise
   continue;
  end otherwise
 end while
 listener_close(sink server) otherwise
  return;
 end otherwise
end function

function answer takes inout peer: connection
 mutable buffer: array 4096 of u8 = fill(value: 0);
 let got: u64 = connection_read(inout peer, inout buffer: buffer from 0 until 4096, timeout_milliseconds: 5000) otherwise
  return;
 end otherwise
 _ = got;
 let sent: u64 = connection_write(inout peer, bytes: reply from 0 until 86, timeout_milliseconds: 5000) otherwise
  return;
 end otherwise
 _ = sent;
end function
```

Tap **Check targets**. Five cases pass, the ones whose answer is 404. Everything else fails, and the FAIL lines show you what each request expects.

Here's what's going on.

**Errors are handled where they happen.** `tcp_listen` returns a `listener` or fails with a `net_error`. The `otherwise` handler runs on failure, where the keyword `failure` holds the error, and closes with `end otherwise`. Its statements must leave: by `return`, `fail`, `break`, `continue` or `exit`. Leave off the handler, like the one on `connection_read` in `answer`, and you get:

```
error: unhandled_error at src/main.motl:26:17: `connection_read` can fail with `net_error`, and this call doesn't handle it.
```

Leave `failure` out when you don't need the error. `exit(code: add(convert failure to i64, 1))` turns the error's ordinal into an exit status. `convert` is the exact conversion, and choice to integer is always exact.

**Handles are move-only.** `listener` and `connection` live only in a `mutable`, and only a call can create one. You use one by passing it `inout`, and give it up by passing it `sink`. `connection_close(sink peer, linger_milliseconds: 2000)` consumes `peer`, and the compiler checks that every handle is consumed exactly once on every path. That's why `listener_close` comes after a loop that never ends. The compiler doesn't reason about `while true`, and nothing is silent, so the handle has to be closed at the end of its block. Delete those three lines and you get:

```
error: handle_not_closed at src/main.motl:19:1: `server` is still open here, where it goes out of reach.
```

The `2000` is how long `connection_close` may wait for the client to finish, in milliseconds. Step 7 explains why closing a connection needs one.

Look at `answer`'s early `return`s too. `answer` borrows the connection `inout` and never closes it, so it can leave on any path. Closing happens in exactly one place, in `main`. The rest of the server keeps that shape.

**A failed accept or close doesn't end the server.** `continue` goes back to the top of the loop. The `listener` was only borrowed by `tcp_accept`, so it's in the same state at every `continue`, and the compiler checks that too (`handle_closed_in_loop`).

**Values that come back must be used.** `connection_read` and `connection_write` return a byte count. A call statement must return nothing (`unused_result`), and a failing call must be the whole initializer of a `let` with a handler. So you name the count and then discard it with `_ = sent;`. `_ = connection_write(...);` wouldn't work, because `_ = ...` takes no handler, and the `unused_result` help says so and shows the `let` form.

**Strings exist only inside `print` and `bytes_of`.** `bytes_of` makes an `array N of u8` constant, and N must be exactly right. You don't have to count: write any size and the error tells you the real one.

```
error: type_mismatch at src/main.motl:3:34: `reply` is declared `array 80 of u8`, but its value is `array 86 of u8`.
```

There's no `\r` escape. The escapes are `\n`, `\t`, `\\`, `\"` and `\u{...}`, so a carriage return is `\u{d}`.

**Slices are made at the call.** `buffer from 0 until 4096` and `reply from 0 until 86` are slices: views of part of an array, half-open, `u64` positions. In MotL a slice exists only as an argument. You can't keep one in a variable or a struct. That shapes the rest of this program: positions are kept as pairs of `u64`, and slices are made from them when a function needs one.

## 2. Searching bytes

HTTP parsing is mostly looking for bytes: a space, `\r\n`, `\r\n\r\n`, `..`. That goes in `src/bytes.motl`.

```motl
// Byte searches over slices. Every position is a u64 index into the slice.
// True if needle appears in hay starting at pos.
public function has_at takes haystack: slice of u8, position: u64, needle: slice of u8 returns bool
 if greater(add(position, length(values: needle)), length(values: haystack)) then
  return false;
 end if
 for index in 0 until length(values: needle) do
  if not_equal(haystack at add(position, index), needle at index) then
   return false;
  end if
 end for
 return true;
end function
```

- `public` makes it visible to other modules. Without it, other modules get `not_public`.
- `for index in 0 to length(values: needle) do` counts from 0 up to, but not including, `length(values: needle)`. The literal `0` takes the type of `length(...)`, which is `u64`. Names need at least two characters, so `index` instead of `i`.
- Indexing takes a `u64`. An index out of range traps `bounds`.

**There's no short-circuit evaluation.** `and(..., ...)` always evaluates both arguments. So this traps on an empty slice, even though it looks guarded:

```motl
return and(greater(length(values: haystack), 0), equal(haystack at 0, want));
```

That's why `has_at` checks the length first with an early `return`. Guard with an `if`, not with `and`.

Tests sit next to the code. Add these to `bytes.motl` and tap **Test**:

```motl
constant hello: array 11 of u8 = bytes_of(text: "hello world");

constant world: array 5 of u8 = bytes_of(text: "world");

constant letter: array 1 of u8 = bytes_of(text: "o");

test "has_at matches at a position"
 expect(condition: has_at(haystack: hello from 0 until 11, position: 6, needle: world from 0 until 5));
 expect(condition: not(has_at(haystack: hello from 0 until 11, position: 5, needle: world from 0 until 5)));
end test

test "has_at is false past the end"
 expect(condition: not(has_at(haystack: hello from 0 until 11, position: 8, needle: world from 0 until 5)));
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
- Unwrap one with `let value: u64 = maybe otherwise`, its statements, and `end otherwise`. They run when it's `none` and must leave.
- `is_some(value: maybe)` tells you which it is.
- `find` should return `none` when the needle isn't there. Don't let it read past the end.
- `ends_with` is one `has_at` call, once you've handled a needle longer than the hay.

They must pass these tests:

```motl
test "find returns the first match at or after start"
 let first: u64 = find(haystack: hello from 0 until 11, start: 0, needle: letter from 0 until 1) otherwise
  expect(condition: false);
  return;
 end otherwise
 expect_equal(got: first, expected: 4);
 let second: u64 = find(haystack: hello from 0 until 11, start: 5, needle: letter from 0 until 1) otherwise
  expect(condition: false);
  return;
 end otherwise
 expect_equal(got: second, expected: 7);
end test

test "find returns none when there is no match"
 expect(condition: not(is_some(value: find(haystack: hello from 0 until 11, start: 8, needle: letter from 0 until 1))));
 expect(condition: not(is_some(value: find(haystack: letter from 0 until 1, start: 0, needle: world from 0 until 5))));
end test

test "ends_with"
 expect(condition: ends_with(haystack: hello from 0 until 11, needle: world from 0 until 5));
 expect(condition: not(ends_with(haystack: world from 0 until 5, needle: hello from 0 until 11)));
 expect(condition: not(ends_with(haystack: hello from 0 until 11, needle: letter from 0 until 1)));
end test
```

The last `find` test passes a needle longer than the hay. Make sure that's `none` and not a trap. In `find`'s loop, `add(position, length(values: needle))` should be compared before anything is indexed.

## 3. Reading the request

A request is a head (a request line and headers) that ends with a blank line: the bytes `\r\n\r\n`. The server reads until it sees them, at most 4096 bytes. This goes in `src/request.motl`, which uses `bytes`:

```motl
// Reading a request and parsing its first line.
use bytes;

constant blank_line: array 4 of u8 = bytes_of(text: "\u{d}\n\u{d}\n");

// Reads into buffer until the blank line that ends the head. Returns the
// head's length, blank line included, or none if buffer filled up or the
// client closed first.
public function read_head takes inout peer: connection, inout buffer: slice of u8 returns optional u64 fails net_error
 mutable got: u64 = 0;
 while less(got, length(values: buffer)) do
  let count: u64 = connection_read(inout peer, inout buffer: buffer from got until length(values: buffer), timeout_milliseconds: 5000) otherwise fail;
  if equal(count, 0) then
   return none;
  end if
  set got to add(got, count);
  let found: u64 = bytes.find(haystack: buffer from 0 until got, start: 0, needle: blank_line from 0 until 4) otherwise
   continue;
  end otherwise
  return some add(found, 4);
 end while
 return none;
end function
```

- `use bytes;` makes the module available as `bytes`, and its `public` items as `bytes.find`. A `use` that nothing mentions is an error (`unused_use`), so the `use` line won't compile until `bytes.find` appears below it.
- **The result is `optional u64 fails net_error`.** It has three outcomes, and the caller handles each one. A network error comes through `fail`. A full buffer or an early close comes back as `none`. A complete head comes back as `some(length)`.
- `inout buffer: slice of u8` is a slice the function may write into. The caller's array changes. `buffer from got until length(values: buffer)` hands `connection_read` the part not yet filled.
- `fail read_failure;` passes the error on. You can't write `fail;` with no error, or let it pass silently. Every error is named where it goes.
- `let found ... otherwise` with `continue;` inside unwraps an optional. If there's no blank line yet, it reads more.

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
 let line_end: u64 = bytes.find(haystack: head, start: 0, needle: crlf from 0 until 2) otherwise
  return none;
 end otherwise
 let first_space: u64 = bytes.find(haystack: head from 0 until line_end, start: 0, needle: space from 0 until 1) otherwise
  return none;
 end otherwise
 let path_low: u64 = add(first_space, 1);
 let second_space: u64 = bytes.find(haystack: head from 0 until line_end, start: path_low, needle: space from 0 until 1) otherwise
  return none;
 end otherwise
 let version_low: u64 = add(second_space, 1);
 if not_equal(subtract(line_end, version_low), 8) then
  return none;
 end if
 let is_10: bool = bytes.has_at(haystack: head, position: version_low, needle: http_10 from 0 until 8);
 let is_11: bool = bytes.has_at(haystack: head, position: version_low, needle: http_11 from 0 until 8);
 if not(or(is_10, is_11)) then
  return none;
 end if
 if equal(first_space, 0) then
  return none;
 end if
 if not(bytes.has_at(haystack: head, position: path_low, needle: slash from 0 until 1)) then
  return none;
 end if
 let is_get: bool = and(equal(first_space, 3), bytes.has_at(haystack: head, position: 0, needle: get_word from 0 until 3));
 return some make request_line(is_get, path_low, path_high: second_space);
end function
```

- **`request_line` holds positions, not slices.** The caller makes the slice when it needs it: `buffer from line.path_low until line.path_high`. This is the "index pairs" the brief asks for.
- A struct literal names every field, in declaration order. A field out of order is `field_order`, and a missing one is `missing_field`.
- Searching `head from 0 until line_end` keeps the spaces from being found in the headers.
- The version check covers a third space too. `GET / HTTP/1.0 ` leaves 9 bytes after the second space, not 8.
- `and(equal(first_space, 3), bytes.has_at(...))` is safe without short-circuiting, because `has_at` checks its own bounds.

The tests use constants for whole requests. Count nothing: write any size and let the error tell you.

```motl
constant simple: array 18 of u8 = bytes_of(text: "GET / HTTP/1.0\u{d}\n\u{d}\n");

constant posted: array 38 of u8 = bytes_of(text: "POST /docs/a.txt HTTP/1.1\u{d}\nHost: x\u{d}\n\u{d}\n");

constant garbage: array 11 of u8 = bytes_of(text: "GARBAGE\u{d}\n\u{d}\n");

constant no_slash: array 27 of u8 = bytes_of(text: "GET index.html HTTP/1.0\u{d}\n\u{d}\n");

constant bad_version: array 18 of u8 = bytes_of(text: "GET / HTTP/2.0\u{d}\n\u{d}\n");

constant extra_space: array 19 of u8 = bytes_of(text: "GET / HTTP/1.0 \u{d}\n\u{d}\n");

test "parses a GET"
 let line: request_line = parse_request_line(head: simple from 0 until 18) otherwise
  expect(condition: false);
  return;
 end otherwise
 expect(condition: line.is_get);
 expect_equal(got: line.path_low, expected: 4);
 expect_equal(got: line.path_high, expected: 5);
end test

test "parses another method and finds its path"
 let line: request_line = parse_request_line(head: posted from 0 until 38) otherwise
  expect(condition: false);
  return;
 end otherwise
 expect(condition: not(line.is_get));
 expect_equal(got: line.path_low, expected: 5);
 expect_equal(got: line.path_high, expected: 16);
end test

test "rejects lines of the wrong shape"
 expect(condition: not(is_some(value: parse_request_line(head: garbage from 0 until 11))));
 expect(condition: not(is_some(value: parse_request_line(head: no_slash from 0 until 27))));
 expect(condition: not(is_some(value: parse_request_line(head: bad_version from 0 until 18))));
 expect(condition: not(is_some(value: parse_request_line(head: extra_space from 0 until 19))));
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
   let ok_length: u64 = copy_bytes(inout destination: out, position, source: ok_text from 0 until 6) otherwise
    fail format_error.no_room;
   end otherwise
   return ok_length;
  when status.bad_request then
   let bad_length: u64 = copy_bytes(inout destination: out, position, source: bad_request_text from 0 until 15) otherwise
    fail format_error.no_room;
   end otherwise
   return bad_length;
  when status.not_found then
   let missing_length: u64 = copy_bytes(inout destination: out, position, source: not_found_text from 0 until 13) otherwise
    fail format_error.no_room;
   end otherwise
   return missing_length;
  when status.not_allowed then
   let method_length: u64 = copy_bytes(inout destination: out, position, source: not_allowed_text from 0 until 22) otherwise
    fail format_error.no_room;
   end otherwise
   return method_length;
 end match
end function
```

Three things here are MotL being strict on purpose:

- **A `match` on a choice names every variant, and has no `else`.** Add a variant to `status` later and every `match` on it fails to compile (`missing_arm`) until you handle it.
- **`return copy_bytes(...) otherwise` doesn't parse.** A call that can fail must be the whole initializer of a `let`, or a statement of its own. So each arm has a `let`.
- **Each arm's `let` has its own name.** A name means one thing in the whole function, even in separate blocks. Reusing one gives, for example:

```
error: shadowing at src/main.motl:6:9: `size` is already declared in this function, on line 3.
```

Since the only `format_error` is `no_room`, `otherwise fail;` would pass it on just the same. Writing the error out says which one it is.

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
 mutable position: u64 = copy_bytes(inout destination: out, position: 0, source: version from 0 until 9) otherwise
  fail format_error.no_room;
 end otherwise
 let status_length: u64 = write_status(inout out, position, outcome) otherwise
  fail format_error.no_room;
 end otherwise
 set position to add(position, status_length);
 let type_label_length: u64 = copy_bytes(inout destination: out, position, source: type_label from 0 until 16) otherwise
  fail format_error.no_room;
 end otherwise
 set position to add(position, type_label_length);
 let type_length: u64 = write_type(inout out, position, kind) otherwise
  fail format_error.no_room;
 end otherwise
 set position to add(position, type_length);
 let length_label_length: u64 = copy_bytes(inout destination: out, position, source: length_label from 0 until 18) otherwise
  fail format_error.no_room;
 end otherwise
 set position to add(position, length_label_length);
 let digits: u64 = format_u64(inout buffer: out, position, value: body_length) otherwise
  fail format_error.no_room;
 end otherwise
 set position to add(position, digits);
 let end_length: u64 = copy_bytes(inout destination: out, position, source: end_of_head from 0 until 4) otherwise
  fail format_error.no_room;
 end otherwise
 return add(position, end_length);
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
// Writes the name to open under www for a URL path: the path without its
// first slash, with / meaning index.html. Returns the length written.
public function file_name takes inout out: slice of u8, path: slice of u8 returns u64 fails format_error
```

This turns the URL path into the name `file_open_under` takes in step 6: `/docs/notes.txt` becomes `docs/notes.txt`, and `/` becomes `index.html`. A slice of a slice parameter, like `path from 1 until length(values: path)`, is still a slice.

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

constant notes_name: array 14 of u8 = bytes_of(text: "docs/notes.txt");

constant index_full: array 10 of u8 = bytes_of(text: "index.html");

constant logo: array 9 of u8 = bytes_of(text: "/logo.png");

constant folder: array 5 of u8 = bytes_of(text: "/docs");

constant ok_head: array 66 of u8 = bytes_of(text: "HTTP/1.0 200 OK\u{d}\nContent-Type: text/html\u{d}\nContent-Length: 1234\u{d}\n\u{d}\n");

constant missing: array 86 of u8 = bytes_of(text: "HTTP/1.0 404 Not Found\u{d}\nContent-Type: text/plain\u{d}\nContent-Length: 14\u{d}\n\u{d}\n404 Not Found\n");

function same takes left: slice of u8, right: slice of u8 returns bool
 return and(equal(length(values: left), length(values: right)), bytes.has_at(haystack: left, position: 0, needle: right));
end function

test "the root means index.html"
 mutable out: array 64 of u8 = fill(value: 0);
 let out_length: u64 = file_name(inout out: out from 0 until 64, path: root from 0 until 1) otherwise
  expect(condition: false);
  return;
 end otherwise
 expect(condition: same(left: out from 0 until out_length, right: index_full from 0 until 10));
end test

test "a path loses its first slash"
 mutable out: array 64 of u8 = fill(value: 0);
 let out_length: u64 = file_name(inout out: out from 0 until 64, path: notes from 0 until 15) otherwise
  expect(condition: false);
  return;
 end otherwise
 expect(condition: same(left: out from 0 until out_length, right: notes_name from 0 until 14));
end test

test "a path that doesn't fit fails"
 mutable out: array 8 of u8 = fill(value: 0);
 let out_length: u64 = file_name(inout out: out from 0 until 8, path: notes from 0 until 15) otherwise
  expect(condition: equal(failure, format_error.no_room));
  return;
 end otherwise
 _ = out_length;
 expect(condition: false);
end test

test "content types come from the extension"
 expect(condition: equal(content_type(path: index_full from 0 until 10), content.html));
 expect(condition: equal(content_type(path: notes from 0 until 15), content.text));
 expect(condition: equal(content_type(path: logo from 0 until 9), content.png));
 expect(condition: equal(content_type(path: folder from 0 until 5), content.binary));
end test

test "writes a 200 head"
 mutable out: array 128 of u8 = fill(value: 0);
 let head_length: u64 = write_head(inout out: out from 0 until 128, outcome: status.ok, kind: content.html, body_length: 1234) otherwise
  expect(condition: false);
  return;
 end otherwise
 expect(condition: same(left: out from 0 until head_length, right: ok_head from 0 until 66));
end test

test "writes a whole error response"
 mutable out: array 128 of u8 = fill(value: 0);
 let reply_length: u64 = write_error(inout out: out from 0 until 128, outcome: status.not_found) otherwise
  expect(condition: false);
  return;
 end otherwise
 expect(condition: same(left: out from 0 until reply_length, right: missing from 0 until 86));
end test
```

`mutable out: array 64 of u8 = fill(value: 0);` makes an array with every byte 0. `fill` takes its size from the declared type.

## 6. Serving files

Back in `src/main.motl`. Replace `answer` and the `reply` constant with the real thing. Its `use` lines and two constants go at the top:

```motl
// A static file server: HTTP/1.0 on 127.0.0.1:8089, files from ./www.
use request;
use response;

constant localhost: array 4 of u8 = array(127, 0, 0, 1);

constant web_root: array 3 of u8 = bytes_of(text: "www");
```

`serve` reads the request and hands it to `respond`. It returns whether the client got a reply, which step 7 uses. `respond` follows the brief's table from top to bottom. Each check that fails sends an error and returns, and `main` closes the connection.

```motl
// Reads one request and answers it. Returns false if the client failed or
// timed out before sending a whole head, so it got no reply.
function serve takes inout peer: connection returns bool
 mutable buffer: array 4096 of u8 = fill(value: 0);
 let head: optional u64 = request.read_head(inout peer, inout buffer: buffer from 0 until 4096) otherwise
  return false;
 end otherwise
 respond(inout peer, buffer: buffer from 0 until 4096, head);
 return true;
end function

// Answers the request in buffer. Any failure just ends the reply.
function respond takes inout peer: connection, buffer: slice of u8, head: optional u64
 let head_length: u64 = head otherwise
  send_error(inout peer, outcome: response.status.bad_request);
  return;
 end otherwise
 let line: request.request_line = request.parse_request_line(head: buffer from 0 until head_length) otherwise
  send_error(inout peer, outcome: response.status.bad_request);
  return;
 end otherwise
 if request.has_dot_dot(path: buffer from line.path_low until line.path_high) then
  send_error(inout peer, outcome: response.status.bad_request);
  return;
 end if
 if not(line.is_get) then
  send_error(inout peer, outcome: response.status.not_allowed);
  return;
 end if
 mutable name: array 1024 of u8 = fill(value: 0);
 let name_length: u64 = response.file_name(inout out: name from 0 until 1024, path: buffer from line.path_low until line.path_high) otherwise
  send_error(inout peer, outcome: response.status.not_found);
  return;
 end otherwise
 mutable input: file = file_open_under(root: web_root from 0 until 3, path: name from 0 until name_length) otherwise
  send_error(inout peer, outcome: response.status.not_found);
  return;
 end otherwise
 let size: u64 = file_size(inout handle: input) otherwise
  file_close(sink handle: input) otherwise
   return;
  end otherwise
  send_error(inout peer, outcome: response.status.not_found);
  return;
 end otherwise
 mutable out: array 256 of u8 = fill(value: 0);
 let kind: response.content = response.content_type(path: name from 0 until name_length);
 let out_length: u64 = response.write_head(inout out: out from 0 until 256, outcome: response.status.ok, kind, body_length: size) otherwise
  file_close(sink handle: input) otherwise
   return;
  end otherwise
  return;
 end otherwise
 send_all(inout peer, bytes: out from 0 until out_length) otherwise
  file_close(sink handle: input) otherwise
   return;
  end otherwise
  return;
 end otherwise
 send_body(inout peer, inout input, size) otherwise
  file_close(sink handle: input) otherwise
   return;
  end otherwise
  return;
 end otherwise
 file_close(sink handle: input) otherwise
  return;
 end otherwise
end function
```

- `send_error`, `send_all` and `send_body` are yours, below. The package compiles once they exist.
- `read_head`'s three outcomes are handled in two places. A network error (a silent client times out) means no reply, and `serve` returns `false`. `none` reaches `respond`, which sends a 400.
- `respond` takes `buffer` as a plain `slice of u8`, because it only reads it. The caller's `mutable` is passed as a slice.
- Types and variants from another module are written `request.request_line` and `response.status.bad_request`.
- `buffer from line.path_low until line.path_high` is where the index pairs become a slice again.
- **`input` is closed on every path out of `respond`.** Count them: after `file_size`, `write_head`, `send_all` and `send_body` fail, and at the end. Closing can fail too, and that needs its own handler. Delete any one of those `file_close` calls and the compiler names the line where `input` leaks.

**Why `file_open_under`, not `file_open_read`.** Opening `www/` followed by the path with `file_open_read` would pass the checker's `..` cases and still be wrong in three ways. An earlier version of this tutorial did that, and [fuzz_http.py](../fuzz_http.py) found all three:

- A symbolic link inside `www` that points outside it, like `escape.txt -> ../secret.txt`, served `secret.txt`. The `..` check only sees the request, not the disk.
- A FIFO named `pipe.txt` in `www` hung the whole server. Opening a FIFO waits for a writer, forever.
- This Mac's volume ignores case, so `/INDEX.HTML` opened `index.html` and was served as `application/octet-stream`.

`file_open_under(root, path)` never leaves `root`. It matches every name byte for byte against the names on disk, refuses symbolic links (`is_link`), and refuses anything that isn't a regular file without opening it (`not_regular`, `is_directory`). Folders need no special case: they fail with `is_directory`, which becomes a 404 like any failed open. `file_size` reads the length from the open file, so the file is opened once.

### Your turn: `send_all`, `send_error` and `send_body`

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
function send_body takes inout peer: connection, inout input: file, size: u64 fails ...
```

Read `input` in chunks with `file_read` and send each with `send_all`, until `size` bytes are sent or the file ends. Both handles are borrowed `inout`, so neither is yours to close. But there are two kinds of failure, `file_error` and `net_error`, and one function can fail with only one choice. Declare a choice of your own for it, like `choice send_failure` with the variants `file` and `net`, and fail with its variants.

Then change one line in `main`. `serve` returns a `bool` now, and a result can't be dropped:

```motl
let got_reply: bool = serve(inout peer);
_ = got_reply;
```

When it compiles, tap **Check targets**. All 18 cases should pass. Step 7 is about the one thing they can't see.

## 7. Closing a connection

`main` still closes every connection with `connection_close(sink peer, linger_milliseconds: 2000)`. That's right for a client that got a reply, and wrong for one that didn't.

**What `connection_close` does.** It sends the end of data, then reads and drops whatever the client sent that the server never read, until the client closes its side. It waits at most the linger time, here 2000 ms. Only then does it close the socket.

The reading matters. A plain OS close with unread bytes still waiting doesn't end the connection cleanly: it sends a reset, and the client can throw away the reply it was already sent. An earlier version of this tutorial hit exactly that. The 400 for a request over 4096 bytes never arrived, and neither did a 200 for a GET with bytes after its blank line. You had to write a `drain` function to fix it, and the first two versions of `drain` were still wrong. MotL's rule is that nothing is silent, so the runtime now does this itself, and the time limit is an argument you can see.

**What `connection_abort` does.** It resets the connection at once, with no waiting. That's right for a client that never got a reply, like one that went silent for 5 seconds. There's nothing to protect. And lingering hands a client that ignores the end of data 2 more seconds of a server that serves one connection at a time.

### Your turn: close or abort

Replace the two lines from step 6 with an `if` on `got_reply`. Close the connection with `connection_close` if the client got a reply, and abort it with `connection_abort` if it didn't. `connection_abort` can't fail, so it takes no `else`.

The compiler checks the shape. Each branch must consume `peer` exactly once, or you get `handle_maybe_closed` at the `if`.

The checker can't tell the two apart. The fuzzer can, once step 8 is done too.

## 8. Your turn: a real deadline

The brief says to read the request "for up to 5 seconds". `read_head` waits up to 5 seconds per read. A client that sends one byte every 4 seconds would hold the server forever, and nobody else gets served. Make the 5 seconds a total:

- `clock_monotonic_nanoseconds()` returns nanoseconds as a `u64`. Take a deadline before the loop: `add(clock_monotonic_nanoseconds(), 5000000000)`.
- Before each read, work out the milliseconds left. If none are left, `fail net_error.timed_out;`. A function can fail with any variant of its error choice, not just ones it received.
- `connection_read` takes the timeout as `u32`, so convert with `convert ... to u32`. `convert` traps if the value doesn't fit, and it always fits here. Round up, because a timeout of 0 means "wait forever".

The checker's silent client still passes. To see the difference by hand, run the server and type a request slowly into `nc 127.0.0.1 8089`.

The fuzzer checks steps 7 and 8 together. It sends thousands of generated requests and compares every response with a model of the brief. That includes mutated request lines, paths near the length limits, links, FIFOs, wrong-case names, heads that end right at byte 4096, requests split into tiny pieces, bursts of connections, and clients that hang up or reset. `--slow` adds clients that trickle a byte every 1.2 seconds. Each must be dropped at 5 seconds, and dropped for good: the fuzzer keeps the dropped client's socket open and times the next request.

```bash
python3 -I targets/fuzz_http.py workspace/http_server -n 5000 --slow
```

With step 8 done but not step 7, that next request waits 2 seconds. `connection_close` sent the end of data, but the dropped client ignored it, so the server sat out the whole linger time with nobody else served. With both, it waits for nothing. Without step 8, `--slow` fails sooner: a client trickling a byte every 1.2 seconds is never dropped, because each byte restarts the 5-second read. A failure prints the request and saves it to `fuzz-http-failure.bin`.

## 9. Done

When Check targets passes everywhere, you've written a server where every error is handled where it happens, every handle is closed on every path, and no buffer can overflow. The compiler checked the first two. Bounds checks trap on the third.

One more thing is worth doing while it's fresh. Write down where MotL got in your way: the repeated `let` names in `match` arms, `_ = sent;`, counting bytes for constants, making a choice just to merge two errors, closing `input` on five paths. The design doc says v0.2 relaxes rules based on evidence from writing these targets, and your notes are that evidence.

A complete reference solution, which passes the checker, is in `~/_agent_scratch/motl-tutorial/http_server`, outside the repo. Look only once you're done, or truly stuck.
