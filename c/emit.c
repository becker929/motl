/* The emitter: C99 per SPEC.md section 14. Every call is evaluated into its
 * own temporary t_N, in left-to-right order, before the statement that uses
 * it; every line of a function body has its own #line directive. */
#include "builtins.h"

#include <stdarg.h>
#include <stdio.h>
#include <string.h>

char *path_name(const Expr *e);
bool int_fits(uint64_t mag, bool negative, const Type *t);

typedef struct {
    Buf *out;
    int depth;
    int temp;
    int line;
    const char *path; /* #line path, as a C string literal */
    Item *fn;
    char *err;        /* the error code temporary of the last failing call */
} Em;

static Buf types_buf, consts_buf, protos_buf, bodies_buf;
static Vec done_types; /* names of struct types already defined */
static Program *PROG;
static Vec used_fns;   /* user functions called somewhere */

/* ---- output -------------------------------------------------------------- */

static void line(Em *em, const char *fmt, ...) {
    buf_printf(em->out, "#line %d %s\n", em->line, em->path);
    for (int k = 0; k < em->depth; k++) buf_puts(em->out, "    ");
    va_list ap;
    va_start(ap, fmt);
    char tmp[512];
    int n = vsnprintf(tmp, sizeof tmp, fmt, ap);
    va_end(ap);
    if (n >= 0 && (size_t)n < sizeof tmp) {
        buf_puts(em->out, tmp);
    } else {
        char *big = xalloc((size_t)n + 1);
        va_start(ap, fmt);
        vsnprintf(big, (size_t)n + 1, fmt, ap);
        va_end(ap);
        buf_puts(em->out, big);
    }
    buf_putc(em->out, '\n');
}

static char *tmp(Em *em) { return strf("t_%d", em->temp++); }

/* A C string literal: printable ASCII except " \ ?, octal escapes otherwise. */
static void put_c_string(Buf *b, const char *bytes, size_t n) {
    buf_putc(b, '"');
    for (size_t k = 0; k < n; k++) {
        unsigned char c = (unsigned char)bytes[k];
        if (c >= 0x20 && c <= 0x7e && c != '"' && c != '\\' && c != '?') buf_putc(b, (char)c);
        else buf_printf(b, "\\%03o", c);
    }
    buf_putc(b, '"');
}

static char *c_string(const char *bytes, size_t n) {
    Buf b = {0};
    put_c_string(&b, bytes, n);
    return buf_str(&b);
}

/* ---- types --------------------------------------------------------------- */

static const char *scalar_c(TKind k) {
    switch (k) {
    case TK_I8: return "int8_t";
    case TK_I16: return "int16_t";
    case TK_I32: return "int32_t";
    case TK_I64: return "int64_t";
    case TK_U8: return "uint8_t";
    case TK_U16: return "uint16_t";
    case TK_U32: return "uint32_t";
    case TK_U64: return "uint64_t";
    case TK_F32: return "float";
    case TK_F64: return "double";
    case TK_BOOL: return "bool";
    case TK_VOID: return "void";
    case TK_ENUM: return "uint32_t";
    case TK_FILE: return "motl_file";
    case TK_LISTENER: return "motl_listener";
    case TK_CONN: return "motl_conn";
    default: return "int64_t";
    }
}

/* runtime suffix of a numeric type: i8 ... f64 (enums are u32) */
static const char *suffix(const Type *t) {
    if (t->k == TK_ENUM) return "u32";
    return prim_name(t->k);
}

static char *mangle(const Type *t, bool mut) {
    switch (t->k) {
    case TK_ARRAY: return strf("a%llu_%s", (unsigned long long)t->n, mangle(t->elem, true));
    case TK_SLICE: return strf("%s_%s", mut ? "s" : "c", mangle(t->elem, true));
    case TK_OPT: return strf("o_%s", mangle(t->elem, true));
    case TK_STRUCT: return t->decl->cname;
    case TK_ENUM: return "u32";
    default: return (char *)prim_name(t->k);
    }
}

static const char *ctype_m(const Type *t, bool mut);

static bool type_done(const char *name) {
    for (int k = 0; k < done_types.len; k++) {
        if (strcmp(done_types.items[k], name) == 0) return true;
    }
    return false;
}

static void define_struct(const char *tag, const char *body) {
    vec_push(&done_types, (void *)tag);
    buf_printf(&types_buf, "struct %s {\n%s};\n\n", tag, body);
}

/* The C type of t; mut selects a slice of changeable elements. */
static const char *ctype_m(const Type *t, bool mut) {
    switch (t->k) {
    case TK_ARRAY:
    case TK_SLICE:
    case TK_OPT: {
        char *tag = t->k == TK_OPT || t->k == TK_ARRAY ? strf("t_0%s", mangle(t, true)) : strf("t_0%s", mangle(t, mut));
        if (!type_done(tag)) {
            const char *elem = ctype_m(t->elem, true);
            char *body;
            if (t->k == TK_ARRAY) body = strf("    %s t_0[%llu];\n", elem, (unsigned long long)t->n);
            else if (t->k == TK_SLICE) body = strf("    %s%s *t_0;\n    uint64_t t_1;\n", mut ? "" : "const ", elem);
            else body = strf("    bool t_0;\n    %s t_1;\n", elem);
            define_struct(tag, body);
        }
        return strf("struct %s", tag);
    }
    case TK_STRUCT: {
        Item *s = t->decl;
        if (!type_done(s->cname)) {
            Buf b = {0};
            for (int k = 0; k < s->nfields; k++) {
                const char *ft = ctype_m(s->fields[k].ty, true);
                buf_printf(&b, "    %s v_%s;\n", ft, s->fields[k].name);
            }
            define_struct(s->cname, buf_str(&b));
        }
        return strf("struct %s", s->cname);
    }
    default:
        return scalar_c(t->k);
    }
}

