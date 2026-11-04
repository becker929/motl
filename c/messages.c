/* Rendering MESSAGES.md templates. */
#include "messages.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

char *strf(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(NULL, 0, fmt, ap);
    va_end(ap);
    size_t size = (size_t)(n > 0 ? n : 0) + 1;
    char *s = xalloc(size);
    va_start(ap, fmt);
    vsnprintf(s, size, fmt, ap);
    va_end(ap);
    return s;
}

char *u_plus(uint32_t cp) { return strf("U+%04X", (unsigned)cp); }
char *hex_lower(uint32_t cp) { return strf("%x", (unsigned)cp); }
char *ticked(const char *s) { return strf("`%s`", s); }

char *count_args(int n) {
    if (n == 0) return "no arguments";
    if (n == 1) return "1 argument";
    return strf("%d arguments", n);
}

static const Template *find_template(const char *key) {
    for (const Template *t = TEMPLATES; t->key; t++) {
        if (strcmp(t->key, key) == 0) return t;
    }
    fprintf(stderr, "motlc: internal error: no message template %s\n", key);
    abort();
}

/* Replace each ${name} with its value from vars (n name/value pairs). */
static char *render(const char *tmpl, const char *key, const char **vars, int n) {
    Buf b = {0};
    buf_puts(&b, "");
    for (const char *p = tmpl; *p;) {
        if (p[0] == '$' && p[1] == '{') {
            const char *end = strchr(p, '}');
            size_t len = (size_t)(end - p - 2);
            const char *value = NULL;
            for (int k = 0; k < n; k++) {
                if (strlen(vars[2 * k]) == len && strncmp(vars[2 * k], p + 2, len) == 0) value = vars[2 * k + 1];
            }
            if (!value) {
                fprintf(stderr, "motlc: internal error: %s needs ${%.*s}\n", key, (int)len, p + 2);
                abort();
            }
            if (value[0] == '\001') {
                /* `${fn}` for a test: the words, without the backticks */
                value++;
                if (b.len && b.data[b.len - 1] == '`' && end[1] == '`') {
                    b.data[--b.len] = '\0';
                    end++;
                }
            }
            buf_puts(&b, value);
            p = end + 1;
        } else {
            buf_putc(&b, *p++);
        }
    }
    return b.data;
}

Diag diag_va(const char *code, Pos pos, const char *key, va_list ap) {
    const char *vars[32];
    int n = 0;
    for (;;) {
        const char *name = va_arg(ap, const char *);
        if (!name) break;
        if (n == 15) abort();
        vars[2 * n] = name;
        vars[2 * n + 1] = va_arg(ap, const char *);
        n++;
    }
    const Template *t = find_template(key);
    Diag d = {code, pos, render(t->msg, key, vars, n), render(t->help, key, vars, n)};
    return d;
}

Diag diag(const char *code, Pos pos, const char *key, ...) {
    va_list ap;
    va_start(ap, key);
    Diag d = diag_va(code, pos, key, ap);
    va_end(ap);
    return d;
}

char *fill(const char *tmpl, ...) {
    const char *vars[32];
    int n = 0;
    va_list ap;
    va_start(ap, tmpl);
    for (;;) {
        const char *name = va_arg(ap, const char *);
        if (!name) break;
        if (n == 15) abort();
        vars[2 * n] = name;
        vars[2 * n + 1] = va_arg(ap, const char *);
        n++;
    }
    va_end(ap);
    return render(tmpl, "(inline)", vars, n);
}

char *where(Pos p) {
    if (g_package) return strf("%s:%d:%d", g_files[p.file].rel, p.line, p.col);
    return strf("%d:%d", p.line, p.col);
}

char *line_ref(Pos decl, Pos here) {
    if (g_package && decl.file != here.file) return strf("%s line %d", g_files[decl.file].rel, decl.line);
    return strf("%d", decl.line);
}

jmp_buf *g_catch;
Diag g_caught;

_Noreturn void report(Diag d) {
    if (g_catch) {
        g_caught = d;
        longjmp(*g_catch, 1);
    }
    fprintf(stderr, "error: %s at %s: %s\n  help: %s\n", d.code, where(d.pos), d.msg, d.help);
    exit(1);
}

_Noreturn void fail(const char *code, Pos pos, const char *key, ...) {
    va_list ap;
    va_start(ap, key);
    Diag d = diag_va(code, pos, key, ap);
    va_end(ap);
    report(d);
}
