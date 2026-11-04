/* The emitter: C99 per SPEC.md section 9. Every call is evaluated into its
 * own temporary t_N, in left-to-right order, before the statement that uses
 * it; void calls become expression statements. */
#include "common.h"

#include <stdarg.h>
#include <stdio.h>
#include <string.h>

typedef struct {
    Buf *out;
    int depth; /* indentation level */
    int temp;  /* next temporary number in this function */
} Emitter;

static void indent(Emitter *em) {
    for (int k = 0; k < em->depth; k++) buf_puts(em->out, "    ");
}

static const char *c_type(Type t) {
    return t == TY_BOOL ? "bool" : "int64_t";
}

static char *fmt(const char *f, ...) {
    va_list ap;
    va_start(ap, f);
    int n = vsnprintf(NULL, 0, f, ap);
    va_end(ap);
    char *s = xalloc((size_t)(n > 0 ? n : 0) + 1);
    va_start(ap, f);
    vsnprintf(s, (size_t)(n > 0 ? n : 0) + 1, f, ap);
    va_end(ap);
    return s;
}

/* A C string literal for the bytes. Printable ASCII stays as is, except
 * '"', '\\' and '?' (so no trigraph can form); everything else is a
 * three-digit octal escape. */
static void put_c_string(Buf *b, const char *bytes, size_t n) {
    buf_putc(b, '"');
    for (size_t k = 0; k < n; k++) {
        unsigned char c = (unsigned char)bytes[k];
        if (c >= 0x20 && c <= 0x7e && c != '"' && c != '\\' && c != '?') buf_putc(b, (char)c);
        else buf_printf(b, "\\%03o", c);
    }
    buf_putc(b, '"');
}

static char *emit_expr(Emitter *em, const Expr *e);

/* Evaluates the arguments into atoms, then the call itself. Returns the
 * atom holding the result, or NULL for a void call. */
static char *emit_call(Emitter *em, const Expr *e) {
    char *args[2] = {NULL, NULL};
    char **atoms = e->nargs > 2 ? xalloc(sizeof(char *) * (size_t)e->nargs) : args;
    for (int k = 0; k < e->nargs; k++) atoms[k] = emit_expr(em, e->args[k]);

    if (e->builtin >= 0) {
        const Builtin *b = &BUILTINS[e->builtin];
        if (b->form == OP_PRINT) {
            const Expr *s = e->args[0];
            indent(em);
            buf_puts(em->out, "motl_print(");
            put_c_string(em->out, s->bytes, s->nbytes);
            buf_printf(em->out, ", %zu);\n", s->nbytes);
            return NULL;
        }
        if (b->result == TY_VOID) {
            indent(em);
            buf_printf(em->out, "%s(%s);\n", b->c, atoms[0]);
            return NULL;
        }
        /* Section 9: C operators apply to already-evaluated temporaries.
         * This also keeps eq(xx, xx) from becoming a self-comparison,
         * which clang rejects under -Wtautological-compare. */
        if (b->form != OP_RUNTIME) {
            for (int k = 0; k < e->nargs; k++) {
                if (atoms[k][0] == 't' && atoms[k][1] == '_') continue;
                char *t = fmt("t_%d", em->temp++);
                indent(em);
                buf_printf(em->out, "%s %s = %s;\n", c_type(b->params[k]), t, atoms[k]);
                atoms[k] = t;
            }
        }
        char *t = fmt("t_%d", em->temp++);
        indent(em);
        buf_printf(em->out, "%s %s = ", c_type(b->result), t);
        switch (b->form) {
        case OP_RUNTIME:
            if (b->nparams == 1) buf_printf(em->out, "%s(%s);\n", b->c, atoms[0]);
            else buf_printf(em->out, "%s(%s, %s);\n", b->c, atoms[0], atoms[1]);
            break;
        case OP_INFIX:
            buf_printf(em->out, "%s %s %s;\n", atoms[0], b->c, atoms[1]);
            break;
        case OP_NOT:
            buf_printf(em->out, "!%s;\n", atoms[0]);
            break;
        case OP_PRINT:
            break;
        }
        return t;
    }

    const Func *f = e->func;
    Buf call = {0};
    buf_printf(&call, "m_%s(", f->name);
    for (int k = 0; k < e->nargs; k++) buf_printf(&call, "%s%s", k ? ", " : "", atoms[k]);
    buf_putc(&call, ')');
    indent(em);
    if (f->ret == TY_VOID) {
        buf_printf(em->out, "%s;\n", call.data);
        return NULL;
    }
    char *t = fmt("t_%d", em->temp++);
    buf_printf(em->out, "%s %s = %s;\n", c_type(f->ret), t, call.data);
    return t;
}