static const char *ctype(const Type *t) { return ctype_m(t, true); }

static const char *zero_of(const Type *t) {
    switch (t->k) {
    case TK_ARRAY: case TK_SLICE: case TK_OPT: case TK_STRUCT: case TK_FILE: case TK_LISTENER: case TK_CONN:
        return "{0}";
    case TK_BOOL:
        return "false";
    default:
        return "0";
    }
}

/* ---- literals ------------------------------------------------------------ */

static char *int_literal(uint64_t mag, bool negative, const Type *t) {
    if (mag == 0) negative = false;
    if (t->k == TK_I64) {
        if (negative && mag == (uint64_t)INT64_MAX + 1) return "(-INT64_C(9223372036854775807) - 1)";
        return strf("%sINT64_C(%llu)", negative ? "-" : "", (unsigned long long)mag);
    }
    if (t->k == TK_U64) return strf("UINT64_C(%llu)", (unsigned long long)mag);
    if (t->k == TK_U32) return strf("UINT32_C(%llu)", (unsigned long long)mag);
    if (t->k == TK_I32 && negative && mag == 2147483648u) return "(-INT32_C(2147483647) - 1)";
    return strf("%s%llu", negative ? "-" : "", (unsigned long long)mag);
}

static char *literal_atom(const Expr *e) {
    const Expr *base = e->lit_of ? e->lit_of : e;
    bool neg = e->lit_of != NULL;
    if (base->kind == E_INT) return int_literal(base->ival, neg, e->type);
    const char *text = base->text;
    return strf("%s%s%s", neg ? "-" : "", text, e->type->k == TK_F32 ? "f" : "");
}

/* ---- expressions --------------------------------------------------------- */

static char *emit_expr(Em *em, Expr *e);

static bool is_temp(const char *atom) { return atom[0] == 't' && atom[1] == '_' && atom[2] >= '0' && atom[2] <= '9'; }

/* Does evaluating e pass anything as inout (so it may change a variable)? */
static bool has_inout(const Expr *e) {
    if (!e) return false;
    switch (e->kind) {
    case E_SOME: case E_CONV: return has_inout(e->inner);
    case E_ARRAY:
        for (int k = 0; k < e->nelems; k++) {
            if (has_inout(e->elems[k])) return true;
        }
        return false;
    case E_STRUCT:
        for (int k = 0; k < e->nfields; k++) {
            if (has_inout(e->fields[k].value)) return true;
        }
        return false;
    case E_PATH: case E_CALL:
        for (int k = 0; k < e->nsegs; k++) {
            if (e->segs[k].kind != SEG_FIELD && (has_inout(e->segs[k].index) || has_inout(e->segs[k].hi))) return true;
        }
        for (int k = 0; k < e->nargs; k++) {
            if (e->args[k].mode != MODE_LET || has_inout(e->args[k].expr)) return true;
        }
        return false;
    default:
        return false;
    }
}

/* Copy an atom into a temporary of type t. */
static char *to_temp(Em *em, const char *atom, const Type *t) {
    if (is_temp(atom)) return (char *)atom;
    char *v = tmp(em);
    line(em, "%s %s = %s;", ctype(t), v, atom);
    return v;
}

/* The C place for a local: inout parameters are pointers (except slices). */
static char *local_place(const Local *l) {
    if (l->kind == L_PARAM && l->mode == MODE_INOUT && l->type->k != TK_SLICE) return strf("(*v_%s)", l->name);
    return strf("v_%s", l->name);
}

/* Emits the index checks of a path's first `upto` segments and returns the
 * C place (an lvalue, or for a constant a const lvalue). */
static char *emit_place(Em *em, Expr *e, int upto) {
    char *p;
    if (e->root == R_LOCAL) {
        p = local_place(e->local);
    } else {
        e->item->used = true; /* a constant: emitted only if some C uses it */
        p = e->item->cname;
    }
    Type *t = e->root == R_LOCAL ? e->local->type : e->item->cty;
    for (int k = e->nprefix; k < upto; k++) {
        Seg *s = &e->segs[k];
        if (s->kind == SEG_FIELD) {
            p = strf("%s.v_%s", p, s->name);
        } else {
            char *idx = emit_expr(em, s->index);
            char *len = t->k == TK_ARRAY ? strf("UINT64_C(%llu)", (unsigned long long)t->n) : strf("%s.t_1", p);
            char *v = tmp(em);
            line(em, "uint64_t %s = motl_check_index(%s, %s);", v, idx, len);
            p = strf("%s.t_0[%s]", p, v);
        }
        t = e->seg_types[k];
    }
    return p;
}

/* A slice argument: base[lo..hi] or a slice by name. Returns an atom of the
 * slice struct (mut: elements changeable). */
