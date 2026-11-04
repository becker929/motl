/* Reading the source file and the file checks of SPEC.md section 2. */
#include "messages.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const Pos START = {1, 1};

static unsigned char *read_file(const char *path, size_t *len) {
    FILE *f = fopen(path, "rb");
    if (!f) {
        fprintf(stderr, "motlc: cannot open %s: %s\n", path, strerror(errno));
        exit(2);
    }
    Buf b = {0};
    char chunk[65536];
    size_t n;
    while ((n = fread(chunk, 1, sizeof chunk, f)) > 0) {
        for (size_t i = 0; i < n; i++) buf_putc(&b, chunk[i]);
    }
    if (ferror(f)) {
        fprintf(stderr, "motlc: cannot read %s\n", path);
        exit(2);
    }
    fclose(f);
    *len = b.len;
    return (unsigned char *)(b.data ? b.data : xalloc(1));
}

/* Strict UTF-8 decoding: no overlong forms, no surrogates, nothing above
 * U+10FFFF. Returns false on any invalid sequence. */
static bool decode_utf8(const unsigned char *s, size_t len, uint32_t *out, size_t *count) {
    size_t i = 0, n = 0;
    while (i < len) {
        unsigned char c = s[i];
        uint32_t cp;
        int extra;
        uint32_t min;
        if (c < 0x80) {
            cp = c; extra = 0; min = 0;
        } else if (c >= 0xc2 && c <= 0xdf) {
            cp = c & 0x1f; extra = 1; min = 0x80;
        } else if (c >= 0xe0 && c <= 0xef) {
            cp = c & 0x0f; extra = 2; min = 0x800;
        } else if (c >= 0xf0 && c <= 0xf4) {
            cp = c & 0x07; extra = 3; min = 0x10000;
        } else {
            return false;
        }
        if ((size_t)extra > len - i - 1) return false;
        for (int k = 1; k <= extra; k++) {
            unsigned char cc = s[i + (size_t)k];
            if ((cc & 0xc0) != 0x80) return false;
            cp = (cp << 6) | (cc & 0x3f);
        }
        if (cp < min || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) return false;
        out[n++] = cp;
        i += (size_t)extra + 1;
    }
    *count = n;
    return true;
}

void load_source(const char *path, Source *src) {
    size_t nbytes;
    unsigned char *bytes = read_file(path, &nbytes);

    /* 1. valid UTF-8 */
    uint32_t *cps = xalloc(sizeof(uint32_t) * (nbytes + 1));
    size_t n;
    if (!decode_utf8(bytes, nbytes, cps, &n)) fail("not_utf8", START, "not_utf8", NULL);
    cps[n] = 0;

    /* 2. the reduced NFC check */
    for (size_t i = 0; i < n; i++) {
        if (cps[i] >= 0x300 && cps[i] <= 0x36f)
            fail("not_nfc", START, "not_nfc", "U", u_plus(cps[i]), NULL);
    }

    Pos *pos = xalloc(sizeof(Pos) * (n + 1));
    Pos p = START;
    for (size_t i = 0; i < n; i++) {
        pos[i] = p;
        if (cps[i] == '\n') {
            p.line++;
            p.col = 1;
        } else {
            p.col++;
        }
    }
    pos[n] = p;
    src->cps = cps;
    src->pos = pos;
    src->len = n;
    src->end = n ? pos[n - 1] : START;

    /* 3. ends with a newline, unless empty (an empty file reaches
     * missing_main) */
    if (n > 0 && cps[n - 1] != '\n') fail("bad_whitespace", src->end, "bad_whitespace.final_newline", NULL);

    /* 4. no trailing spaces */
    for (size_t i = 0; i + 1 < n; i++) {
        if (cps[i] == ' ' && cps[i + 1] == '\n') fail("bad_whitespace", pos[i], "bad_whitespace.trailing_space", NULL);
    }
}
