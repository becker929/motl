/* Errors, memory, buffers and the file table. */
#include "common.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static _Noreturn void out_of_memory(void) {
    fputs("motlc: out of memory\n", stderr);
    exit(3);
}

/* A simple arena: a linked list of blocks, each allocation carved off the
 * current block. Large requests get a block of their own. */
typedef struct Chunk {
    struct Chunk *next;
    size_t used;
    size_t cap;
    max_align_t data[];
} Chunk;

static Chunk *arena;

void *xalloc(size_t size) {
    const size_t align = sizeof(max_align_t);
    size = (size + align - 1) / align * align;
    if (size == 0) size = align;
    if (!arena || arena->cap - arena->used < size) {
        size_t cap = size > 65536 ? size : 65536;
        Chunk *c = malloc(sizeof(Chunk) + cap);
        if (!c) out_of_memory();
        c->next = arena;
        c->used = 0;
        c->cap = cap;
        arena = c;
    }
    void *p = (char *)arena->data + arena->used;
    arena->used += size;
    memset(p, 0, size);
    return p;
}

char *xstrndup(const char *s, size_t n) {
    char *p = xalloc(n + 1);
    memcpy(p, s, n);
    p[n] = '\0';
    return p;
}

void arena_free_all(void) {
    while (arena) {
        Chunk *next = arena->next;
        free(arena);
        arena = next;
    }
}

void vec_push(Vec *v, void *item) {
    if (v->len == v->cap) {
        int cap = v->cap ? v->cap * 2 : 8;
        void **items = xalloc(sizeof(void *) * (size_t)cap);
        if (v->len) memcpy(items, v->items, sizeof(void *) * (size_t)v->len);
        v->items = items;
        v->cap = cap;
    }
    v->items[v->len++] = item;
}

static void buf_reserve(Buf *b, size_t extra) {
    if (b->len + extra + 1 <= b->cap) return;
    size_t cap = b->cap ? b->cap : 4096;
    while (cap < b->len + extra + 1) cap *= 2;
    char *data = xalloc(cap);
    if (b->len) memcpy(data, b->data, b->len);
    b->data = data;
    b->cap = cap;
}

void buf_putc(Buf *b, char c) {
    buf_reserve(b, 1);
    b->data[b->len++] = c;
    b->data[b->len] = '\0';
}

void buf_puts(Buf *b, const char *s) {
    size_t n = strlen(s);
    buf_reserve(b, n);
    memcpy(b->data + b->len, s, n);
    b->len += n;
    b->data[b->len] = '\0';
}

void buf_printf(Buf *b, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(NULL, 0, fmt, ap);
    va_end(ap);
    if (n < 0) return;
    buf_reserve(b, (size_t)n);
    va_start(ap, fmt);
    vsnprintf(b->data + b->len, (size_t)n + 1, fmt, ap);
    va_end(ap);
    b->len += (size_t)n;
}

char *xstrdup(const char *s) { return xstrndup(s, strlen(s)); }

void buf_put(Buf *b, const char *s, size_t n) {
    buf_reserve(b, n);
    if (n) memcpy(b->data + b->len, s, n);
    b->len += n;
    b->data[b->len] = '\0';
}

char *buf_str(Buf *b) {
    if (!b->data) buf_reserve(b, 0), b->data[0] = '\0';
    return b->data;
}

bool pos_before(Pos a, Pos b) { return a.line < b.line || (a.line == b.line && a.col < b.col); }
bool pos_same(Pos a, Pos b) { return a.line == b.line && a.col == b.col; }

FileInfo *g_files;
int g_nfiles;
bool g_package;
static int files_cap;

int add_file(const char *rel, const char *disk) {
    if (g_nfiles == files_cap) {
        int cap = files_cap ? files_cap * 2 : 16;
        FileInfo *f = xalloc(sizeof(FileInfo) * (size_t)cap);
        if (g_nfiles) memcpy(f, g_files, sizeof(FileInfo) * (size_t)g_nfiles);
        g_files = f;
        files_cap = cap;
    }
    g_files[g_nfiles].rel = xstrdup(rel);
    g_files[g_nfiles].disk = xstrdup(disk);
    return g_nfiles++;
}