static char *emit_slice(Em *em, Expr *x, bool mut, char **ptr, char **len) {
    Type *st = x->type; /* []T */
    const char *ct = ctype_m(st, mut);
    bool sliced = x->kind == E_PATH && x->nsegs > 0 && x->segs[x->nsegs - 1].kind == SEG_SLICE;
    if (!sliced) {
        char *base = emit_expr(em, x);
        char *v = tmp(em);
        line(em, "%s %s = {%s.t_0, %s.t_1};", ct, v, base, base);
        *ptr = strf("%s.t_0", v);
        *len = strf("%s.t_1", v);
        return v;
    }
    char *base = emit_place(em, x, x->nsegs - 1);
    Type *bt = x->nsegs - 1 > x->nprefix ? x->seg_types[x->nsegs - 2]
               : x->root == R_LOCAL           ? x->local->type
                                              : x->item->cty;
    Seg *s = &x->segs[x->nsegs - 1];
    char *lo = emit_expr(em, s->index);
    if (!is_temp(lo) && has_inout(s->hi)) lo = to_temp(em, lo, &T_U64);
    char *hi = emit_expr(em, s->hi);
    char *blen = bt->k == TK_ARRAY ? strf("UINT64_C(%llu)", (unsigned long long)bt->n) : strf("%s.t_1", base);
    char *c = tmp(em);
    line(em, "uint64_t %s = motl_check_slice(%s, %s, %s);", c, lo, hi, blen);
    char *n = tmp(em);
    line(em, "uint64_t %s = motl_sub_u64(%s, %s);", n, hi, c);
    char *v = tmp(em);
    line(em, "%s %s = {%s.t_0 + %s, %s};", ct, v, base, c, n);
    *ptr = strf("%s.t_0", v);
    *len = strf("%s.t_1", v);
    return v;
}

static void mark_used(Item *f) {
    for (int k = 0; k < used_fns.len; k++) {
        if (used_fns.items[k] == f) return;
    }
    vec_push(&used_fns, f);
}

static char *where_string(Pos p) { return strf("\"%s\"", where(p)); }

/* fill(value) of array type t, into a new temporary. */
static bool is_zero(const Expr *e) {
    if (e->kind == E_INT) return e->ival == 0;
    if (e->lit_of) return e->lit_of->kind == E_INT && e->lit_of->ival == 0;
    if (e->kind == E_BOOL) return !e->bval;
    if (e->kind == E_CALL && e->builtin == B_FILL && e->nargs == 1) return is_zero(e->args[0].expr);
    return false;
}

static char *emit_fill(Em *em, Expr *e) {
    Type *t = e->type;
    char *v = tmp(em);
    if (is_zero(e->args[0].expr)) {
        line(em, "%s %s = {0};", ctype(t), v);
        return v;
    }
    char *val = emit_expr(em, e->args[0].expr);
    val = to_temp(em, val, t->elem);
    line(em, "%s %s = {0};", ctype(t), v);
    char *i = tmp(em);
    line(em, "uint64_t %s = 0;", i);
    line(em, "while (1) {");
    em->depth++;
    char *c = tmp(em);
    line(em, "bool %s = %s < UINT64_C(%llu);", c, i, (unsigned long long)t->n);
    line(em, "if (!%s) {", c);
    line(em, "    break;");
    line(em, "}");
    line(em, "%s.t_0[%s] = %s;", v, i, val);
    line(em, "%s = motl_add_u64(%s, 1);", i, i);
    em->depth--;
    line(em, "}");
    return v;
}

/* The arguments of a call, as C argument text, in order. */
typedef struct {
    Buf text;
    int n;
} ArgList;

static void arg_add(ArgList *a, const char *s) {
    buf_printf(&a->text, "%s%s", a->n ? ", " : "", s);
    a->n++;
}

static char *emit_shared(Em *em, Expr *e) {
    const Builtin *b = &BUILTINS[e->builtin];
    char *atoms[3];
    for (int k = 0; k < e->nargs; k++) {
        atoms[k] = emit_expr(em, e->args[k].expr);
        bool later = false;
        for (int j = k + 1; j < e->nargs; j++) later = later || has_inout(e->args[j].expr);
        if (later) atoms[k] = to_temp(em, atoms[k], e->args[k].expr->type);
    }
    Type *T = e->op_type;
    const char *ct = ctype(T);
    char *v;
    switch (b->id) {
    case B_EXPECT_EQ: {
        const char *fn = T->k == TK_BOOL ? "motl_expect_eq_bool" : is_sint(T) ? "motl_expect_eq_i64" : "motl_expect_eq_u64";
        line(em, "%s(%s, %s, %s);", fn, atoms[0], atoms[1], where_string(e->pos));
        return NULL;
    }
    case B_FMA:
        v = tmp(em);
        line(em, "%s %s = motl_fma_%s(%s, %s, %s);", ct, v, suffix(T), atoms[0], atoms[1], atoms[2]);
        return v;
    default:
        break;
    }
    static const char *const cmp[] = {"==", "!=", "<", "<=", ">", ">="};
    if (b->id >= B_EQ && b->id <= B_GE) {
        char *a0 = to_temp(em, atoms[0], T), *a1 = to_temp(em, atoms[1], T);
        v = tmp(em);
        line(em, "bool %s = %s %s %s;", v, a0, cmp[b->id - B_EQ], a1);
        return v;
    }
    if (is_float(T)) {
        char *a0 = to_temp(em, atoms[0], T);
        v = tmp(em);
        if (b->id == B_NEG) {
            line(em, "%s %s = -%s;", ct, v, a0);
            return v;
        }
        char *a1 = to_temp(em, atoms[1], T);
        const char *op = b->id == B_ADD ? "+" : b->id == B_SUB ? "-" : b->id == B_MUL ? "*" : "/";
        line(em, "%s %s = %s %s %s;", ct, v, a0, op, a1);
        return v;
    }
    v = tmp(em);
    if (b->nparams == 1) line(em, "%s %s = motl_%s_%s(%s);", ct, v, b->cname, suffix(T), atoms[0]);
    else line(em, "%s %s = motl_%s_%s(%s, %s);", ct, v, b->cname, suffix(T), atoms[0], atoms[1]);
    return v;
}