/* Returns a C atom (literal, variable or temporary) for the value of e. */
static char *emit_expr(Emitter *em, const Expr *e) {
    switch (e->kind) {
    case E_INT: return fmt("INT64_C(%lld)", (long long)e->ival);
    case E_BOOL: return e->bval ? "true" : "false";
    case E_NAME: return fmt("v_%s", e->name);
    case E_CALL: return emit_call(em, e);
    case E_STR: break; /* only ever the argument of print, handled there */
    }
    return NULL;
}

static void emit_block(Emitter *em, const Block *b);

static void emit_if(Emitter *em, const Stmt *s) {
    char *cond = emit_expr(em, s->expr);
    indent(em);
    buf_printf(em->out, "if (%s) {\n", cond);
    emit_block(em, s->then);
    if (s->els) {
        indent(em);
        buf_puts(em->out, "} else {\n");
        emit_block(em, s->els);
    }
    indent(em);
    buf_puts(em->out, "}\n");
}

static void emit_stmt(Emitter *em, const Stmt *s) {
    char *v;
    switch (s->kind) {
    case S_LET:
    case S_VAR:
        v = emit_expr(em, s->expr);
        indent(em);
        buf_printf(em->out, "%s v_%s = %s;\n", c_type(s->local->type), s->name, v);
        break;
    case S_ASSIGN:
        v = emit_expr(em, s->expr);
        indent(em);
        buf_printf(em->out, "v_%s = %s;\n", s->name, v);
        break;
    case S_DISCARD:
        v = emit_expr(em, s->expr);
        indent(em);
        buf_printf(em->out, "(void)%s;\n", v);
        break;
    case S_IF:
        emit_if(em, s);
        break;
    case S_WHILE:
        /* The condition's calls run before every test, so the loop is
         * for (;;) with the test inside. */
        indent(em);
        buf_puts(em->out, "for (;;) {\n");
        em->depth++;
        v = emit_expr(em, s->expr);
        indent(em);
        buf_printf(em->out, "if (!%s) break;\n", v);
        em->depth--;
        emit_block(em, s->then);
        indent(em);
        buf_puts(em->out, "}\n");
        break;
    case S_RETURN:
        if (s->expr) {
            v = emit_expr(em, s->expr);
            indent(em);
            buf_printf(em->out, "return %s;\n", v);
        } else {
            indent(em);
            buf_puts(em->out, "return;\n");
        }
        break;
    case S_CALL:
        emit_expr(em, s->expr);
        break;
    }
}

static void emit_block(Emitter *em, const Block *b) {
    em->depth++;
    for (int k = 0; k < b->n; k++) emit_stmt(em, b->stmts[k]);
    em->depth--;
}

static void emit_signature(Buf *out, const Func *f) {
    buf_printf(out, "static %s m_%s(", f->ret == TY_VOID ? "void" : c_type(f->ret), f->name);
    if (f->nparams == 0) buf_puts(out, "void");
    for (int k = 0; k < f->nparams; k++)
        buf_printf(out, "%s%s v_%s", k ? ", " : "", c_type(f->params[k].local->type), f->params[k].name);
    buf_putc(out, ')');
}

void emit(const Program *prog, Buf *out) {
    buf_puts(out, "/* Generated by motlc (C implementation). */\n");
    buf_puts(out, "#include \"motl_rt.h\"\n\n");
    for (int k = 0; k < prog->nfuncs; k++) {
        emit_signature(out, prog->funcs[k]);
        buf_puts(out, ";\n");
    }
    for (int k = 0; k < prog->nfuncs; k++) {
        const Func *f = prog->funcs[k];
        Emitter em = {out, 0, 0};
        buf_putc(out, '\n');
        emit_signature(out, f);
        buf_puts(out, " {\n");
        emit_block(&em, f->body);
        buf_puts(out, "}\n");
    }
    buf_puts(out, "\nint main(void) {\n");
    /* A function nobody calls would trip -Wunused-function. */
    for (int k = 0; k < prog->nfuncs; k++) {
        const Func *f = prog->funcs[k];
        if (!f->called && strcmp(f->name, "main") != 0) buf_printf(out, "    (void)m_%s;\n", f->name);
    }
    buf_puts(out, "    motl_start();\n    m_main();\n    return motl_finish();\n}\n");
}
