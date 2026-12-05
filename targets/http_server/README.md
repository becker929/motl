# HTTP server

New to MotL? [TUTORIAL.md](TUTORIAL.md) builds this step by step and leaves part of it to you.

Listen on 127.0.0.1, port 8089, and serve files from the `www` folder in the current directory over HTTP/1.0, one connection at a time, forever.

## For each connection

1. Read the request, for up to 5 seconds, until the bytes `\r\n\r\n` arrive. Reading stops at 4096 bytes. If the blank line hasn't arrived by then, the request is bad. If the client goes silent, drop the connection after the timeout and move on.
2. The first line is `METHOD SP PATH SP VERSION`. VERSION may be `HTTP/1.0` or `HTTP/1.1`, and both are answered as 1.0. Ignore the headers.
3. Answer:

| Situation | Status |
|---|---|
| the request line doesn't have that shape, the path doesn't start with `/`, or the request is over 4096 bytes | 400 Bad Request |
| the path contains `..` anywhere | 400 Bad Request |
| METHOD isn't `GET` | 405 Method Not Allowed |
| the path names a regular file under `www` | 200 OK |
| anything else, folders included | 404 Not Found |

   `/` means `/index.html`. A path **names a file under `www`** when its names, between single slashes, each match a name on disk byte for byte, and none of them is a symbolic link. So `/docs/notes.txt` is served, and these are 404: `/INDEX.HTML` (even on a volume that ignores case), `/docs//notes.txt`, `/docs/./notes.txt`, a link that points out of `www`, and a FIFO. `file_open_under` follows exactly this rule.

4. Write the response, then close the connection with `connection_close` and a linger time:

```
HTTP/1.0 200 OK\r\n
Content-Type: TYPE\r\n
Content-Length: N\r\n
\r\n
BODY
```

TYPE comes from the extension: `.html` is `text/html`, `.txt` is `text/plain`, `.png` is `image/png`, and anything else is `application/octet-stream`. An error response has `Content-Type: text/plain`, and its body is the status and reason with a newline, like `404 Not Found\n`.

## Errors

Every runtime call can fail, and MotL makes you handle each one. A failed accept, read or write ends that connection, never the server. Close every connection on every path; the compiler checks it (`handle_not_closed`).

Close a connection you replied to with `connection_close(sink peer, 2000)`. It sends the end of data, then reads and drops whatever the client sent that you didn't read, until the client closes (here at most 2 seconds). A plain OS close with unread bytes resets the connection, and the client loses the reply. That would happen to the 400 for a request over 4096 bytes, and to any reply to a request with bytes after its blank line. Drop a client that timed out with `connection_abort(sink peer)`: it got no reply, so there's nothing to protect, and lingering would only give a slow client more time.

[fuzz_http.py](../fuzz_http.py) checks a server against a model of this brief with thousands of generated requests: `python3 -I targets/fuzz_http.py workspace/http_server`.

The checker sends 17 requests, including `GET /../secret.txt`, a symbolic link out of `www` and a path in the wrong case, and then a silent client.

## The MotL part

Parse the request into index pairs (start and end positions in the buffer), not stored slices. Slices are parameters only. Open files with `file_open_under(web_root, name)`, where `web_root` holds `"www"` and `name` is the path without its first slash, built with `copy_bytes` into a buffer. Take the length from `file_size`. Build the response headers with `copy_bytes` and `format_u64`.