/* One argument of a user or runtime function, appended to args. */
static void emit_arg(Em *em, Expr *call, int k, Mode pm, Type *pt, ArgList *args, bool runtime, bool snapshot) {
    Arg *a = &call->args[k];
    Expr *x = a->expr;
    if (pt->k == TK_SLICE) {
        char *ptr, *len;
        char *s = emit_slice(em, x, pm == MODE_INOUT, &ptr, &len);
        if (runtime) {
            arg_add(args, ptr);
            arg_add(args, len);
        } else {
            arg_add(args, s);
        }
        return;
    }
    if (pm == MODE_INOUT) {
        char *p = emit_place(em, x, x->nsegs);
        arg_add(args, strf("&%s", p));
        return;
    }
    if (pm == MODE_SINK) {
        arg_add(args, local_place(x->local));
        return;
    }
    char *atom = emit_expr(em, x);
    if (snapshot) atom = to_temp(em, atom, x->type);
    if (runtime && pt->k == TK_ARRAY) {
        for (uint64_t j = 0; j < pt->n; j++) arg_add(args, strf("%s.t_0[%llu]", atom, (unsigned long long)j));
        return;
    }
    arg_add(args, atom);
}

static bool later_inout(Expr *e, int k) {
    for (int j = k + 1; j < e->nargs; j++) {
        if (e->args[j].mode != MODE_LET || has_inout(e->args[j].expr)) return true;
    }
    return false;
}

static char *emit_call(Em *em, Expr *e) {
    em->err = NULL;
    if (e->item) {
        Item *f = e->item;
        mark_used(f);
        ArgList args = {{0}, 0};
        for (int k = 0; k < e->nargs; k++)
            emit_arg(em, e, k, f->params[k].mode, f->params[k].ty, &args, false, later_inout(e, k));
        if (f->etype) {
            char *out = NULL;
            if (f->rtype) {
                out = tmp(em);
                line(em, "%s %s = %s;", ctype(f->rtype), out, zero_of(f->rtype));
                arg_add(&args, strf("&%s", out));
            }
            char *r = tmp(em);
            line(em, "uint32_t %s = %s(%s);", r, f->cname, buf_str(&args.text));
            em->err = r;
            return out;
        }
        if (!f->rtype) {
            line(em, "%s(%s);", f->cname, buf_str(&args.text));
            return NULL;
        }
        char *v = tmp(em);
        line(em, "%s %s = %s(%s);", ctype(f->rtype), v, f->cname, buf_str(&args.text));
        return v;
    }
    const Builtin *b = &BUILTINS[e->builtin];
    if (b->bk == BK_SHARED) return emit_shared(em, e);
    switch (b->id) {
    case B_PRINT: {
        Expr *s = e->args[0].expr;
        line(em, "motl_print(%s, %zu);", c_string(s->bytes, s->nbytes), s->nbytes);
        return NULL;
    }
    case B_BYTES_OF: {
        Expr *s = e->args[0].expr;
        Buf b2 = {0};
        for (size_t k = 0; k < s->nbytes; k++) buf_printf(&b2, "%s%u", k ? ", " : "", (unsigned char)s->bytes[k]);
        char *v = tmp(em);
        line(em, "%s %s = {{%s}};", ctype(e->type), v, buf_str(&b2));
        return v;
    }
    case B_FILL:
        return emit_fill(em, e);
    case B_LEN: {
        Expr *x = e->args[0].expr;
        Type *t = e->op_type;
        if (x->type && x->type->k == TK_SLICE && x->kind == E_PATH && x->nsegs > 0 &&
            x->segs[x->nsegs - 1].kind == SEG_SLICE) {
            char *ptr, *len;
            emit_slice(em, x, false, &ptr, &len);
            char *v = tmp(em);
            line(em, "uint64_t %s = %s;", v, len);
            return v;
        }
        char *atom = emit_expr(em, x);
        if (t->k == TK_ARRAY) {
            line(em, "(void)%s;", atom); /* evaluated, for its index checks and calls */
            return strf("UINT64_C(%llu)", (unsigned long long)t->n);
        }
        char *v = tmp(em);
        line(em, "uint64_t %s = %s.t_1;", v, atom);
        return v;
    }
    case B_IS_SOME: {
        char *atom = emit_expr(em, e->args[0].expr);
        char *v = tmp(em);
        line(em, "bool %s = %s.t_0;", v, atom);
        return v;
    }
    case B_SWAP_ELEMS: {
        Expr *x = e->args[0].expr;
        Type *t = x->type;
        char *p = emit_place(em, x, x->nsegs);
        char *i = emit_expr(em, e->args[1].expr);
        if (!is_temp(i) && has_inout(e->args[2].expr)) i = to_temp(em, i, &T_U64);
        char *j = emit_expr(em, e->args[2].expr);
        char *len = t->k == TK_ARRAY ? strf("UINT64_C(%llu)", (unsigned long long)t->n) : strf("%s.t_1", p);
        char *ci = tmp(em), *cj = tmp(em), *sv = tmp(em);
        line(em, "uint64_t %s = motl_check_index(%s, %s);", ci, i, len);
        line(em, "uint64_t %s = motl_check_index(%s, %s);", cj, j, len);
        line(em, "%s %s = %s.t_0[%s];", ctype(t->elem), sv, p, ci);
        line(em, "%s.t_0[%s] = %s.t_0[%s];", p, ci, p, cj);
        line(em, "%s.t_0[%s] = %s;", p, cj, sv);
        return NULL;
    }
    case B_AND:
    case B_OR:
    case B_NOT: {
        char *a0 = emit_expr(em, e->args[0].expr);
        if (b->id == B_NOT) {
            char *v = tmp(em);
            line(em, "bool %s = !%s;", v, a0);
            return v;
        }
        a0 = to_temp(em, a0, &T_BOOL);
        char *a1 = to_temp(em, emit_expr(em, e->args[1].expr), &T_BOOL);
        char *v = tmp(em);
        line(em, "bool %s = %s %s %s;", v, a0, b->id == B_AND ? "&&" : "||", a1);
        return v;
    }
    case B_PRINT_I64:
    case B_PRINT_U64:
    case B_PRINT_BOOL: {
        char *a0 = emit_expr(em, e->args[0].expr);
        line(em, "motl_%s(%s);", b->cname, a0);
        return NULL;
    }
    case B_PRINT_BYTES: {
        char *ptr, *len;
        emit_slice(em, e->args[0].expr, false, &ptr, &len);
        line(em, "motl_print_bytes(%s, %s);", ptr, len);
        return NULL;
    }
    case B_EXIT: {
        char *a0 = emit_expr(em, e->args[0].expr);
        line(em, "motl_exit(%s);", a0);
        return NULL;
    }
    case B_EXPECT: {
        char *a0 = emit_expr(em, e->args[0].expr);
        line(em, "motl_expect(%s, %s);", a0, where_string(e->pos));
        return NULL;
    }
    case B_CLOCK_MONO_NS: {
        char *v = tmp(em);
        line(em, "uint64_t %s = motl_clock_mono_ns();", v);
        return v;
    }
    case B_SLEEP_MS: {
        char *a0 = emit_expr(em, e->args[0].expr);
        line(em, "motl_sleep_ms(%s);", a0);
        return NULL;
    }
    case B_CONN_ABORT: {
        /* the one runtime function that takes a handle and can't fail */
        ArgList args = {{0}, 0};
        emit_arg(em, e, 0, b->modes[0], b->params[0], &args, true, false);
        line(em, "motl_conn_abort(%s);", buf_str(&args.text));
        return NULL;
    }
    default:
        break;
    }
    /* runtime functions and copy_bytes: fallible, results through a pointer */
    ArgList args = {{0}, 0};
    for (int k = 0; k < e->nargs; k++) emit_arg(em, e, k, b->modes[k], b->params[k], &args, true, later_inout(e, k));
    char *out = NULL;
    if (b->result->k != TK_VOID) {
        out = tmp(em);
        line(em, "%s %s = %s;", ctype(b->result), out, zero_of(b->result));
        arg_add(&args, strf("&%s", out));
    }
    char *r = tmp(em);
    line(em, "uint32_t %s = motl_%s(%s);", r, b->cname, buf_str(&args.text));
    em->err = r;
    return out;
}

static char *emit_conv(Em *em, Expr *e) {
    char *a = emit_expr(em, e->inner);
    Type *from = e->inner->type, *to = e->type;
    static const char *const kws[] = {"as", "truncate", "bitcast"};
    char *v = tmp(em);
    if (to->k == TK_ENUM) {
        char *u = a;
        if (from->k != TK_U32) {
            u = tmp(em);
            line(em, "uint32_t %s = motl_as_%s_u32(%s);", u, suffix(from), a);
        } else {
            u = to_temp(em, a, &T_U32);
        }
        char *c = tmp(em);
        line(em, "bool %s = %s < UINT32_C(%d);", c, u, to->decl->nvariants);
        line(em, "if (!%s) {", c);
        line(em, "    motl_trap(MOTL_TRAP_CONVERSION);");
        line(em, "}");
        line(em, "uint32_t %s = %s;", v, u);
        return v;
    }
    if (from->k == TK_ENUM && to->k == TK_U32) {
        line(em, "uint32_t %s = %s;", v, a);
        return v;
    }
    line(em, "%s %s = motl_%s_%s_%s(%s);", ctype(to), v, kws[e->conv], suffix(from), suffix(to), a);
    return v;
}

static char *emit_expr(Em *em, Expr *e) {
    if (e->is_lit) return literal_atom(e);
    switch (e->kind) {
    case E_INT:
    case E_FLOAT:
        return literal_atom(e);
    case E_BOOL:
        return e->bval ? "true" : "false";
    case E_STR:
        return "0";
    case E_NONE: {
        char *v = tmp(em);
        line(em, "%s %s = {0};", ctype(e->type), v);
        return v;
    }
    case E_SOME: {
        char *a = emit_expr(em, e->inner);
        char *v = tmp(em);
        line(em, "%s %s = {true, %s};", ctype(e->type), v, a);
        return v;
    }
    case E_CONV:
        return emit_conv(em, e);
    case E_ARRAY: {
        char **atoms = xalloc(sizeof(char *) * (size_t)(e->nelems + 1));
        for (int k = 0; k < e->nelems; k++) {
            atoms[k] = emit_expr(em, e->elems[k]);
            bool later = false;
            for (int j = k + 1; j < e->nelems; j++) later = later || has_inout(e->elems[j]);
            if (later) atoms[k] = to_temp(em, atoms[k], e->elems[k]->type);
        }
        Buf b = {0};
        for (int k = 0; k < e->nelems; k++) buf_printf(&b, "%s%s", k ? ", " : "", atoms[k]);
        char *v = tmp(em);
        line(em, "%s %s = {{%s}};", ctype(e->type), v, buf_str(&b));
        return v;
    }
    case E_STRUCT: {
        char **atoms = xalloc(sizeof(char *) * (size_t)(e->nfields + 1));
        for (int k = 0; k < e->nfields; k++) {
            atoms[k] = emit_expr(em, e->fields[k].value);
            bool later = false;
            for (int j = k + 1; j < e->nfields; j++) later = later || has_inout(e->fields[j].value);
            if (later) atoms[k] = to_temp(em, atoms[k], e->fields[k].value->type);
        }
        Buf b = {0};
        for (int k = 0; k < e->nfields; k++) buf_printf(&b, "%s%s", k ? ", " : "", atoms[k]);
        char *v = tmp(em);
        line(em, "%s %s = {%s};", ctype(e->type), v, buf_str(&b));
        return v;
    }
    case E_PATH:
        if (e->root == R_ENUM || (e->root == R_MODULE && e->item && e->item->kind == IT_ENUM))
            return strf("UINT32_C(%d)", e->variant);
        return emit_place(em, e, e->nsegs);
    case E_CALL:
        return emit_call(em, e);
    }
    return "0";
}

/* ---- statements ---------------------------------------------------------- */

static void emit_block(Em *em, Block *b);
static void emit_stmt(Em *em, Stmt *s);

static void emit_else(Em *em, ElseClause *ec, int stmt_line) {
    line(em, "if (%s != 0) {", em->err);
    em->depth++;
    if (ec->local) line(em, "uint32_t v_%s = motl_sub_u32(%s, 1);", ec->local->name, em->err);
    em->depth--;
    emit_block(em, ec->block);
    em->line = stmt_line;
    line(em, "}");
}

static void emit_return_value(Em *em, const char *atom) {
    Item *f = em->fn;
    if (f->kind == IT_FN && f->etype) {
        if (atom) line(em, "*t_0r = %s;", atom);
        line(em, "return 0;");
    } else if (atom) {
        line(em, "return %s;", atom);
    } else {
        line(em, "return;");
    }
}

static void emit_stmt(Em *em, Stmt *s) {
    em->line = s->pos.line;
    switch (s->kind) {
    case S_LET:
    case S_VAR: {
        Type *t = s->local->type;
        if (!s->ec) {
            Expr *init = s->expr;
            if (init->kind == E_CALL && init->builtin == B_FILL && !init->item && is_zero(init->args[0].expr)) {
                line(em, "%s v_%s = {0};", ctype(t), s->name);
                break;
            }
            char *a = emit_expr(em, init);
            line(em, "%s v_%s = %s;", ctype(t), s->name, a);
            break;
        }
        Expr *init = s->expr;
        char *a = emit_expr(em, init);
        if (em->err && init->kind == E_CALL) {
            emit_else(em, s->ec, s->pos.line);
            line(em, "%s v_%s = %s;", ctype(t), s->name, a);
        } else {
            char *o = to_temp(em, a, init->type);
            line(em, "if (!%s.t_0) {", o);
            emit_block(em, s->ec->block);
            em->line = s->pos.line;
            line(em, "}");
            line(em, "%s v_%s = %s.t_1;", ctype(t), s->name, o);
        }
        break;
    }
    case S_ASSIGN: {
        Expr *tg = s->target;
        char *p = emit_place(em, tg, tg->nsegs);
        char *a = emit_expr(em, s->expr);
        line(em, "%s = %s;", p, a);
        break;
    }
    case S_DISCARD: {
        char *a = emit_expr(em, s->expr);
        line(em, "(void)%s;", a);
        break;
    }
    case S_IF: {
        char *c = emit_expr(em, s->expr);
        line(em, "if (%s) {", c);
        emit_block(em, s->then);
        em->line = s->pos.line;
        if (s->els || s->elif) {
            line(em, "} else {");
            if (s->els) {
                emit_block(em, s->els);
            } else {
                em->depth++;
                emit_stmt(em, s->elif);
                em->depth--;
            }
            em->line = s->pos.line;
        }
        line(em, "}");
        break;
    }
    case S_WHILE: {
        line(em, "while (1) {");
        em->depth++;
        char *c = emit_expr(em, s->expr);
        line(em, "if (!%s) {", c);
        line(em, "    break;");
        line(em, "}");
        em->depth--;
        emit_block(em, s->then);
        em->line = s->pos.line;
        line(em, "}");
        break;
    }
    case S_FOR: {
        Type *T = s->local->type;
        const char *ct = ctype(T);
        char *lo = emit_expr(em, s->expr);
        lo = to_temp(em, lo, T);
        char *hi = to_temp(em, emit_expr(em, s->hi), T);
        char *i = tmp(em);
        line(em, "%s %s = %s;", ct, i, lo);
        line(em, "while (1) {");
        em->depth++;
        char *c = tmp(em);
        line(em, "bool %s = %s < %s;", c, i, hi);
        line(em, "if (!%s) {", c);
        line(em, "    break;");
        line(em, "}");
        line(em, "%s v_%s = %s;", ct, s->name, i);
        /* i < hi, so i + 1 fits */
        line(em, "%s = motl_add_%s(%s, 1);", i, suffix(T), i);
        em->depth--;
        emit_block(em, s->then);
        em->line = s->pos.line;
        line(em, "}");
        break;
    }
    case S_MATCH: {
        Type *T = s->expr->type;
        char *v = to_temp(em, emit_expr(em, s->expr), T);
        int n = s->narms;
        for (int k = 0; k < n; k++) {
            Arm *a = &s->arms[k];
            bool last_enum = s->enum_match && k == n - 1;
            if (last_enum) {
                line(em, k == 0 ? "{" : "} else {");
            } else {
                Buf c = {0};
                for (int j = 0; j < a->nvalues; j++) {
                    Expr *x = a->values[j];
                    char *atom = x->root == R_ENUM || x->root == R_MODULE ? strf("UINT32_C(%d)", x->variant) : literal_atom(x);
                    buf_printf(&c, "%s%s == %s", j ? " || " : "", v, atom);
                }
                line(em, k == 0 ? "if (%s) {" : "} else if (%s) {", buf_str(&c));
            }
            emit_block(em, a->block);
            em->line = s->pos.line;
        }
        if (s->else_arm) {
            line(em, "} else {");
            emit_block(em, s->else_arm);
            em->line = s->pos.line;
        }
        line(em, "}");
        break;
    }
    case S_RETURN: {
        char *a = s->expr ? emit_expr(em, s->expr) : NULL;
        emit_return_value(em, a);
        break;
    }
    case S_FAIL: {
        char *a = emit_expr(em, s->expr);
        char *v = tmp(em);
        line(em, "uint32_t %s = motl_add_u32(%s, 1);", v, a);
        line(em, "return %s;", v);
        break;
    }
    case S_BREAK:
        line(em, "break;");
        break;
    case S_CONTINUE:
        line(em, "continue;");
        break;
    case S_CALL:
        emit_expr(em, s->expr);
        if (s->ec && em->err) emit_else(em, s->ec, s->pos.line);
        if (s->is_exit) line(em, "motl_trap_internal();");
        break;
    }
}

static void emit_block(Em *em, Block *b) {
    em->depth++;
    for (int k = 0; k < b->n; k++) emit_stmt(em, b->stmts[k]);
    em->depth--;
}

/* ---- functions ----------------------------------------------------------- */

static char *signature(Item *f) {
    Buf b = {0};
    if (f->kind == IT_TEST) {
        buf_printf(&b, "static void %s(void)", f->cname);
        return buf_str(&b);
    }
    const char *ret = f->etype ? "uint32_t" : f->rtype ? ctype(f->rtype) : "void";
    buf_printf(&b, "static %s %s(", ret, f->cname);
    int n = 0;
    for (int k = 0; k < f->nparams; k++) {
        Param *p = &f->params[k];
        const char *ct;
        if (p->ty->k == TK_SLICE) ct = ctype_m(p->ty, p->mode == MODE_INOUT);
        else if (p->mode == MODE_INOUT) ct = strf("%s *", ctype(p->ty));
        else ct = ctype(p->ty);
        bool ptr = ct[strlen(ct) - 1] == '*';
        buf_printf(&b, "%s%s%sv_%s", n++ ? ", " : "", ct, ptr ? "" : " ", p->name);
    }
    if (f->etype && f->rtype) buf_printf(&b, "%s%s *t_0r", n++ ? ", " : "", ctype(f->rtype));
    if (n == 0) buf_puts(&b, "void");
    buf_putc(&b, ')');
    return buf_str(&b);
}

static void emit_function(Item *f, const char *path) {
    Em em = {&bodies_buf, 0, 0, f->body->open.line, path, f, NULL};
    buf_printf(&bodies_buf, "\n%s {\n", signature(f));
    emit_block(&em, f->body);
    if (f->kind == IT_FN && f->etype && !f->body->ends) {
        em.line = f->body->close.line;
        em.depth = 1;
        line(&em, "return 0;");
    }
    em.line = f->body->close.line;
    em.depth = 0;
    line(&em, "}");
}

static char *const_init(Expr *e) {
    if (e->is_lit) return literal_atom(e);
    switch (e->kind) {
    case E_BOOL: return e->bval ? "true" : "false";
    case E_PATH: return strf("UINT32_C(%d)", e->variant);
    case E_ARRAY: {
        Buf b = {0};
        for (int k = 0; k < e->nelems; k++) buf_printf(&b, "%s%s", k ? ", " : "", const_init(e->elems[k]));
        return strf("{{%s}}", buf_str(&b));
    }
    case E_STRUCT: {
        Buf b = {0};
        for (int k = 0; k < e->nfields; k++) buf_printf(&b, "%s%s", k ? ", " : "", const_init(e->fields[k].value));
        return strf("{%s}", buf_str(&b));
    }
    case E_CALL: {
        Expr *s = e->args[0].expr;
        Buf b = {0};
        for (size_t k = 0; k < s->nbytes; k++) buf_printf(&b, "%s%u", k ? ", " : "", (unsigned char)s->bytes[k]);
        return strf("{{%s}}", buf_str(&b));
    }
    default:
        return "0";
    }
}

static const char *line_path(Item *f) { return c_string(g_files[f->mod->file].disk, strlen(g_files[f->mod->file].disk)); }

void emit_program(Program *p, Buf *out) {
    PROG = p;
    for (int m = 0; m < p->nmods; m++) {
        for (int k = 0; k < p->mods[m]->nitems; k++) {
            if (p->mods[m]->items[k]->kind == IT_CONST) p->mods[m]->items[k]->used = false;
        }
    }
    /* C names */
    for (int m = 0; m < p->nmods; m++) {
        Module *mod = p->mods[m];
        for (int k = 0; k < mod->nitems; k++) {
            Item *it = mod->items[k];
            if (it->kind == IT_TEST) it->cname = strf("t_%d", it->test_index);
            else it->cname = strf("%s%s", mod->cprefix, it->name);
        }
    }
    Vec fns = {0};
    for (int m = 0; m < p->nmods; m++) {
        Module *mod = p->mods[m];
        for (int k = 0; k < mod->nitems; k++) {
            Item *it = mod->items[k];
            if (it->kind == IT_FN || (it->kind == IT_TEST && p->test_mode)) vec_push(&fns, it);
        }
    }
    for (int k = 0; k < fns.len; k++) {
        Item *f = fns.items[k];
        buf_printf(&protos_buf, "%s;\n", signature(f));
        emit_function(f, line_path(f));
    }
    /* constants that are used */
    for (int m = 0; m < p->nmods; m++) {
        Module *mod = p->mods[m];
        for (int k = 0; k < mod->nitems; k++) {
            Item *c = mod->items[k];
            if (c->kind != IT_CONST || !c->used) continue;
            buf_printf(&consts_buf, "static const %s %s = %s;\n", ctype(c->cty), c->cname, const_init(c->value));
        }
    }
    buf_puts(out, "/* Generated by motlc (C implementation). */\n#include \"motl_rt.h\"\n\n");
    buf_puts(out, buf_str(&types_buf));
    if (consts_buf.len) {
        buf_puts(out, buf_str(&consts_buf));
        buf_putc(out, '\n');
    }
    buf_puts(out, buf_str(&protos_buf));
    buf_puts(out, buf_str(&bodies_buf));
    Item *main_fn = NULL;
    if (p->main) {
        for (int k = 0; k < p->main->nitems; k++) {
            Item *it = p->main->items[k];
            if (it->kind == IT_FN && strcmp(it->name, "main") == 0) main_fn = it;
        }
    }
    if (!p->test_mode) {
        buf_puts(out, "\nint main(void) {\n");
        if (main_fn) mark_used(main_fn);
    } else {
        buf_puts(out, "\nstatic const char *const t_0names[] = {");
        for (int k = 0; k < p->ntests; k++) {
            Item *t = p->tests[k];
            Buf name = {0};
            buf_printf(&name, "%s: ", t->mod->path);
            buf_put(&name, t->desc, t->desc_len);
            buf_printf(out, "%s\n    %s", k ? "," : "", c_string(name.data, name.len));
        }
        if (p->ntests == 0) buf_puts(out, "\n    0");
        buf_puts(out, "\n};\n\nint main(int argc, char **argv) {\n");
    }
    for (int k = 0; k < fns.len; k++) {
        Item *f = fns.items[k];
        if (f->kind == IT_TEST) continue;
        bool used = false;
        for (int j = 0; j < used_fns.len; j++) used = used || used_fns.items[j] == f;
        /* static functions nothing calls would trip -Wunused-function */
        if (!used) buf_printf(out, "    (void)%s;\n", f->cname);
    }
    buf_puts(out, "    motl_start();\n");
    if (!p->test_mode) {
        if (main_fn) buf_printf(out, "    %s();\n", main_fn->cname);
        buf_puts(out, "    return motl_finish();\n}\n");
        return;
    }
    buf_printf(out, "    motl_test_start(argc, argv, %d, t_0names);\n", p->ntests);
    buf_printf(out, "    int64_t t_%d = motl_test_next();\n", p->ntests);
    buf_printf(out, "    switch (t_%d) {\n", p->ntests);
    for (int k = 0; k < p->ntests; k++) buf_printf(out, "    case %d:\n        t_%d();\n        break;\n", k, k);
    buf_puts(out, "    default:\n        motl_trap_internal();\n    }\n    motl_test_pass();\n}\n");
}
