/* The checker: SPEC.md sections 5 to 13, in the order of section 11.
 *
 * Within one statement every error is noted (checking carries on with
 * T_ANY where a type is unknown) and the one at the smallest position is
 * reported, ties broken by PRIORITY (section 11.1, step 7.2). */
#include "builtins.h"

#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

char *path_name(const Expr *e);

/* ---- state --------------------------------------------------------------- */

typedef struct {
    char *name;
    Pos pos;
} Decl;

typedef struct {
    Item *caller;
    Item *callee;
    Pos pos;
} Call;

static Program *P;
static Module *M;       /* the module being checked */
static Item *FN;        /* the function or test being checked */
static Diag err;
static bool has_err;
static Vec decls;       /* every declaration in FN (Decl *) */
static Vec locals;      /* declared so far (Local *) */
static Vec scope;       /* visible now */
static int loop_depth;
static const char *declaring;
static Vec calls;       /* calls between user functions, in check order */

static const char *const PRIORITY[] = {
    "unreachable_code", "break_outside", "unknown_name", "unknown_module", "not_public", "unknown_field",
    "unknown_variant", "reserved_name", "unknown_word", "shadowing", "unknown_type", "bad_array_size", "slice_position",
    "handle_in_value", "wrong_arity", "wrong_label", "not_callable", "not_indexable", "mode_mismatch", "not_a_place",
    "not_assignable", "exclusive_access", "handle_copy", "unhandled_error", "bad_else", "void_value",
    "unused_result", "no_type_context", "array_length", "missing_field", "duplicate_field", "field_order",
    "bad_conversion", "literal_range", "type_mismatch",
};

static int priority(const char *code) {
    int n = (int)(sizeof PRIORITY / sizeof PRIORITY[0]);
    for (int k = 0; k < n; k++) {
        if (strcmp(PRIORITY[k], code) == 0) return k;
    }
    return n;
}

static void note_diag(Diag d) {
    if (has_err) {
        if (pos_before(err.pos, d.pos)) return;
        if (pos_same(err.pos, d.pos) && priority(err.code) <= priority(d.code)) return;
    }
    err = d;
    has_err = true;
}

static void note(const char *code, Pos pos, const char *key, ...) {
    va_list ap;
    va_start(ap, key);
    Diag d = diag_va(code, pos, key, ap);
    va_end(ap);
    note_diag(d);
}

static void flush(void) {
    if (has_err) report(err);
}

static char *num(long long n) { return strf("%lld", n); }
static char *line_of(Pos p) { return line_ref(p, p); }

/* ${fn}: the function's name, or the words "this test". */
static const char *fn_name(void) { return FN->kind == IT_TEST ? BARE "this test" : FN->name; }

static const char *show(const Type *t) { return show_type(t, M); }
static const char *bare(const Type *t) { return type_text(t, M); }

/* `a`, `b` and `c` */
static char *and_list(char **names, int n) {
    Buf b = {0};
    for (int k = 0; k < n; k++) {
        if (k) buf_puts(&b, k == n - 1 ? " and " : ", ");
        buf_printf(&b, "`%s`", names[k]);
    }
    return buf_str(&b);
}

static char *field_list(Item *s) {
    char **names = xalloc(sizeof(char *) * (size_t)(s->nfields + 1));
    for (int k = 0; k < s->nfields; k++) names[k] = s->fields[k].name;
    return and_list(names, s->nfields);
}

/* ---- names --------------------------------------------------------------- */

static bool is_future_word(const char *name) {
    static const char *const words[] = {"loop", "do", "until", "repeat", "foreach", "switch",
                                        "case", "select", "elif", "elsif", "elseif"};
    for (size_t k = 0; k < sizeof words / sizeof words[0]; k++) {
        if (strcmp(words[k], name) == 0) return true;
    }
    return false;
}

static bool is_type_word(const char *name) {
    static const char *const words[] = {"i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64",
                                        "bool", "str", "file", "listener", "connection", "io_error", "file_error",
                                        "net_error", "format_error"};
    for (size_t k = 0; k < sizeof words / sizeof words[0]; k++) {
        if (strcmp(words[k], name) == 0) return true;
    }
    return false;
}

/* unknown_word for a declaration (section 7.5). */
static void check_words(const char *name, Pos pos) {
    const char *key, *lexicon;
    char *word = first_non_word(name, &key, &lexicon);
    if (!word) return;
    if (lexicon) note("unknown_word", pos, key, "word", word, "lexicon", lexicon, NULL);
    else note("unknown_word", pos, key, "word", word, NULL);
}

/* reserved_name for a declaration; returns whether one was noted. */
static bool check_reserved(const char *name, Pos pos, const char *kind) {
    if (is_builtin_name(name)) {
        note("reserved_name", pos, "reserved_name.builtin", "name", name, "kind", kind, NULL);
        return true;
    }
    if (is_future_word(name)) {
        note("reserved_name", pos, "reserved_name.future", "name", name, "kind", kind, NULL);
        return true;
    }
    if (is_type_word(name)) {
        note("reserved_name", pos, "reserved_name.type", "name", name, "kind", kind, NULL);
        return true;
    }
    return false;
}

static const char *item_kind(const Item *it) {
    switch (it->kind) {
    case IT_FN: return "function";
    case IT_STRUCT: return "struct";
    case IT_ENUM: return "choice";
    case IT_CONST: return "constant";
    default: return "test";
    }
}

static Item *find_item(Module *m, const char *name) {
    for (int k = 0; k < m->nitems; k++) {
        Item *it = m->items[k];
        if (it->name && strcmp(it->name, name) == 0) return it;
    }
    return NULL;
}

static Use *find_use(Module *m, const char *name) {
    for (int k = 0; k < m->nuses; k++) {
        Use *u = m->uses[k];
        if (strcmp(u->parts[u->nparts - 1], name) == 0) return u;
    }
    return NULL;
}

static Local *find_visible(const char *name) {
    for (int k = scope.len - 1; k >= 0; k--) {
        Local *l = scope.items[k];
        if (strcmp(l->name, name) == 0) return l;
    }
    return NULL;
}

static Decl *find_decl(const char *name) {
    for (int k = 0; k < decls.len; k++) {
        Decl *d = decls.items[k];
        if (strcmp(d->name, name) == 0) return d;
    }
    return NULL;
}

static Local *find_local(const char *name) {
    for (int k = 0; k < locals.len; k++) {
        Local *l = locals.items[k];
        if (strcmp(l->name, name) == 0) return l;
    }
    return NULL;
}

static int levenshtein(const char *a, const char *b) {
    size_t n = strlen(a), m = strlen(b);
    int *row = xalloc(sizeof(int) * (m + 1));
    for (size_t j = 0; j <= m; j++) row[j] = (int)j;
    for (size_t i = 1; i <= n; i++) {
        int diag_prev = row[0];
        row[0] = (int)i;
        for (size_t j = 1; j <= m; j++) {
            int up = row[j];
            int best = diag_prev + (a[i - 1] != b[j - 1]);
            if (up + 1 < best) best = up + 1;
            if (row[j - 1] + 1 < best) best = row[j - 1] + 1;
            row[j] = best;
            diag_prev = up;
        }
    }
    return row[m];
}

static void consider(const char *name, const char *cand, const char **best, int *best_d) {
    int d = levenshtein(name, cand);
    if (d > 2) return;
    if (!*best || d < *best_d || (d == *best_d && strcmp(cand, *best) < 0)) {
        *best = cand;
        *best_d = d;
    }
}

static const struct {
    const char *from;
    const char *to;
} ALIASES[] = {
    {"println", "print"}, {"printf", "print"}, {"puts", "print"}, {"echo", "print"},
    {"write", "print"}, {"console_log", "print"},
    {"print_int", "print_i64"}, {"print_num", "print_i64"}, {"print_number", "print_i64"},
    {"print_integer", "print_i64"}, {"print_uint", "print_u64"}, {"print_unsigned", "print_u64"},
    {"len", "length"}, {"size", "length"}, {"count", "length"},
    {"assert", "expect"}, {"check", "expect"},
    {"assert_eq", "expect_equal"}, {"assert_equal", "expect_equal"}, {"check_eq", "expect_equal"},
    {"expect_eq", "expect_equal"},
    {"plus", "add"}, {"minus", "subtract"}, {"sub", "subtract"}, {"times", "multiply"}, {"mul", "multiply"},
    {"div", "divide_truncate"}, {"div_trunc", "divide_truncate"}, {"div_floor", "divide_floor"},
    {"rem", "remainder"}, {"mod", "modulo"},
    {"equals", "equal"}, {"eq", "equal"}, {"is_equal", "equal"}, {"ne", "not_equal"},
    {"lt", "less"}, {"less_than", "less"}, {"le", "less_or_equal"},
    {"gt", "greater"}, {"greater_than", "greater"}, {"ge", "greater_or_equal"},
    {"neg", "negate"}, {"shl", "shift_left"}, {"shr", "shift_right"}, {"fma", "fused_multiply_add"},
    {"swap_elems", "swap_elements"}, {"quit", "exit"},
};

static const char *suggest_call(const char *name) {
    for (size_t k = 0; k < sizeof ALIASES / sizeof ALIASES[0]; k++) {
        if (strcmp(ALIASES[k].from, name) == 0) return ALIASES[k].to;
    }
    const char *best = NULL;
    int best_d = 0;
    for (int k = 1; k < B_COUNT; k++) consider(name, BUILTINS[k].name, &best, &best_d);
    for (int k = 0; k < M->nitems; k++) {
        if (M->items[k]->kind == IT_FN) consider(name, M->items[k]->name, &best, &best_d);
    }
    return best;
}

static const char *suggest_value(const char *name) {
    const char *best = NULL;
    int best_d = 0;
    for (int k = 0; k < scope.len; k++) consider(name, ((Local *)scope.items[k])->name, &best, &best_d);
    return best;
}

/* unknown_name for a name that is not visible, used as a value or as an
 * assignment's target. */
static void unknown_variable(const char *name, Pos pos, bool assign) {
    const Builtin *b = find_builtin(name);
    Item *it = find_item(M, name);
    if (b || (it && it->kind == IT_FN)) {
        if (assign) note("not_assignable", pos, "not_assignable.function", "name", name, NULL);
        else note("unknown_name", pos, "unknown_name.function_as_value", "name", name, NULL);
        return;
    }
    if (declaring && strcmp(declaring, name) == 0) {
        note("unknown_name", pos, "unknown_name.own_declaration", "name", name, NULL);
        return;
    }
    Decl *d = find_decl(name);
    if (d && pos_before(pos, d->pos)) {
        note("unknown_name", pos, "unknown_name.before_declaration", "name", name, "line", line_of(d->pos), NULL);
        return;
    }
    if (d) {
        Local *l = find_local(name);
        if (l && l->ended) {
            note("unknown_name", pos, "unknown_name.out_of_scope", "name", name, "line", line_of(d->pos), NULL);
            return;
        }
    }
    const char *s = suggest_value(name);
    if (s) note("unknown_name", pos, "unknown_name.suggest", "name", name, "s", s, NULL);
    else if (assign) note("unknown_name", pos, "unknown_name.assign_target", "name", name, NULL);
    else note("unknown_name", pos, "unknown_name.value", "name", name, NULL);
}

/* An item of a used module, named at pos: unknown_name or not_public. */
static Item *module_item(Use *u, const char *name, Pos pos) {
    u->mentioned = true;
    Module *t = u->target;
    Item *it = t ? find_item(t, name) : NULL;
    if (!it) {
        const char *best = NULL;
        int best_d = 0;
        if (t) {
            for (int k = 0; k < t->nitems; k++) {
                if (t->items[k]->name && t->items[k]->pub) consider(name, t->items[k]->name, &best, &best_d);
            }
        }
        const char *mod = u->parts[u->nparts - 1];
        if (best) note("unknown_name", pos, "unknown_name.in_module_suggest", "module", mod, "name", name, "s", best, NULL);
        else note("unknown_name", pos, "unknown_name.in_module", "module", mod, "name", name, NULL);
        return NULL;
    }
    if (!it->pub) {
        note("not_public", pos, "not_public", "module", u->parts[u->nparts - 1], "name", name, NULL);
        return NULL;
    }
    return it;
}

/* ---- types --------------------------------------------------------------- */

typedef enum { TC_FIELD, TC_PARAM, TC_RESULT, TC_LET, TC_VAR, TC_CONST, TC_FAILS, TC_CONV } TypeCtx;

static Type *prim_by_name(const char *n) {
    static const struct {
        const char *name;
        Type *t;
    } prims[] = {
        {"i8", &T_I8}, {"i16", &T_I16}, {"i32", &T_I32}, {"i64", &T_I64}, {"u8", &T_U8}, {"u16", &T_U16},
        {"u32", &T_U32}, {"u64", &T_U64}, {"f32", &T_F32}, {"f64", &T_F64}, {"bool", &T_BOOL},
        {"file", &T_FILE}, {"listener", &T_LISTENER}, {"connection", &T_CONN},
    };
    for (size_t k = 0; k < sizeof prims / sizeof prims[0]; k++) {
        if (strcmp(prims[k].name, n) == 0) return prims[k].t;
    }
    Item *e = builtin_enum(n);
    return e ? mk_named(e) : NULL;
}

static void unknown_type(const char *name, Pos pos) {
    static const char *const foreign[] = {"int", "long", "short", "char", "byte", "float", "double", "string",
                                          "str", "usize", "isize", "size_t", "uint", "int64", "uint64",
                                          "boolean", NULL};
    static const char *const builtin_types[] = {"i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32",
                                                "f64", "bool", "file", "listener", "connection", "io_error",
                                                "file_error", "net_error", "format_error", NULL};
    const char *best = NULL;
    int best_d = 0;
    for (int k = 0; builtin_types[k]; k++) consider(name, builtin_types[k], &best, &best_d);
    for (int k = 0; k < M->nitems; k++) {
        Item *it = M->items[k];
        if (it->kind == IT_STRUCT || it->kind == IT_ENUM) consider(name, it->name, &best, &best_d);
    }
    for (int k = 0; foreign[k]; k++) {
        if (strcmp(foreign[k], name) == 0) {
            note("unknown_type", pos, "unknown_type.foreign", "name", name, NULL);
            return;
        }
    }
    if (best) {
        note("unknown_type", pos, "unknown_type.suggest", "name", name, "s", best, NULL);
        return;
    }
    note("unknown_type", pos, "unknown_type", "name", name, NULL);
}

/* Resolves a written type, noting its errors. `example` names the
 * declaration, for handle_in_value's help. */
static Type *resolve(TypeExpr *tx, TypeCtx ctx, int depth, const char *example) {
    switch (tx->kind) {
    case TX_SLICE: {
        Type *elem = resolve(tx->elem, ctx, depth + 1, example);
        if (ctx != TC_PARAM || depth > 0) {
            note("slice_position", tx->pos, "slice_position.type", NULL);
            return &T_ANY;
        }
        return elem->k == TK_ANY ? &T_ANY : mk_slice(elem);
    }
    case TX_ARRAY: {
        bool bad = tx->size == 0 || tx->size > 4294967295u;
        if (bad) note("bad_array_size", tx->size_pos, "bad_array_size", "text", tx->size_text, NULL);
        Type *elem = resolve(tx->elem, ctx, depth + 1, example);
        if (bad || elem->k == TK_ANY) return &T_ANY;
        return mk_array(elem, tx->size);
    }
    case TX_OPT: {
        Type *elem = resolve(tx->elem, ctx, depth + 1, example);
        if (elem->k == TK_ANY) return &T_ANY;
        if (elem->k == TK_OPT) {
            note("unknown_type", tx->elem->pos, "unknown_type.nested_optional", "type", show(elem), NULL);
            return &T_ANY;
        }
        return mk_opt(elem);
    }
    case TX_NAME: break;
    }
    Type *t = NULL;
    if (tx->name2) {
        Use *u = find_use(M, tx->name);
        if (!u) {
            unknown_type(tx->text, tx->name_pos);
            return &T_ANY;
        }
        Module *tm = u->target;
        u->mentioned = true;
        Item *it = tm ? find_item(tm, tx->name2) : NULL;
        if (!it || (it->kind != IT_STRUCT && it->kind != IT_ENUM)) {
            unknown_type(tx->text, tx->name_pos);
            return &T_ANY;
        }
        if (!it->pub) {
            note("not_public", tx->name2_pos, "not_public", "module", tx->name, "name", tx->name2, NULL);
            return &T_ANY;
        }
        t = mk_named(it);
    } else {
        t = prim_by_name(tx->name);
        if (!t) {
            Item *it = find_item(M, tx->name);
            if (it && (it->kind == IT_STRUCT || it->kind == IT_ENUM)) t = mk_named(it);
        }
        if (!t) {
            unknown_type(tx->name, tx->name_pos);
            return &T_ANY;
        }
    }
    if (is_handle(t) && (depth > 0 || ctx == TC_FIELD || ctx == TC_LET || ctx == TC_CONST)) {
        note("handle_in_value", tx->name_pos, "handle_in_value", "type", show(t), "type_bare", bare(t), "example",
             example ? example : "ff", NULL);
        return &T_ANY;
    }
    return t;
}

/* Silent resolution, for signatures needed before they are checked. */
static Type *resolve_quiet(TypeExpr *tx, TypeCtx ctx) {
    bool saved = has_err;
    Diag d = err;
    Type *t = resolve(tx, ctx, 0, NULL);
    has_err = saved;
    err = d;
    return t;
}

/* ---- literals ------------------------------------------------------------ */

static bool is_neg_literal(const Expr *e) {
    return e->kind == E_CALL && e->nsegs == 0 && strcmp(e->name, "negate") == 0 && e->nargs == 1 &&
           e->args[0].mode == MODE_LET && (e->args[0].expr->kind == E_INT || e->args[0].expr->kind == E_FLOAT);
}

static bool is_literal(const Expr *e) { return e->kind == E_INT || e->kind == E_FLOAT || is_neg_literal(e); }

static const Expr *lit_base(const Expr *e) { return is_neg_literal(e) ? e->args[0].expr : e; }

/* SPEC.md section 5.2: a literal, or an operation over one shared type whose
 * arguments are all such untyped expressions, is untyped. */
static bool is_untyped(const Expr *e) {
    if (is_literal(e)) return true;
    if (e->kind != E_CALL || e->nsegs != 0 || e->nargs == 0) return false;
    const Builtin *b = find_builtin(e->name);
    if (!b || b->bk != BK_SHARED || b->res != RES_SAME) return false;
    for (int k = 0; k < e->nargs; k++) {
        if (e->args[k].mode != MODE_LET || !is_untyped(e->args[k].expr)) return false;
    }
    return true;
}

/* The leftmost literal of an untyped expression: it gives the default type. */
static const Expr *untyped_base(const Expr *e) {
    while (!is_literal(e)) e = e->args[0].expr;
    return lit_base(e);
}

static char *lit_text(const Expr *e) {
    if (is_neg_literal(e)) return strf("negate(%s)", e->args[0].expr->text);
    return e->text;
}

static const char *range_text(const Type *t) {
    switch (t->k) {
    case TK_I8: return "-128 to 127";
    case TK_I16: return "-32768 to 32767";
    case TK_I32: return "-2147483648 to 2147483647";
    case TK_I64: return "-9223372036854775808 to 9223372036854775807";
    case TK_U8: return "0 to 255";
    case TK_U16: return "0 to 65535";
    case TK_U32: return "0 to 4294967295";
    case TK_U64: return "0 to 18446744073709551615";
    case TK_F32: return "finite values up to about 3.4e38";
    default: return "finite values up to about 1.8e308";
    }
}

bool int_fits(uint64_t mag, bool negative, const Type *t) {
    if (negative && mag == 0) return true;
    if (is_uint(t)) {
        if (negative) return false;
        int bits = int_bits(t);
        return bits == 64 || mag <= ((uint64_t)1 << bits) - 1;
    }
    int bits = int_bits(t);
    uint64_t max = ((uint64_t)1 << (bits - 1)) - 1;
    return negative ? mag <= max + 1 : mag <= max;
}

/* A literal meets its expected type (SPEC.md section 5.2). */
static Type *type_literal(Expr *e, Type *expected) {
    const Expr *base = lit_base(e);
    bool isint = base->kind == E_INT;
    e->is_lit = true;
    if (expected && expected->k == TK_ANY) return &T_ANY;
    Type *t = expected;
    if (isint) {
        if (expected && is_float(expected)) {
            note("type_mismatch", e->pos, "type_mismatch.int_for_float", "text", lit_text(e), "expected", show(expected),
                 NULL);
            return &T_ANY;
        }
        if (!expected) t = &T_I64;
        else if (!is_int(expected)) return &T_INTLIT;
        if (!int_fits(base->ival, is_neg_literal(e), t)) {
            note("literal_range", e->pos, "literal_range", "text", lit_text(e), "type", show(t), "range", range_text(t),
                 NULL);
            return t;
        }
        return t;
    }
    if (expected && is_int(expected)) {
        note("type_mismatch", e->pos, "type_mismatch.float_for_int", "text", lit_text(e), "expected", show(expected),
             "expected_bare", bare(expected), NULL);
        return &T_ANY;
    }
    if (!expected) t = &T_F64;
    else if (!is_float(expected)) return &T_FLOATLIT;
    bool inf = t->k == TK_F32 ? isinf(strtof(base->text, NULL)) : isinf(strtod(base->text, NULL));
    if (inf) note("literal_range", e->pos, "literal_range", "text", lit_text(e), "type", show(t), "range", range_text(t), NULL);
    return t;
}

/* ---- expressions --------------------------------------------------------- */

enum { F_NESTED = 1, F_FAIL_OK = 2, F_HANDLE_OK = 4, F_ARG = 8 /* a call's argument: may be a slice */ };

typedef enum {
    C_NONE, C_ARG, C_DECL, C_ASSIGN, C_COND, C_RETURN, C_DISCARD, C_FIELD, C_ELEM, C_INDEX, C_FAIL, C_ARM
} CtxKind;

typedef struct {
    CtxKind kind;
    const char *name;  /* C_ARG: callee; C_DECL, C_ASSIGN: the variable */
    int index;         /* C_ARG */
    const char *sig;   /* C_ARG */
    const char *kw;    /* C_COND */
    const char *expected; /* C_ARG: shown expected type, if not the type itself */
} Ctx;

static Type *chk(Expr *e, Type *expected, int flags);

static bool compatible(const Type *actual, const Type *want) {
    if (actual->k == TK_ANY || want->k == TK_ANY) return true;
    return widens(actual, want);
}

/* A value of type `actual` where `want` is needed. */
static void mismatch(Expr *e, Type *actual, Type *want, const Ctx *ctx) {
    const char *a = show(actual);
    const char *w = ctx->expected ? ctx->expected : show(want);
    if (actual->k == TK_STR) {
        if (ctx->kind == C_ARG)
            note("type_mismatch", e->pos, "type_mismatch.string_argument", "i", num(ctx->index), "name", ctx->name,
                 "expected", w, NULL);
        else
            note("type_mismatch", e->pos, "type_mismatch.string", NULL);
        return;
    }
    if (ctx->kind == C_ARM) {
        note("type_mismatch", e->pos, "type_mismatch.arm_value", "expected", w, "actual", a, NULL);
        return;
    }
    if (ctx->kind == C_INDEX) {
        note("type_mismatch", e->pos, "type_mismatch.index", "actual", a, NULL);
        return;
    }
    if (is_num(actual) && is_num(want)) {
        note("type_mismatch", e->pos, "type_mismatch.widening", "expected", w, "actual", a, "expected_bare", bare(want),
             NULL);
        return;
    }
    switch (ctx->kind) {
    case C_ARG:
        note("type_mismatch", e->pos, "type_mismatch.argument", "i", num(ctx->index), "name", ctx->name, "expected", w,
             "actual", a, "signature", ctx->sig, NULL);
        break;
    case C_DECL:
        note("type_mismatch", e->pos, "type_mismatch.declaration", "name", ctx->name, "type", w, "actual", a, NULL);
        break;
    case C_ASSIGN:
        note("type_mismatch", e->pos, "type_mismatch.assignment", "name", ctx->name, "type", w, "actual", a, NULL);
        break;
    case C_RETURN:
        note("type_mismatch", e->pos, "type_mismatch.return_value", "fn", fn_name(), "type", w, "actual", a, NULL);
        break;
    case C_COND:
        note("type_mismatch", e->pos, "type_mismatch.condition", "kw", ctx->kw, "actual", a, NULL);
        break;
    case C_FAIL:
        note("type_mismatch", e->pos, "type_mismatch.fail_value", "fn", fn_name(), "type", w, "actual", a, "type_bare",
             bare(want), NULL);
        break;
    case C_ARM:
        note("type_mismatch", e->pos, "type_mismatch.arm_value", "expected", w, "actual", a, NULL);
        break;
    default:
        note("type_mismatch", e->pos, "type_mismatch.widening", "expected", w, "actual", a, "expected_bare", bare(want),
             NULL);
        break;
    }
}

static const char *callee_name(const Expr *e) { return path_name(e); }

/* Check e where a value is needed; `want` (or NULL) is its declared type. */
static Type *want(Expr *e, Type *w, const Ctx *ctx, int flags) {
    Type *t = chk(e, w, flags);
    if (t->k == TK_VOID) {
        note("void_value", e->pos, ctx->kind == C_DISCARD ? "void_value.discard" : "void_value", "name", callee_name(e),
             NULL);
        return &T_ANY;
    }
    if (t->k == TK_STR && (!w || w->k != TK_STR)) {
        mismatch(e, t, w ? w : &T_ANY, ctx);
        return &T_ANY;
    }
    if (w && !compatible(t, w)) {
        mismatch(e, t, w, ctx);
        return &T_ANY;
    }
    return t;
}

static Local *path_local(const Expr *e) {
    return e->kind == E_PATH && e->root == R_LOCAL ? e->local : NULL;
}

/* Resolve a path's root and its first `upto` segments. target: the path is
 * an assignment's target (the root is not read). */
static Type *walk_path(Expr *e, int upto, bool target) {
    e->seg_types = xalloc(sizeof(Type *) * (size_t)(e->nsegs + 1));
    Type *t = &T_ANY;
    int k = 0;
    Local *l = find_visible(e->name);
    Item *it;
    Use *u;
    if (l) {
        e->root = R_LOCAL;
        e->local = l;
        if (!target) l->read = true;
        t = l->type;
    } else if ((it = find_item(M, e->name)) && it->kind == IT_CONST) {
        e->root = R_CONST;
        e->item = it;
        it->used = true;
        t = it->cty ? it->cty : &T_ANY;
    } else if ((u = find_use(M, e->name))) {
        e->root = R_MODULE;
        u->mentioned = true;
        if (e->nsegs == 0 || e->segs[0].kind != SEG_FIELD) {
            unknown_variable(e->name, e->pos, target);
            return &T_ANY;
        }
        Item *mi = module_item(u, e->segs[0].name, e->segs[0].pos);
        k = 1;
        if (!mi) return &T_ANY;
        if (mi->kind == IT_CONST) {
            e->item = mi;
            mi->used = true;
            t = mi->cty ? mi->cty : &T_ANY;
        } else if (mi->kind == IT_ENUM) {
            if (e->nsegs < 2 || e->segs[1].kind != SEG_FIELD) {
                note("unknown_name", e->segs[0].pos, "unknown_name.value", "name", mi->name, NULL);
                return &T_ANY;
            }
            k = 2;
            e->item = mi;
            int v = -1;
            for (int j = 0; j < mi->nvariants; j++) {
                if (strcmp(mi->variants[j], e->segs[1].name) == 0) v = j;
            }
            if (v < 0) {
                note("unknown_variant", e->segs[1].pos, "unknown_variant", "enum", strf("%s.%s", e->name, mi->name),
                     "variant", e->segs[1].name, "variants", and_list(mi->variants, mi->nvariants), NULL);
                return &T_ANY;
            }
            e->variant = v;
            t = mk_named(mi);
        } else if (mi->kind == IT_FN) {
            note("unknown_name", e->segs[0].pos, "unknown_name.function_as_value", "name",
                 strf("%s.%s", e->name, mi->name), NULL);
            return &T_ANY;
        } else {
            note("unknown_name", e->segs[0].pos, "unknown_name.value", "name", strf("%s.%s", e->name, mi->name), NULL);
            return &T_ANY;
        }
    } else if (((it = find_item(M, e->name)) && it->kind == IT_ENUM) || (!it && builtin_enum(e->name))) {
        if (!it) it = builtin_enum(e->name);
        e->root = R_ENUM;
        e->item = it;
        if (e->nsegs == 0 || e->segs[0].kind != SEG_FIELD) {
            note("unknown_name", e->pos, "unknown_name.value", "name", e->name, NULL);
            return &T_ANY;
        }
        k = 1;
        int v = -1;
        for (int j = 0; j < it->nvariants; j++) {
            if (strcmp(it->variants[j], e->segs[0].name) == 0) v = j;
        }
        if (v < 0) {
            note("unknown_variant", e->segs[0].pos, "unknown_variant", "enum", e->name, "variant", e->segs[0].name,
                 "variants", and_list(it->variants, it->nvariants), NULL);
            return &T_ANY;
        }
        e->variant = v;
        t = mk_named(it);
    } else {
        unknown_variable(e->name, e->pos, target);
        return &T_ANY;
    }
    e->nprefix = k;
    for (; k < upto; k++) {
        Seg *s = &e->segs[k];
        if (s->kind == SEG_FIELD) {
            if (t->k == TK_ANY) {
                e->seg_types[k] = t;
                continue;
            }
            if (t->k != TK_STRUCT) {
                note("unknown_field", s->pos, "unknown_field.not_struct", "type", show(t), "field", s->name, NULL);
                t = &T_ANY;
            } else {
                Item *st = t->decl;
                int f = -1;
                for (int j = 0; j < st->nfields; j++) {
                    if (strcmp(st->fields[j].name, s->name) == 0) f = j;
                }
                if (f < 0) {
                    note("unknown_field", s->pos, "unknown_field", "struct", bare(t), "field", s->name, "fields",
                         field_list(st), NULL);
                    t = &T_ANY;
                } else {
                    t = st->fields[f].ty ? st->fields[f].ty : &T_ANY;
                }
            }
        } else {
            Ctx ictx = {C_INDEX, NULL, 0, NULL, NULL, NULL};
            want(s->index, &T_U64, &ictx, F_NESTED);
            if (s->kind == SEG_SLICE) {
                want(s->hi, &T_U64, &ictx, F_NESTED);
                note("slice_position", s->dotdot, "slice_position.value", NULL);
                t = &T_ANY;
            }
            if (t->k != TK_ANY && t->k != TK_ARRAY && t->k != TK_SLICE) {
                note("not_indexable", s->pos, "not_indexable", "actual", show(t), NULL);
                t = &T_ANY;
            } else if (t->k != TK_ANY) {
                t = t->elem;
            }
        }
        e->seg_types[k] = t;
    }
    return t;
}

/* The arguments' modes, for a built-in with no inout or sink parameter. */
static void plain_modes(Expr *e, const char *name) {
    for (int k = 0; k < e->nargs; k++) {
        Arg *a = &e->args[k];
        if (a->mode != MODE_LET)
            note("mode_mismatch", a->pos, "mode_mismatch.extra", "i", num(k + 1), "name", name, "mode",
                 a->mode == MODE_INOUT ? "inout" : "sink", NULL);
    }
}

/* SPEC.md section 6: the operations, which take no labels. */
static bool is_operation(const char *name) {
    static const char *const OPS[] = {
        "add", "subtract", "multiply", "divide", "divide_truncate", "divide_floor", "remainder", "modulo",
        "wrap_add", "wrap_subtract", "wrap_multiply", "negate", "bit_and", "bit_or", "bit_exclusive_or", "bit_not",
        "shift_left", "shift_right", "fused_multiply_add", "equal", "not_equal", "less", "less_or_equal", "greater",
        "greater_or_equal", "and", "or", "not",
    };
    for (size_t k = 0; k < sizeof OPS / sizeof OPS[0]; k++) {
        if (strcmp(OPS[k], name) == 0) return true;
    }
    return false;
}

/* An argument that is just a variable's name: that name (SPEC.md section 8.1). */
static const char *bare_name(const Expr *e) {
    return e->kind == E_PATH && e->nsegs == 0 ? e->name : NULL;
}

/* The count, then the labels (SPEC.md section 8.1). `labels` are the
 * parameters' names. */
static void wrong_arity(Expr *e, const char *name, int nparams, const char *sig, const char *const *labels) {
    if (e->nargs != nparams) {
        note("wrong_arity", e->pos, "wrong_arity", "name", name, "args_n", count_args(nparams), "args_m",
             count_args(e->nargs), "signature", sig, NULL);
        return;
    }
    bool operation = e->nsegs == 0 && is_operation(name);
    for (int k = 0; k < e->nargs; k++) {
        Arg *a = &e->args[k];
        if (operation) {
            if (a->label) {
                note("wrong_label", a->label_pos, "wrong_label.operation", "name", name, "signature", sig, NULL);
                return;
            }
        } else if (a->label) {
            if (strcmp(a->label, labels[k]) != 0) {
                note("wrong_label", a->label_pos, "wrong_label", "label", a->label, "expected", labels[k],
                     "signature", sig, NULL);
                return;
            }
        } else {
            const char *bare = bare_name(a->expr);
            if (!bare || strcmp(bare, labels[k]) != 0) {
                note("wrong_label", a->pos, "wrong_label.missing", "expected", labels[k], "signature", sig, NULL);
                return;
            }
        }
    }
}

/* An operation whose arguments share one type (SPEC.md sections 5.2, 6). */
static Type *chk_shared(Expr *e, const Builtin *b, Type *expected) {
    const char *name = b->name;
    plain_modes(e, name);
    wrong_arity(e, name, b->nparams, b->sig, b->pnames);
    int n = e->nargs < b->nparams ? e->nargs : b->nparams;
    for (int k = n; k < e->nargs; k++) chk(e->args[k].expr, NULL, F_NESTED);
    Type *op_expected = NULL;
    if (b->res == RES_SAME && expected && group_accepts(b->group, expected)) op_expected = expected;
    int first = -1;
    for (int k = 0; k < n; k++) {
        /* a string says nothing about the shared type (MESSAGES.md section 3) */
        if (!is_untyped(e->args[k].expr) && e->args[k].expr->kind != E_STR) {
            first = k;
            break;
        }
    }
    Type *T;
    bool rejected = false; /* an argument has a type the operation doesn't accept */
    Ctx actx = {C_ARG, name, 0, b->sig, NULL, NULL};
    if (first >= 0) {
        Expr *x = e->args[first].expr;
        actx.index = first + 1;
        actx.expected = group_name(b->group);
        /* an operation's argument always has a context, so none, fill and
         * array literals are a type_mismatch here (SPEC.md section 6) */
        bool needs_context = x->kind == E_NONE || x->kind == E_ARRAY ||
                             (x->kind == E_CALL && x->nsegs == 0 && strcmp(x->name, "fill") == 0);
        T = chk(x, op_expected ? op_expected : needs_context ? &T_I64 : NULL, F_NESTED | F_ARG);
        if (T->k == TK_VOID) {
            note("void_value", x->pos, "void_value", "name", callee_name(x), NULL);
            T = &T_ANY;
        } else if (T->k == TK_STR) {
            mismatch(x, T, &T_ANY, &actx);
            T = &T_ANY;
        } else if (T->k != TK_ANY && (b->id == B_EQ || b->id == B_NE) &&
                   (T->k == TK_ARRAY || T->k == TK_STRUCT || T->k == TK_OPT)) {
            note("type_mismatch", x->pos, "type_mismatch.not_comparable", "name", name, "actual", show(T), NULL);
            T = &T_ANY;
            rejected = true;
        } else if (T->k != TK_ANY && !group_accepts(b->group, T)) {
            note("type_mismatch", x->pos, "type_mismatch.argument", "i", num(first + 1), "name", name, "expected",
                 group_name(b->group), "actual", show(T), "signature", b->sig, NULL);
            T = &T_ANY;
            rejected = true;
        }
    } else {
        T = op_expected;
        if (!T && n > 0) {
            /* the first argument's default type; a string has none, so i64 */
            const Expr *a0 = e->args[0].expr;
            T = is_untyped(a0) && untyped_base(a0)->kind == E_FLOAT ? &T_F64 : &T_I64;
        }
        if (!T) T = &T_ANY;
        if (n > 0 && !group_accepts(b->group, T)) {
            Expr *x = e->args[0].expr;
            if (is_literal(x)) {
                type_literal(x, T);
                x->type = T;
            }
            note("type_mismatch", x->pos, "type_mismatch.argument", "i", "1", "name", name, "expected",
                 group_name(b->group), "actual", show(T), "signature", b->sig, NULL);
            T = &T_ANY;
            rejected = true;
        }
    }
    for (int k = 0; k < n; k++) {
        if (k == first) continue;
        Expr *x = e->args[k].expr;
        Type *t = chk(x, T, F_NESTED | F_ARG);
        if (t->k == TK_VOID) {
            note("void_value", x->pos, "void_value", "name", callee_name(x), NULL);
        } else if (t->k == TK_STR) {
            Ctx c2 = actx;
            c2.index = k + 1;
            c2.expected = k == 0 ? group_name(b->group) : show(T);
            mismatch(x, t, &T_ANY, &c2);
        } else if (t->k != TK_ANY && T->k != TK_ANY && !type_eq(t, T)) {
            note("type_mismatch", x->pos, "type_mismatch.operands", "i", num(k + 1), "name", name, "actual", show(t),
                 "expected", show(T), "expected_bare", bare(T), NULL);
        }
    }
    e->op_type = T;
    /* SPEC.md section 6: the call then has no type, so it causes no second error */
    if (rejected) return &T_ANY;
    if (b->res == RES_BOOL) return &T_BOOL;
    if (b->res == RES_VOID) return &T_VOID;
    return T;
}

static bool place_kind_ok(const Local *l) {
    return l->kind == L_VAR || (l->kind == L_PARAM && l->mode != MODE_LET);
}

/* An inout argument: a var or inout parameter, or a part of one. Returns
 * its type, or NULL after noting not_a_place. slice_ok: the parameter is a
 * slice, so place[lo..hi] is allowed. */
static Type *chk_place(Expr *x, bool slice_ok, Type **elem_out) {
    if (x->kind != E_PATH) {
        chk(x, NULL, F_NESTED);
        note("not_a_place", x->pos, "not_a_place.inout", NULL);
        return NULL;
    }
    bool slice = slice_ok && x->nsegs > 0 && x->segs[x->nsegs - 1].kind == SEG_SLICE;
    int upto = slice ? x->nsegs - 1 : x->nsegs;
    Type *t = walk_path(x, upto, false);
    if (x->root == R_NONE && t->k == TK_ANY) return &T_ANY;
    Local *l = path_local(x);
    if (!l || !place_kind_ok(l)) {
        note("not_a_place", x->pos, "not_a_place.inout", NULL);
        return NULL;
    }
    l->read = true;
    l->changed = true;
    if (slice) {
        Seg *s = &x->segs[x->nsegs - 1];
        Ctx ictx = {C_INDEX, NULL, 0, NULL, NULL, NULL};
        want(s->index, &T_U64, &ictx, F_NESTED);
        want(s->hi, &T_U64, &ictx, F_NESTED);
        x->seg_types[x->nsegs - 1] = t;
        if (t->k == TK_ANY) return &T_ANY;
        if (t->k != TK_ARRAY && t->k != TK_SLICE) {
            note("not_indexable", s->pos, "not_indexable", "actual", show(t), NULL);
            return &T_ANY;
        }
        *elem_out = t->elem;
        return mk_slice(t->elem);
    }
    return t;
}

/* A let-mode slice argument: place[lo..hi] or a slice parameter by name. */
static Type *chk_slice_arg(Expr *x) {
    if (x->kind == E_PATH && x->nsegs > 0 && x->segs[x->nsegs - 1].kind == SEG_SLICE) {
        Type *t = walk_path(x, x->nsegs - 1, false);
        Seg *s = &x->segs[x->nsegs - 1];
        Ctx ictx = {C_INDEX, NULL, 0, NULL, NULL, NULL};
        want(s->index, &T_U64, &ictx, F_NESTED);
        want(s->hi, &T_U64, &ictx, F_NESTED);
        x->seg_types[x->nsegs - 1] = t;
        x->type = t;
        if (t->k == TK_ANY) return &T_ANY;
        if (t->k != TK_ARRAY && t->k != TK_SLICE) {
            note("not_indexable", s->pos, "not_indexable", "actual", show(t), NULL);
            return &T_ANY;
        }
        x->type = mk_slice(t->elem);
        return x->type;
    }
    return NULL;
}

static void record_call(Item *callee, Pos pos) {
    Call *c = xalloc(sizeof *c);
    c->caller = FN;
    c->callee = callee;
    c->pos = pos;
    vec_push(&calls, c);
    callee->used = true;
}

/* One argument against a parameter of mode pm and type pt. */
static void chk_arg(Expr *call, int k, Mode pm, Type *pt, const char *name, const char *sig, const char *written) {
    Arg *a = &call->args[k];
    Expr *x = a->expr;
    static const char *const mode_names[] = {"let", "inout", "sink"};
    if (a->mode != pm) {
        if (a->mode == MODE_LET)
            note("mode_mismatch", a->pos, "mode_mismatch.missing", "i", num(k + 1), "name", name, "mode",
                 mode_names[pm], NULL);
        else if (pm == MODE_LET)
            note("mode_mismatch", a->pos, "mode_mismatch.extra", "i", num(k + 1), "name", name, "mode",
                 mode_names[a->mode], NULL);
        else
            note("mode_mismatch", a->pos, "mode_mismatch.wrong", "i", num(k + 1), "name", name, "mode",
                 mode_names[a->mode], "param_mode", mode_names[pm], NULL);
    }
    if (!pt) pt = &T_ANY;
    Ctx ctx = {C_ARG, name, k + 1, sig, NULL, pt->k == TK_ANY && written ? ticked(written) : NULL};
    if (a->mode == MODE_INOUT) {
        Type *elem = NULL;
        Type *t = chk_place(x, pt->k == TK_SLICE, &elem);
        x->type = t ? t : &T_ANY;
        if (t && !type_eq(t, pt) && t->k != TK_ANY && pt->k != TK_ANY) mismatch(x, t, pt, &ctx);
        return;
    }
    if (a->mode == MODE_SINK) {
        Local *l = NULL;
        if (x->kind == E_PATH && x->nsegs == 0) {
            l = find_visible(x->name);
            if (l) {
                x->root = R_LOCAL;
                x->local = l;
                x->seg_types = xalloc(sizeof(Type *));
                x->type = l->type;
                l->read = true;
            }
        }
        if (!l) {
            if (x->kind == E_PATH && x->nsegs == 0) unknown_variable(x->name, x->pos, false);
            else chk(x, NULL, F_NESTED | F_HANDLE_OK);
            if (!(x->kind == E_PATH && x->nsegs == 0 && !find_visible(x->name) && !find_decl(x->name)))
                note("not_a_place", x->pos, "not_a_place.sink", NULL);
            x->type = &T_ANY;
            return;
        }
        if (!is_handle(l->type) || (l->kind != L_VAR && !(l->kind == L_PARAM && l->mode == MODE_SINK))) {
            if (l->type->k != TK_ANY) note("not_a_place", x->pos, "not_a_place.sink", NULL);
            return;
        }
        l->changed = true;
        if (!type_eq(l->type, pt) && pt->k != TK_ANY) mismatch(x, l->type, pt, &ctx);
        return;
    }
    if (pt->k == TK_SLICE) {
        Type *t = chk_slice_arg(x);
        if (t) {
            if (t->k != TK_ANY && !type_eq(t, pt)) mismatch(x, t, pt, &ctx);
            return;
        }
    }
    want(x, pt, &ctx, F_NESTED | F_ARG);
}

/* ---- conversions (SPEC.md section 5.1) ----------------------------------- */

static void bad_conversion(Expr *e, Type *from, Type *to, const char *kw) {
    const char *help;
    bool fnum = is_num(from), tnum = is_num(to);
    bool fen = from->k == TK_ENUM, ten = to->k == TK_ENUM;
    if (type_eq(from, to)) help = fill("It is already ${to}. Remove the conversion.", "to", show(to), NULL);
    else if (e->conv == CONV_TRUNCATE && is_int(from) && is_int(to) && int_bits(to) >= int_bits(from))
        help = "Use `convert`, which converts any value that fits.";
    else if (e->conv == CONV_BITCAST && fnum && tnum && int_bits(from) != int_bits(to))
        help = "Bit casts keep the bits, so both types must have the same width.";
    else if ((e->conv != CONV_AS && (fen || ten)) || (e->conv == CONV_TRUNCATE && from->k == TK_F32 && to->k == TK_F64))
        help = "Use `convert`.";
    else if (!(fnum || fen) || !(tnum || ten))
        help = "Only numbers and choices convert.";
    else
        help = "See the conversion table: `convert` for exact, `truncate` for rounding or cutting.";
    Diag d = diag("bad_conversion", e->pos, "bad_conversion", "kw", kw, "from", show(from), "to", show(to),
                  "conversion_help", help, NULL);
    note_diag(d);
}

static bool conversion_ok(ConvKind c, Type *from, Type *to) {
    if (type_eq(from, to)) return false;
    bool fi = is_int(from), ti = is_int(to), ff = is_float(from), tf = is_float(to);
    switch (c) {
    case CONV_AS:
        if ((fi || ff) && (ti || tf)) return true;
        if (from->k == TK_ENUM && ti) return true;
        if (fi && to->k == TK_ENUM) return true;
        return false;
    case CONV_TRUNCATE:
        if (fi && ti) return int_bits(to) < int_bits(from);
        if (ff && ti) return true;
        if (fi && tf) return true;
        return from->k == TK_F64 && to->k == TK_F32;
    case CONV_BITCAST:
        if ((fi || ff) && (ti || tf)) return int_bits(from) == int_bits(to) && !(ff && tf);
        return false;
    }
    return false;
}

/* ---- calls --------------------------------------------------------------- */

static char *modules_list(void) {
    char **names = xalloc(sizeof(char *) * (size_t)(P->nmods + 1));
    for (int j = 0; j < P->nmods; j++) names[j] = P->mods[j]->path;
    return strf("The modules are %s.", and_list(names, P->nmods));
}

static void note_unknown_module(const char *name, Pos pos) {
    if (P->single) note("unknown_module", pos, "unknown_module.single_file", NULL);
    else note("unknown_module", pos, "unknown_module", "module", name, "modules", modules_list(), NULL);
}

static Type *chk_call(Expr *e, Type *expected, int flags) {
    /* the callee must be a name or module.name */
    bool named = e->nsegs == 0 || (e->nsegs == 1 && e->segs[0].kind == SEG_FIELD && find_use(M, e->name) &&
                                   !find_visible(e->name));
    if (!named && e->nsegs == 1 && e->segs[0].kind == SEG_FIELD && !find_visible(e->name) && !find_item(M, e->name) &&
        !builtin_enum(e->name) && !find_builtin(e->name) && !find_decl(e->name)) {
        /* module.name(...) with no such module */
        for (int k = 0; k < e->nargs; k++) chk(e->args[k].expr, NULL, F_NESTED);
        note_unknown_module(e->name, e->pos);
        return &T_ANY;
    }
    if (!named) {
        Type *t = walk_path(e, e->nsegs, false);
        for (int k = 0; k < e->nargs; k++) chk(e->args[k].expr, NULL, F_NESTED);
        note("not_callable", e->paren, "not_callable", "actual", show(t), NULL);
        return &T_ANY;
    }
    const char *name = path_name(e);
    Item *f = NULL;
    const Builtin *b = NULL;
    if (e->nsegs == 1) {
        Use *u = find_use(M, e->name);
        f = module_item(u, e->segs[0].name, e->segs[0].pos);
        if (f && f->kind != IT_FN) {
            note("unknown_name", e->segs[0].pos, "unknown_name.call", "name", name, NULL);
            f = NULL;
        }
        if (!f) {
            for (int k = 0; k < e->nargs; k++) chk(e->args[k].expr, NULL, F_NESTED);
            return &T_ANY;
        }
    } else {
        b = find_builtin(e->name);
        if (!b) {
            f = find_item(M, e->name);
            if (f && f->kind != IT_FN) f = NULL;
        }
        if (!b && !f) {
            const char *s;
            if (find_decl(e->name))
                note("unknown_name", e->pos, "unknown_name.call_variable", "name", e->name, NULL);
            else if ((s = suggest_call(e->name)))
                note("unknown_name", e->pos, "unknown_name.call_suggest", "name", e->name, "s", s, NULL);
            else
                note("unknown_name", e->pos, "unknown_name.call", "name", e->name, NULL);
            for (int k = 0; k < e->nargs; k++) chk(e->args[k].expr, NULL, F_NESTED);
            return &T_ANY;
        }
    }
    Item *fails = NULL;
    Type *result;
    if (f) {
        e->item = f;
        record_call(f, e->pos);
        Buf sig = {0};
        buf_printf(&sig, "`%s", f->name);
        for (int k = 0; k < f->nparams; k++) {
            Param *p = &f->params[k];
            buf_printf(&sig, "%s%s%s: %s", k ? ", " : " takes ",
                       p->mode == MODE_INOUT ? "inout " : p->mode == MODE_SINK ? "sink " : "", p->name,
                       p->ty && p->ty->k != TK_ANY ? bare(p->ty) : p->type->text);
        }
        if (f->ret) buf_printf(&sig, " returns %s", f->rtype && f->rtype->k != TK_ANY ? bare(f->rtype) : f->ret->text);
        if (f->fails) buf_printf(&sig, " fails %s", f->etype ? bare(f->etype) : f->fails->text);
        buf_putc(&sig, '`');
        const char *s = buf_str(&sig);
        const char **labels = xalloc(sizeof(char *) * (size_t)(f->nparams + 1));
        for (int k = 0; k < f->nparams; k++) labels[k] = f->params[k].name;
        wrong_arity(e, name, f->nparams, s, labels);
        for (int k = 0; k < e->nargs; k++) {
            if (k < f->nparams) chk_arg(e, k, f->params[k].mode, f->params[k].ty, name, s, f->params[k].type->text);
            else chk(e->args[k].expr, NULL, F_NESTED);
        }
        result = f->rtype ? f->rtype : &T_VOID;
        if (f->etype && f->etype->k == TK_ENUM) fails = f->etype->decl;
    } else {
        e->builtin = b->id;
        if (b->bk == BK_SHARED) return chk_shared(e, b, expected);
        result = b->result;
        fails = b->fails;
        switch (b->id) {
        case B_PRINT: {
            plain_modes(e, name);
            wrong_arity(e, name, 1, b->sig, b->pnames);
            for (int k = 0; k < e->nargs; k++) {
                Expr *x = e->args[k].expr;
                if (k > 0) {
                    chk(x, NULL, F_NESTED);
                    continue;
                }
                if (x->kind == E_STR) {
                    x->type = &T_STR;
                    continue;
                }
                Type *t = chk(x, &T_STR, F_NESTED | F_ARG);
                if (t->k == TK_VOID) note("void_value", x->pos, "void_value", "name", callee_name(x), NULL);
                else if (t->k != TK_ANY) note("type_mismatch", x->pos, "type_mismatch.print_argument", "actual", show(t), NULL);
            }
            return &T_VOID;
        }
        case B_BYTES_OF: {
            plain_modes(e, name);
            wrong_arity(e, name, 1, b->sig, b->pnames);
            Type *r = &T_ANY;
            for (int k = 0; k < e->nargs; k++) {
                Expr *x = e->args[k].expr;
                if (k == 0 && x->kind == E_STR) {
                    x->type = &T_STR;
                    if (x->nbytes == 0) note("bad_array_size", x->pos, "bad_array_size", "text", "0", NULL);
                    else r = mk_array(&T_U8, x->nbytes);
                    continue;
                }
                Type *t = chk(x, k == 0 ? &T_STR : NULL, F_NESTED | F_ARG);
                if (k == 0 && t->k == TK_VOID) note("void_value", x->pos, "void_value", "name", callee_name(x), NULL);
                else if (k == 0 && t->k != TK_ANY)
                    note("type_mismatch", x->pos, "type_mismatch.argument", "i", "1", "name", name, "expected",
                         "a string", "actual", show(t), "signature", b->sig, NULL);
            }
            return r;
        }
        case B_FILL: {
            plain_modes(e, name);
            wrong_arity(e, name, 1, b->sig, b->pnames);
            Type *elem = expected && expected->k == TK_ARRAY ? expected->elem : NULL;
            if (expected && expected->k == TK_ANY) elem = &T_ANY;
            if (!expected) note("no_type_context", e->pos, "no_type_context", "what", "`fill`", NULL);
            for (int k = 0; k < e->nargs; k++) {
                Ctx c = {C_ELEM, NULL, 0, NULL, NULL, NULL};
                if (k == 0 && elem) want(e->args[k].expr, elem, &c, F_NESTED | F_ARG);
                else chk(e->args[k].expr, NULL, F_NESTED);
            }
            if (!expected) return &T_ANY;
            if (!elem) return &T_FILLVAL; /* no array expected: the context reports it */
            return expected->k == TK_ANY ? &T_ANY : expected;
        }
        case B_LEN:
        case B_IS_SOME: {
            plain_modes(e, name);
            wrong_arity(e, name, 1, b->sig, b->pnames);
            for (int k = 0; k < e->nargs; k++) {
                Expr *x = e->args[k].expr;
                Type *t = chk_slice_arg(x);
                if (!t) t = chk(x, NULL, F_NESTED);
                if (k > 0) continue;
                bool ok = b->id == B_LEN ? (t->k == TK_ARRAY || t->k == TK_SLICE) : t->k == TK_OPT;
                if (t->k == TK_VOID) note("void_value", x->pos, "void_value", "name", callee_name(x), NULL);
                else if (t->k == TK_STR) {
                    Ctx c = {C_ARG, name, 1, b->sig, NULL, b->id == B_LEN ? "an array or slice" : "an optional"};
                    mismatch(x, t, &T_ANY, &c);
                } else if (!ok && t->k != TK_ANY)
                    note("type_mismatch", x->pos, "type_mismatch.argument", "i", "1", "name", name, "expected",
                         b->id == B_LEN ? "an array or slice" : "an optional", "actual", show(t), "signature", b->sig,
                         NULL);
                if (t->k == TK_ARRAY || t->k == TK_SLICE || t->k == TK_OPT) e->op_type = t;
            }
            return result;
        }
        case B_SWAP_ELEMS: {
            wrong_arity(e, name, 3, b->sig, b->pnames);
            for (int k = 0; k < e->nargs; k++) {
                if (k == 0) {
                    Arg *a = &e->args[0];
                    if (a->mode != MODE_INOUT) {
                        note("mode_mismatch", a->pos,
                             a->mode == MODE_LET ? "mode_mismatch.missing" : "mode_mismatch.wrong", "i", "1", "name",
                             name, "mode", a->mode == MODE_LET ? "inout" : "sink", "param_mode", "inout", NULL);
                    }
                    Type *elem = NULL;
                    Type *t = a->mode == MODE_INOUT ? chk_place(a->expr, false, &elem) : chk(a->expr, NULL, F_NESTED);
                    if (t && t->k != TK_ANY && t->k != TK_ARRAY && t->k != TK_SLICE)
                        note("type_mismatch", a->expr->pos, "type_mismatch.argument", "i", "1", "name", name,
                             "expected", "an array or slice", "actual", show(t), "signature", b->sig, NULL);
                    a->expr->type = t ? t : &T_ANY;
                    if (t) e->op_type = t;
                } else if (k < 3) {
                    chk_arg(e, k, MODE_LET, &T_U64, name, b->sig, NULL);
                } else {
                    chk(e->args[k].expr, NULL, F_NESTED);
                }
            }
            break;
        }
        default:
            wrong_arity(e, name, b->nparams, b->sig, b->pnames);
            for (int k = 0; k < e->nargs; k++) {
                if (k < b->nparams) chk_arg(e, k, b->modes[k], b->params[k], name, b->sig, NULL);
                else chk(e->args[k].expr, NULL, F_NESTED);
            }
            break;
        }
    }
    /* exclusive access (SPEC.md section 7.2) */
    for (int k = 1; k < e->nargs; k++) {
        Local *lk = e->args[k].expr->kind == E_PATH ? e->args[k].expr->local : NULL;
        if (!lk || e->args[k].expr->root != R_LOCAL) continue;
        for (int j = 0; j < k; j++) {
            Local *lj = e->args[j].expr->kind == E_PATH && e->args[j].expr->root == R_LOCAL ? e->args[j].expr->local : NULL;
            if (lj == lk && (e->args[k].mode != MODE_LET || e->args[j].mode != MODE_LET)) {
                note("exclusive_access", e->args[k].pos, "exclusive_access", "root", lk->name, NULL);
                break;
            }
        }
    }
    if (fails && !(flags & F_FAIL_OK)) {
        if (flags & F_NESTED && result->k == TK_VOID)
            note("unhandled_error", e->pos, "unhandled_error.nested_void", "name", name, NULL);
        else if (flags & F_NESTED)
            note("unhandled_error", e->pos, "unhandled_error.nested", "name", name, "t", bare(result), NULL);
        else
            note("unhandled_error", e->pos, "unhandled_error", "name", name, "type", show(mk_named(fails)), NULL);
    }
    return result;
}

/* SPEC.md section 8.2: a call whose name names a struct is a struct literal,
 * and so, for its not_struct error, is one whose name is a built-in type or a
 * choice. Turn such a call into an E_STRUCT, its labels into field names. */
static void struct_literal(Expr *e) {
    if (e->kind != E_CALL) return;
    bool is_struct = false;
    if (e->nsegs == 0 && !find_visible(e->name)) {
        Item *it = find_item(M, e->name);
        if (it) is_struct = it->kind == IT_STRUCT || it->kind == IT_ENUM;
        else is_struct = is_type_word(e->name) && strcmp(e->name, "str") != 0 && !find_builtin(e->name);
    } else if (e->nsegs == 1 && e->segs[0].kind == SEG_FIELD && !find_visible(e->name)) {
        Use *u = find_use(M, e->name);
        Item *it = u && u->target ? find_item(u->target, e->segs[0].name) : NULL;
        is_struct = it && (it->kind == IT_STRUCT || it->kind == IT_ENUM);
    }
    if (!is_struct) return;
    e->kind = E_STRUCT;
    e->nfields = e->nargs;
    e->fields = xalloc(sizeof(FieldInit) * (size_t)(e->nargs + 1));
    for (int k = 0; k < e->nargs; k++) {
        FieldInit *f = &e->fields[k];
        /* a value that is just a variable named like its field needs no label */
        f->name = e->args[k].label ? e->args[k].label : (char *)bare_name(e->args[k].expr);
        f->pos = e->args[k].label ? e->args[k].label_pos : e->args[k].pos;
        if (!f->name) note("wrong_label", e->args[k].pos, "wrong_label.field", "struct",
                           e->nsegs ? strf("%s.%s", e->name, e->segs[0].name) : e->name, NULL);
        f->value = e->args[k].expr;
        f->mode = e->args[k].mode;
        f->mode_pos = e->args[k].pos;
    }
}

static Item *find_struct_for_literal(Expr *e) {
    /* SPEC.md section 8.2: the name names a struct; a built-in type or a
     * choice is not_struct, and any other name an unknown type */
    if (e->nsegs == 0) {
        Item *it = find_visible(e->name) ? NULL : find_item(M, e->name);
        if (it && it->kind == IT_STRUCT) return it;
        if ((it && it->kind == IT_ENUM) || (!find_visible(e->name) && is_type_word(e->name) && strcmp(e->name, "str") != 0))
            note("unknown_type", e->pos, "unknown_type.not_struct", "name", e->name, NULL);
        else
            unknown_type(e->name, e->pos);
        return NULL;
    }
    Use *u = find_use(M, e->name);
    if (e->nsegs == 1 && e->segs[0].kind == SEG_FIELD && u && !find_visible(e->name)) {
        Item *it = module_item(u, e->segs[0].name, e->segs[0].pos);
        if (!it) return NULL;
        if (it->kind == IT_STRUCT) return it;
        if (it->kind == IT_ENUM) note("unknown_type", e->pos, "unknown_type.not_struct", "name", path_name(e), NULL);
        else unknown_type(path_name(e), e->pos);
        return NULL;
    }
    Type *t = walk_path(e, e->nsegs, false);
    note("not_callable", e->paren, "not_callable", "actual", show(t), NULL);
    return NULL;
}

static Type *chk_struct(Expr *e) {
    Item *st = find_struct_for_literal(e);
    if (!st) {
        for (int k = 0; k < e->nfields; k++) chk(e->fields[k].value, NULL, F_NESTED);
        return &T_ANY;
    }
    e->item = st;
    bool *given = xalloc(sizeof(bool) * (size_t)(st->nfields + 1));
    /* the declared index of each field given, in source order (unknown and
     * repeated fields left out), for field_order */
    int *order = xalloc(sizeof(int) * (size_t)(e->nfields + 1));
    FieldInit **order_fi = xalloc(sizeof(FieldInit *) * (size_t)(e->nfields + 1));
    int norder = 0;
    for (int k = 0; k < e->nfields; k++) {
        FieldInit *fi = &e->fields[k];
        if (!fi->name) { /* wrong_label.field */
            chk(fi->value, NULL, F_NESTED);
            continue;
        }
        int j = -1;
        for (int q = 0; q < st->nfields; q++) {
            if (strcmp(st->fields[q].name, fi->name) == 0) j = q;
        }
        Type *ft = j >= 0 && st->fields[j].ty ? st->fields[j].ty : &T_ANY;
        if (j < 0) {
            note("unknown_field", fi->pos, "unknown_field", "struct", bare(mk_named(st)), "field", fi->name, "fields",
                 field_list(st), NULL);
        } else if (given[j]) {
            note("duplicate_field", fi->pos, "duplicate_field", "field", fi->name, NULL);
        } else {
            given[j] = true;
            order[norder] = j;
            order_fi[norder++] = fi;
        }
        if (fi->mode != MODE_LET)
            note("mode_mismatch", fi->mode_pos, "mode_mismatch.field", "struct", bare(mk_named(st)), "mode",
                 fi->mode == MODE_INOUT ? "inout" : "sink", NULL);
        Ctx c = {C_FIELD, fi->name, 0, NULL, NULL, NULL};
        want(fi->value, ft, &c, F_NESTED);
    }
    /* SPEC.md section 8.2: the first field that a later field is declared before */
    for (int k = 0; k < norder; k++) {
        bool out_of_place = false;
        for (int q = k + 1; q < norder; q++) {
            if (order[q] < order[k]) out_of_place = true;
        }
        if (out_of_place) {
            note("field_order", order_fi[k]->pos, "field_order", "field", order_fi[k]->name, "fields", field_list(st),
                 NULL);
            break;
        }
    }
    for (int q = 0; q < st->nfields; q++) {
        if (!given[q]) {
            note("missing_field", e->close, "missing_field", "struct", bare(mk_named(st)), "field", st->fields[q].name,
                 "fields", field_list(st), NULL);
            break;
        }
    }
    return mk_named(st);
}

static Type *chk_inner(Expr *e, Type *expected, int flags) {
    switch (e->kind) {
    case E_INT:
    case E_FLOAT:
        return type_literal(e, expected);
    case E_STR:
        return &T_STR;
    case E_BOOL:
        return &T_BOOL;
    case E_NONE:
        if (expected && (expected->k == TK_OPT || expected->k == TK_ANY)) return expected;
        if (expected) return &T_NONEVAL; /* the context reports type_mismatch */
        note("no_type_context", e->pos, "no_type_context", "what", "`none`", NULL);
        return &T_ANY;
    case E_SOME: {
        Ctx c = {C_ELEM, NULL, 0, NULL, NULL, NULL};
        if (expected && expected->k == TK_ANY) {
            chk(e->inner, NULL, F_NESTED);
            return &T_ANY;
        }
        if (expected && expected->k == TK_OPT) {
            want(e->inner, expected->elem, &c, F_NESTED);
            return expected;
        }
        Type *t = want(e->inner, NULL, &c, F_NESTED);
        return t->k == TK_ANY ? &T_ANY : mk_opt(t);
    }
    case E_CONV: {
        Type *to = resolve(e->conv_type, TC_CONV, 0, NULL);
        Ctx c = {C_NONE, NULL, 0, NULL, NULL, NULL};
        Type *from = want(e->inner, NULL, &c, F_NESTED);
        static const char *const kws[] = {"convert", "truncate", "bitcast"};
        if (from->k != TK_ANY && to->k != TK_ANY && !conversion_ok(e->conv, from, to))
            bad_conversion(e, from, to, kws[e->conv]);
        return to;
    }
    case E_ARRAY: {
        Ctx c = {C_ELEM, NULL, 0, NULL, NULL, NULL};
        if (expected && expected->k == TK_ANY) {
            for (int k = 0; k < e->nelems; k++) chk(e->elems[k], NULL, F_NESTED);
            return &T_ANY;
        }
        if (!expected || expected->k != TK_ARRAY) {
            if (!expected) note("no_type_context", e->pos, "no_type_context", "what", "an array", NULL);
            Type *first = &T_ANY;
            for (int k = 0; k < e->nelems; k++) {
                Type *t = want(e->elems[k], NULL, &c, F_NESTED);
                if (k == 0) first = t;
            }
            if (!expected || first->k == TK_ANY) return &T_ANY;
            return mk_array(first, (uint64_t)e->nelems);
        }
        if ((uint64_t)e->nelems != expected->n)
            note("array_length", e->pos, "array_length", "n", num(e->nelems), "type", show(expected), "m",
                 strf("%llu", (unsigned long long)expected->n), NULL);
        for (int k = 0; k < e->nelems; k++) want(e->elems[k], expected->elem, &c, F_NESTED);
        return expected;
    }
    case E_PATH: {
        if ((flags & F_ARG) && e->nsegs > 0 && e->segs[e->nsegs - 1].kind == SEG_SLICE) return chk_slice_arg(e);
        Type *t = walk_path(e, e->nsegs, false);
        Local *l = path_local(e);
        if (l && e->nsegs == 0 && is_handle(t) && !(flags & F_HANDLE_OK))
            note("handle_copy", e->pos, "handle_copy", "name", l->name, NULL);
        return t;
    }
    case E_CALL:
        struct_literal(e);
        if (e->kind == E_STRUCT) return chk_struct(e);
        if (is_neg_literal(e)) {
            e->builtin = B_NEG;
            e->lit_of = e->args[0].expr;
            Type *t = type_literal(e, expected);
            e->lit_of->type = t;
            return t;
        }
        return chk_call(e, expected, flags);
    case E_STRUCT:
        return chk_struct(e);
    }
    return &T_ANY;
}

static Type *chk(Expr *e, Type *expected, int flags) {
    e->type = chk_inner(e, expected, flags);
    return e->type;
}

/* ---- constants (SPEC.md section 8.5) ------------------------------------- */

/* The first part of a constant's value that isn't a literal, or NULL. */
static Expr *not_constant(Expr *e) {
    struct_literal(e);
    switch (e->kind) {
    case E_INT: case E_FLOAT: case E_BOOL: return NULL;
    case E_ARRAY:
        for (int k = 0; k < e->nelems; k++) {
            Expr *x = not_constant(e->elems[k]);
            if (x) return x;
        }
        return NULL;
    case E_STRUCT:
        for (int k = 0; k < e->nfields; k++) {
            Expr *x = not_constant(e->fields[k].value);
            if (x) return x;
        }
        return NULL;
    case E_CALL:
        if (is_neg_literal(e)) return NULL;
        if (e->nsegs == 0 && strcmp(e->name, "bytes_of") == 0 && e->nargs == 1 && e->args[0].expr->kind == E_STR)
            return NULL;
        return e;
    case E_PATH: {
        /* an enum variant: enum.variant or module.enum.variant */
        Item *it = find_item(M, e->name);
        if (e->nsegs == 1 && e->segs[0].kind == SEG_FIELD && ((it && it->kind == IT_ENUM) || (!it && builtin_enum(e->name))))
            return NULL;
        Use *u = find_use(M, e->name);
        if (u && e->nsegs == 2 && e->segs[0].kind == SEG_FIELD && e->segs[1].kind == SEG_FIELD) {
            Item *mi = u->target ? find_item(u->target, e->segs[0].name) : NULL;
            if (mi && mi->kind == IT_ENUM) return NULL;
        }
        return e;
    }
    default:
        return e;
    }
}

/* ---- statements ---------------------------------------------------------- */

static Local *declare(char *name, Pos pos, LocalKind kind, Type *type, char *type_text) {
    check_reserved(name, pos, kind == L_PARAM ? "parameter" : "variable");
    check_words(name, pos);
    Item *it = find_item(M, name);
    Use *u = find_use(M, name);
    Local *prev = find_local(name);
    if (it) note("shadowing", pos, "shadowing.function", "name", name, "kind", item_kind(it), "line", line_ref(it->pos, pos), NULL);
    else if (u) note("shadowing", pos, "shadowing.module", "name", name, NULL);
    else if (prev) note("shadowing", pos, "shadowing.local", "name", name, "line", line_of(prev->pos), NULL);
    Local *l = xalloc(sizeof *l);
    l->name = name;
    l->pos = pos;
    l->kind = kind;
    l->type = type;
    l->type_text = type_text;
    l->depth = loop_depth;
    vec_push(&locals, l);
    return l;
}

static void collect_decls(Block *b);

static void collect_stmt(Stmt *s) {
    if (s->kind == S_LET || s->kind == S_VAR || s->kind == S_FOR) {
        Decl *d = xalloc(sizeof *d);
        d->name = s->name;
        d->pos = s->name_pos;
        vec_push(&decls, d);
    }
    if (s->ec && s->ec->binding) {
        Decl *d = xalloc(sizeof *d);
        d->name = s->ec->binding;
        d->pos = s->ec->binding_pos;
        vec_push(&decls, d);
    }
    if (s->ec) collect_decls(s->ec->block);
    if (s->then) collect_decls(s->then);
    if (s->els) collect_decls(s->els);
    if (s->elif) collect_stmt(s->elif);
    for (int k = 0; k < s->narms; k++) collect_decls(s->arms[k].block);
    if (s->else_arm) collect_decls(s->else_arm);
}

static void collect_decls(Block *b) {
    for (int k = 0; k < b->n; k++) collect_stmt(b->stmts[k]);
}

static bool check_block(Block *b);
static bool check_stmt(Stmt *s);

/* Close a scope: the locals declared since mark are no longer visible. */
static void end_scope(int mark) {
    for (int k = mark; k < scope.len; k++) ((Local *)scope.items[k])->ended = true;
    scope.len = mark;
}

/* The else clause of a let, var or call: its binding was declared in the
 * statement; check the block, then else_not_ending. */
static void check_else_block(ElseClause *ec) {
    int mark = scope.len;
    if (ec->local) vec_push(&scope, ec->local);
    bool ends = check_block(ec->block);
    end_scope(mark);
    if (!ends) fail("else_not_ending", ec->block->close, "else_not_ending", NULL);
}

static bool is_failing_call(Expr *e) {
    if (e->kind != E_CALL || e->lit_of) return false;
    if (e->item) return e->item->etype && e->item->etype->k == TK_ENUM;
    return e->builtin && BUILTINS[e->builtin].fails;
}

static Item *call_fails(Expr *e) {
    if (e->item) return e->item->etype->decl;
    return BUILTINS[e->builtin].fails;
}

/* The header of an else clause: bad_else, and the binding. */
static void else_header(Stmt *s, Expr *value, bool optional) {
    ElseClause *ec = s->ec;
    if (value->type->k == TK_ANY) {
        if (ec->binding) ec->local = declare(ec->binding, ec->binding_pos, L_BINDING, &T_ANY, "?");
        return;
    }
    if (optional) {
        if (ec->has_binding) note("bad_else", ec->pos, "bad_else.binding_on_optional", NULL);
        else return;
    } else if (is_failing_call(value)) {
        Item *en = call_fails(value);
        if (ec->binding) ec->local = declare(ec->binding, ec->binding_pos, L_BINDING, mk_named(en), en->name);
        return;
    } else {
        note("bad_else", ec->pos, "bad_else.not_fallible", NULL);
    }
    if (ec->binding) ec->local = declare(ec->binding, ec->binding_pos, L_BINDING, &T_ANY, "?");
}

static void check_decl(Stmt *s) {
    bool is_var = s->kind == S_VAR;
    Local *l = declare(s->name, s->name_pos, is_var ? L_VAR : L_LET, &T_ANY, s->type->text);
    Type *t = resolve(s->type, is_var ? TC_VAR : TC_LET, 0, s->name);
    l->type = t;
    Ctx ctx = {C_DECL, s->name, 0, NULL, NULL, NULL};
    declaring = s->name;
    Expr *init = s->expr;
    if (is_handle(t)) {
        if (init->kind != E_CALL) {
            note("handle_copy", init->pos, "handle_copy.source", NULL);
            chk(init, NULL, F_HANDLE_OK | (s->ec ? F_FAIL_OK : 0));
        } else {
            Type *it = chk(init, t, s->ec ? F_FAIL_OK : 0);
            if (it->k != TK_ANY && !is_handle(it)) note("handle_copy", init->pos, "handle_copy.source", NULL);
            else if (it->k != TK_ANY && !type_eq(it, t)) mismatch(init, it, t, &ctx);
        }
        if (s->ec) else_header(s, init, false);
    } else if (s->ec) {
        Type *it;
        if (init->kind == E_CALL && !is_neg_literal(init)) it = chk(init, t, F_FAIL_OK);
        else it = chk(init, t->k == TK_ANY ? &T_ANY : mk_opt(t), 0);
        bool optional = it->k == TK_OPT;
        if (it->k == TK_VOID) {
            note("void_value", init->pos, "void_value", "name", callee_name(init), NULL);
        } else if (it->k == TK_STR) {
            note("type_mismatch", init->pos, "type_mismatch.string", NULL);
        } else if (optional && !is_failing_call(init)) {
            if (!compatible(it->elem, t)) mismatch(init, it->elem, t, &ctx);
        } else if (!compatible(it, t)) {
            if (is_failing_call(init) || it->k != TK_ANY) mismatch(init, it, t, &ctx);
        }
        else_header(s, init, optional && !is_failing_call(init));
    } else {
        want(init, t, &ctx, 0);
    }
    declaring = NULL;
    s->local = l;
}

static bool is_exit_call(Expr *e) { return e->kind == E_CALL && e->builtin == B_EXIT; }

static void check_assign(Stmt *s) {
    Expr *tg = s->target;
    Local *l = find_visible(tg->name);
    Type *t;
    Ctx ctx = {C_ASSIGN, tg->text, 0, NULL, NULL, NULL}; /* the target as written, like `values[0]` */
    if (!l) {
        Item *it = find_item(M, tg->name);
        if (it && it->kind == IT_CONST) {
            note("not_assignable", tg->pos, "not_assignable.constant", "name", tg->name, "t", it->ctype->text, NULL);
            t = walk_path(tg, tg->nsegs, true);
        } else if (find_builtin(tg->name) || (it && it->kind == IT_FN)) {
            note("not_assignable", tg->pos, "not_assignable.function", "name", tg->name, NULL);
            t = &T_ANY;
        } else if (!find_use(M, tg->name) && !(it && it->kind == IT_ENUM)) {
            unknown_variable(tg->name, tg->pos, true);
            t = &T_ANY;
        } else {
            t = walk_path(tg, tg->nsegs, true);
            note("not_assignable", tg->pos, "not_assignable.constant", "name", tg->name, "t", "?", NULL);
        }
        for (int k = 0; k < tg->nsegs; k++) {
            if (tg->segs[k].kind != SEG_FIELD && !tg->seg_types) {
                Ctx ictx = {C_INDEX, NULL, 0, NULL, NULL, NULL};
                want(tg->segs[k].index, &T_U64, &ictx, F_NESTED);
            }
        }
        want(s->expr, t, &ctx, 0);
        return;
    }
    t = walk_path(tg, tg->nsegs, true);
    switch (l->kind) {
    case L_LET:
        note("not_assignable", tg->pos, "not_assignable.let", "name", l->name, "line", line_of(l->pos), "t",
             l->type_text, NULL);
        break;
    case L_PARAM:
        if (l->mode != MODE_INOUT)
            note("not_assignable", tg->pos, "not_assignable.parameter", "name", l->name, "t", l->type_text, NULL);
        break;
    case L_FOR:
        note("not_assignable", tg->pos, "not_assignable.for_variable", "name", l->name, NULL);
        break;
    case L_BINDING:
        note("not_assignable", tg->pos, "not_assignable.binding", "name", l->name, NULL);
        break;
    case L_VAR:
        break;
    }
    if (is_handle(l->type) && tg->nsegs == 0) note("handle_copy", s->eq_pos, "handle_copy", "name", l->name, NULL);
    l->assigned = true;
    l->changed = true;
    want(s->expr, t, &ctx, 0);
}

static const char *arm_text(const Expr *e) {
    if (e->kind == E_PATH) return path_name(e);
    if (is_literal(e)) return lit_text(e);
    return "?";
}

static bool check_match(Stmt *s) {
    Ctx vctx = {C_NONE, NULL, 0, NULL, NULL, NULL};
    Type *t = want(s->expr, NULL, &vctx, 0);
    bool is_enum = t->k == TK_ENUM;
    if (t->k != TK_ANY && !is_enum && !is_int(t))
        note("type_mismatch", s->expr->pos, "type_mismatch.match_value", "actual", show(t), NULL);
    s->enum_match = is_enum;
    flush();
    bool all_end = true;
    Vec seen = {0}; /* Expr * of earlier values */
    for (int k = 0; k < s->narms; k++) {
        Arm *a = &s->arms[k];
        for (int j = 0; j < a->nvalues; j++) {
            Expr *v = a->values[j];
            Ctx c = {C_ARM, NULL, 0, NULL, NULL, NULL};
            /* a literal of the other kind stays untyped: arm_value, not float_for_int */
            Type *want_t = t->k == TK_ANY ? &T_ANY : t;
            if (is_int(t) && is_literal(v) && lit_base(v)->kind == E_FLOAT) want_t = &T_VOID;
            Type *vt = chk(v, want_t, 0);
            if (t->k == TK_ANY || vt->k == TK_ANY) continue;
            bool ok;
            if (is_enum) ok = v->kind == E_PATH && (v->root == R_ENUM || v->root == R_MODULE) && v->nprefix == v->nsegs &&
                              vt->k == TK_ENUM && type_eq(vt, t);
            else ok = v->is_lit && type_eq(vt, t);
            if (!ok) mismatch(v, vt, t, &c);
        }
        flush();
        for (int j = 0; j < a->nvalues; j++) {
            Expr *v = a->values[j];
            for (int q = 0; q < seen.len; q++) {
                Expr *w = seen.items[q];
                bool same = is_enum ? w->variant == v->variant
                                    : lit_base(w)->ival == lit_base(v)->ival &&
                                          (lit_base(w)->ival == 0 || is_neg_literal(w) == is_neg_literal(v));
                if (same) fail("duplicate_arm", v->pos, "duplicate_arm", "value", arm_text(v), "line", line_of(w->pos), NULL);
            }
            vec_push(&seen, v);
        }
        if (!check_block(a->block)) all_end = false;
    }
    if (s->else_arm) {
        if (is_enum) fail("match_else", s->else_pos, "match_else.enum", NULL);
        if (!check_block(s->else_arm)) all_end = false;
    }
    if (is_enum) {
        Item *en = t->decl;
        for (int v = 0; v < en->nvariants; v++) {
            bool found = false;
            for (int q = 0; q < seen.len; q++) {
                if (((Expr *)seen.items[q])->variant == v) found = true;
            }
            if (!found) {
                const char *ename = en->mod && en->mod != M ? strf("%s.%s", en->mod->last, en->name) : en->name;
                fail("missing_arm", s->close, "missing_arm", "enum", ename, "variant", en->variants[v], NULL);
            }
        }
    } else if (!s->else_arm && t->k != TK_ANY) {
        fail("match_else", s->close, "match_else.missing", NULL);
    }
    return all_end;
}

/* for name in lo..hi: the range is like an operation's arguments. */
static void check_for(Stmt *s) {
    Expr *lo = s->expr, *hi = s->hi;
    Type *T;
    Expr *later;
    if (!is_literal(lo)) {
        T = chk(lo, NULL, 0);
        later = hi;
    } else if (!is_literal(hi)) {
        T = chk(hi, NULL, 0);
        later = lo;
    } else {
        T = &T_I64;
        chk(lo, T, 0);
        later = hi;
    }
    Expr *first = later == hi ? lo : hi;
    bool bad = false;
    if (T->k == TK_VOID) {
        note("void_value", first->pos, "void_value", "name", callee_name(first), NULL);
        T = &T_ANY;
    } else if (T->k == TK_STR) {
        note("type_mismatch", first->pos, "type_mismatch.string", NULL);
        T = &T_ANY;
    } else if (T->k != TK_ANY && !is_int(T)) {
        note("type_mismatch", first->pos, "type_mismatch.for_range", "actual", show(T), NULL);
        T = &T_ANY;
        bad = true;
    }
    Type *t2 = chk(later, T, 0);
    if (t2->k == TK_VOID) note("void_value", later->pos, "void_value", "name", callee_name(later), NULL);
    else if (t2->k == TK_STR) note("type_mismatch", later->pos, "type_mismatch.string", NULL);
    else if (!bad && t2->k != TK_ANY && T->k != TK_ANY && !type_eq(t2, T))
        note("type_mismatch", later->pos, "type_mismatch.for_range", "actual", show(t2), NULL);
    s->local = declare(s->name, s->name_pos, L_FOR, T, (char *)bare(T));
}

/* Does the call give a value? Decided by the callee, so an argument's error
 * doesn't hide it. */
static bool has_result(const Expr *e, const Type *t) {
    if (e->kind != E_CALL) return t->k != TK_VOID && t->k != TK_ANY;
    if (e->item) return e->item->ret != NULL;
    if (e->builtin) {
        const Builtin *b = &BUILTINS[e->builtin];
        if (b->bk == BK_SHARED) return b->res != RES_VOID;
        if (b->id == B_FILL || b->id == B_BYTES_OF) return true;
        return b->result->k != TK_VOID;
    }
    return false;
}

/* Returns whether the statement ends (SPEC.md section 8.4). */
static bool check_stmt(Stmt *s) {
    switch (s->kind) {
    case S_LET:
    case S_VAR: {
        check_decl(s);
        flush();
        if (s->ec) check_else_block(s->ec);
        vec_push(&scope, s->local);
        return false;
    }
    case S_ASSIGN:
        check_assign(s);
        return false;
    case S_DISCARD: {
        Ctx ctx = {C_DISCARD, NULL, 0, NULL, NULL, NULL};
        want(s->expr, NULL, &ctx, 0);
        return false;
    }
    case S_IF: {
        Ctx ctx = {C_COND, NULL, 0, NULL, "if", NULL};
        want(s->expr, &T_BOOL, &ctx, 0);
        flush();
        bool a = check_block(s->then);
        bool b = false;
        if (s->els) b = check_block(s->els);
        else if (s->elif) {
            b = check_stmt(s->elif);
            s->elif->ends = b;
        }
        return a && b;
    }
    case S_WHILE: {
        Ctx ctx = {C_COND, NULL, 0, NULL, "while", NULL};
        want(s->expr, &T_BOOL, &ctx, 0);
        flush();
        loop_depth++;
        check_block(s->then);
        loop_depth--;
        return false;
    }
    case S_FOR: {
        check_for(s);
        flush();
        loop_depth++;
        int mark = scope.len;
        vec_push(&scope, s->local);
        check_block(s->then);
        end_scope(mark);
        loop_depth--;
        return false;
    }
    case S_MATCH:
        return check_match(s);
    case S_RETURN: {
        Type *rt = FN->kind == IT_FN ? FN->rtype : NULL;
        if (!rt) {
            if (s->expr) {
                note("type_mismatch", s->pos, "type_mismatch.return_extra", "fn", fn_name(), NULL);
                chk(s->expr, NULL, F_HANDLE_OK);
            }
        } else if (!s->expr) {
            note("type_mismatch", s->pos, "type_mismatch.return_missing", "fn", fn_name(), "type", show(rt), NULL);
        } else {
            Ctx ctx = {C_RETURN, NULL, 0, NULL, NULL, NULL};
            want(s->expr, rt, &ctx, is_handle(rt) ? F_HANDLE_OK : 0);
            /* Returning a handle counts as changing its var (section 7.1). */
            Local *l = path_local(s->expr);
            if (l && s->expr->nsegs == 0 && is_handle(l->type)) l->changed = true;
        }
        return true;
    }
    case S_FAIL: {
        Type *et = FN->kind == IT_FN ? FN->etype : NULL;
        if (!et || et->k != TK_ENUM) {
            if (!FN->fails) note("type_mismatch", s->pos, "type_mismatch.fail_outside", "fn", fn_name(), NULL);
            chk(s->expr, NULL, 0);
        } else {
            Ctx ctx = {C_FAIL, NULL, 0, NULL, NULL, NULL};
            Type *t = chk(s->expr, et, 0);
            if (t->k != TK_ANY && !type_eq(t, et)) mismatch(s->expr, t, et, &ctx);
        }
        return true;
    }
    case S_BREAK:
    case S_CONTINUE:
        if (loop_depth == 0)
            note("break_outside", s->pos, "break_outside", "kw", s->kind == S_BREAK ? "break" : "continue", NULL);
        return true;
    case S_CALL: {
        Expr *e = s->expr;
        Type *t = chk(e, NULL, s->ec ? F_FAIL_OK : 0);
        if (has_result(e, t)) {
            const Type *r = e->kind != E_CALL || e->lit_of ? NULL : e->item ? e->item->rtype
                          : e->builtin && BUILTINS[e->builtin].bk != BK_SHARED ? BUILTINS[e->builtin].result : NULL;
            if (r && is_handle(r)) {
                note("unused_result", e->pos, "unused_result.handle", "name", path_name(e), "t", bare(r), NULL);
            } else if (r && is_failing_call(e)) {
                /* `_ =` can't take a call that can fail, so the help shows the way that works */
                note("unused_result", e->pos, "unused_result.fallible", "name", path_name(e), "t", bare(r), NULL);
            } else {
                note("unused_result", e->pos, "unused_result", "name", path_name(e), NULL);
            }
        }
        if (s->ec) {
            if (t->k == TK_ANY && !is_failing_call(e)) {
                if (e->builtin || e->item) note("bad_else", s->ec->pos, "bad_else.not_fallible", NULL);
                if (s->ec->binding) s->ec->local = declare(s->ec->binding, s->ec->binding_pos, L_BINDING, &T_ANY, "?");
            } else {
                else_header(s, e, false);
            }
            flush();
            check_else_block(s->ec);
        }
        s->is_exit = is_exit_call(e);
        return s->is_exit;
    }
    }
    return false;
}

static bool check_block(Block *b) {
    int mark = scope.len;
    bool ends = false;
    for (int k = 0; k < b->n; k++) {
        Stmt *s = b->stmts[k];
        if (ends) note("unreachable_code", s->pos, "unreachable_code", NULL);
        ends = check_stmt(s);
        s->ends = ends;
        flush();
    }
    end_scope(mark);
    b->ends = ends;
    return ends;
}

/* ---- functions and tests ------------------------------------------------- */

static void check_signature(Item *f) {
    for (int k = 0; k < f->nparams; k++) {
        Param *p = &f->params[k];
        Local *l = declare(p->name, p->pos, L_PARAM, &T_ANY, p->type->text);
        l->mode = p->mode;
        Type *t = resolve(p->type, TC_PARAM, 0, p->name);
        if (p->mode == MODE_SINK && !is_handle(t) && t->k != TK_ANY)
            note("mode_mismatch", p->pos, "mode_mismatch.sink_param", "type", show(t), NULL);
        if (p->mode == MODE_LET && is_handle(t))
            note("mode_mismatch", p->pos, "mode_mismatch.handle_param", "name", p->name, "t", bare(t), NULL);
        flush();
        l->type = t;
        p->ty = t;
        p->local = l;
        vec_push(&scope, l);
    }
    if (f->ret) {
        f->rtype = resolve(f->ret, TC_RESULT, 0, NULL);
        flush();
    }
    if (f->fails) {
        Type *e = resolve(f->fails, TC_RESULT, 0, NULL);
        if (e->k != TK_ANY && e->k != TK_ENUM)
            note("type_mismatch", f->fails->pos, "type_mismatch.fails_type", "type", show(e), NULL);
        f->etype = e;
        flush();
    }
}

static void check_function(Item *f) {
    FN = f;
    M = f->mod;
    locals.len = scope.len = decls.len = 0;
    loop_depth = 0;
    for (int k = 0; k < f->nparams; k++) {
        Decl *d = xalloc(sizeof *d);
        d->name = f->params[k].name;
        d->pos = f->params[k].pos;
        vec_push(&decls, d);
    }
    collect_decls(f->body);
    check_signature(f);
    bool ends = check_block(f->body);
    handle_walk(f);
    for (int k = 0; k < locals.len; k++) {
        Local *l = locals.items[k];
        /* Assigning an inout parameter passes a result back: a use
         * (SPEC.md section 7.1). */
        bool output = l->kind == L_PARAM && l->mode == MODE_INOUT && l->assigned;
        if (!l->read && !output) {
            const char *key = l->kind == L_PARAM && is_handle(l->type) ? "unused_variable.handle_parameter"
                              : l->kind == L_PARAM ? "unused_variable.parameter"
                              : l->assigned      ? "unused_variable.write_only"
                                                 : "unused_variable.local";
            fail("unused_variable", l->pos, key, "name", l->name, NULL);
        }
        if (l->kind == L_VAR && !l->changed)
            fail("var_never_assigned", l->pos, "var_never_assigned", "name", l->name, "t", l->type_text, NULL);
    }
    if (f->kind == IT_FN && f->rtype && !ends)
        fail("missing_return", f->body->close, "missing_return", "fn", f->name, "type", show(f->rtype), NULL);
}

/* ---- declarations -------------------------------------------------------- */

static Module *find_module(const char *path) {
    for (int k = 0; k < P->nmods; k++) {
        if (strcmp(P->mods[k]->path, path) == 0) return P->mods[k];
    }
    return NULL;
}

static bool reaches(Module *from, Module *to, Vec *path, bool *seen) {
    int idx = -1;
    for (int k = 0; k < P->nmods; k++) {
        if (P->mods[k] == from) idx = k;
    }
    if (seen[idx]) return false;
    seen[idx] = true;
    vec_push(path, from);
    if (from == to) return true;
    for (int k = 0; k < from->nuses; k++) {
        Module *t = from->uses[k]->target;
        if (t && reaches(t, to, path, seen)) return true;
    }
    path->len--;
    return false;
}

static void check_uses(void) {
    for (int m = 0; m < P->nmods; m++) {
        M = P->mods[m];
        for (int k = 0; k < M->nuses; k++) {
            Use *u = M->uses[k];
            Pos first = u->part_pos[0];
            if (P->single) fail("unknown_module", first, "unknown_module.single_file", NULL);
            Module *t = find_module(u->path);
            if (!t) fail("unknown_module", first, "unknown_module", "module", u->path, "modules", modules_list(), NULL);
            if (t == M) fail("unknown_module", first, "unknown_module.self", NULL);
            u->target = t;
            const char *last = u->parts[u->nparts - 1];
            for (int j = 0; j < k; j++) {
                Use *o = M->uses[j];
                if (strcmp(o->parts[o->nparts - 1], last) == 0)
                    fail("duplicate_use", first, "duplicate_use", "module", last, "line", line_of(o->pos), NULL);
            }
            check_reserved(last, u->part_pos[u->nparts - 1], "module name");
            flush();
        }
    }
    for (int m = 0; m < P->nmods; m++) {
        Module *mod = P->mods[m];
        for (int k = 0; k < mod->nuses; k++) {
            Use *u = mod->uses[k];
            Vec path = {0};
            bool *seen = xalloc(sizeof(bool) * (size_t)P->nmods);
            if (!reaches(u->target, mod, &path, seen)) continue;
            Buf b = {0};
            buf_printf(&b, "`%s`", mod->path);
            for (int j = 0; j < path.len; j++) buf_printf(&b, " \342\206\222 `%s`", ((Module *)path.items[j])->path);
            fail("module_cycle", u->part_pos[0], "module_cycle", "path", buf_str(&b), NULL);
        }
    }
}

static void check_item_names(void) {
    for (int m = 0; m < P->nmods; m++) {
        M = P->mods[m];
        for (int k = 0; k < M->nitems; k++) {
            Item *it = M->items[k];
            if (!it->name) continue;
            check_reserved(it->name, it->pos, item_kind(it));
            check_words(it->name, it->pos);
            flush();
            for (int j = 0; j < M->nuses; j++) {
                Use *u = M->uses[j];
                if (strcmp(u->parts[u->nparts - 1], it->name) == 0)
                    fail("duplicate_name", it->pos, "duplicate_name", "name", it->name, "kind", "module name", "line",
                         line_of(u->pos), NULL);
            }
            for (int j = 0; j < k; j++) {
                Item *o = M->items[j];
                if (!o->name || strcmp(o->name, it->name) != 0) continue;
                if (o->kind == IT_FN && it->kind == IT_FN)
                    fail("duplicate_function", it->pos, "duplicate_function", "name", it->name, "line", line_of(o->pos), NULL);
                fail("duplicate_name", it->pos, "duplicate_name", "name", it->name, "kind", item_kind(o), "line",
                     line_of(o->pos), NULL);
            }
        }
    }
    for (int k = 0; k < P->ntests; k++) {
        Item *t = P->tests[k];
        for (int j = 0; j < k; j++) {
            Item *o = P->tests[j];
            if (o->mod == t->mod && o->desc_len == t->desc_len && memcmp(o->desc, t->desc, t->desc_len) == 0)
                fail("duplicate_test", t->pos, "duplicate_test", "desc", t->desc, "line", line_of(o->pos), NULL);
        }
    }
}

/* Does type t contain struct s by value? */
static bool contains(Type *t, Item *s, int depth) {
    if (depth > 1000) return false;
    switch (t->k) {
    case TK_ARRAY:
    case TK_OPT:
        return contains(t->elem, s, depth + 1);
    case TK_STRUCT:
        if (t->decl == s) return true;
        for (int k = 0; k < t->decl->nfields; k++) {
            if (t->decl->fields[k].ty && contains(t->decl->fields[k].ty, s, depth + 1)) return true;
        }
        return false;
    default:
        return false;
    }
}

static void check_types(void) {
    for (int m = 0; m < P->nmods; m++) {
        M = P->mods[m];
        for (int k = 0; k < M->nitems; k++) {
            Item *it = M->items[k];
            if (it->kind == IT_STRUCT) {
                for (int j = 0; j < it->nfields; j++) {
                    check_words(it->fields[j].name, it->fields[j].pos);
                    flush();
                    for (int q = 0; q < j; q++) {
                        if (strcmp(it->fields[q].name, it->fields[j].name) == 0)
                            fail("duplicate_field", it->fields[j].pos, "duplicate_field", "field", it->fields[j].name, NULL);
                    }
                }
                for (int j = 0; j < it->nfields; j++) {
                    it->fields[j].ty = resolve(it->fields[j].type, TC_FIELD, 0, it->fields[j].name);
                    flush();
                }
            } else if (it->kind == IT_ENUM) {
                for (int j = 0; j < it->nvariants; j++) {
                    check_words(it->variants[j], it->vpos[j]);
                    flush();
                    for (int q = 0; q < j; q++) {
                        if (strcmp(it->variants[q], it->variants[j]) == 0)
                            fail("duplicate_variant", it->vpos[j], "duplicate_variant", "variant", it->variants[j], NULL);
                    }
                }
            }
        }
    }
    for (int m = 0; m < P->nmods; m++) {
        M = P->mods[m];
        for (int k = 0; k < M->nitems; k++) {
            Item *it = M->items[k];
            if (it->kind != IT_STRUCT) continue;
            for (int j = 0; j < it->nfields; j++) {
                if (contains(it->fields[j].ty, it, 0))
                    fail("recursive_type", it->fields[j].type->pos, "recursive_type", "struct", it->name, "field",
                         it->fields[j].name, NULL);
            }
        }
    }
}

static void check_constants(void) {
    for (int m = 0; m < P->nmods; m++) {
        M = P->mods[m];
        for (int k = 0; k < M->nitems; k++) {
            Item *c = M->items[k];
            if (c->kind != IT_CONST) continue;
            FN = c;
            locals.len = scope.len = decls.len = 0;
            Type *t = resolve(c->ctype, TC_CONST, 0, c->name);
            flush();
            Expr *bad = not_constant(c->value);
            if (bad) fail("not_constant", bad->pos, "not_constant", NULL);
            Ctx ctx = {C_DECL, c->name, 0, NULL, NULL, NULL};
            want(c->value, t, &ctx, 0);
            flush();
            c->cty = t;
        }
    }
}

/* Can `from` reach `to` through calls? */
static bool calls_reach(Item *from, Item *to, Vec *seen) {
    if (from == to) return true;
    for (int k = 0; k < seen->len; k++) {
        if (seen->items[k] == from) return false;
    }
    vec_push(seen, from);
    for (int k = 0; k < calls.len; k++) {
        Call *c = calls.items[k];
        if (c->caller == from && calls_reach(c->callee, to, seen)) return true;
    }
    return false;
}

void check_program(Program *p) {
    P = p;
    check_uses();
    check_item_names();
    check_types();
    check_constants();
    /* signatures, quietly, so calls can be checked before their callee */
    for (int m = 0; m < P->nmods; m++) {
        M = P->mods[m];
        for (int k = 0; k < M->nitems; k++) {
            Item *f = M->items[k];
            if (f->kind != IT_FN) continue;
            for (int j = 0; j < f->nparams; j++) f->params[j].ty = resolve_quiet(f->params[j].type, TC_PARAM);
            if (f->ret) f->rtype = resolve_quiet(f->ret, TC_RESULT);
            if (f->fails) f->etype = resolve_quiet(f->fails, TC_RESULT);
        }
    }
    for (int m = 0; m < P->nmods; m++) {
        for (int k = 0; k < P->mods[m]->nitems; k++) {
            Item *f = P->mods[m]->items[k];
            if (f->kind == IT_FN || f->kind == IT_TEST) check_function(f);
        }
    }
    for (int m = 0; m < P->nmods; m++) {
        Module *mod = P->mods[m];
        for (int k = 0; k < mod->nuses; k++) {
            Use *u = mod->uses[k];
            if (!u->mentioned) fail("unused_use", u->part_pos[0], "unused_use", "module", u->parts[u->nparts - 1], NULL);
        }
    }
    Item *main_fn = NULL;
    if (P->main) {
        Item *it = find_item(P->main, "main");
        if (it && it->kind == IT_FN) main_fn = it;
    }
    if (!main_fn && P->program && !P->test_mode) fail("missing_main", P->main_missing_pos, "missing_main", NULL);
    if (main_fn) {
        if (main_fn->nparams) fail("bad_main", main_fn->pos, "bad_main.parameters", NULL);
        if (main_fn->ret) fail("bad_main", main_fn->pos, "bad_main.result", NULL);
        if (main_fn->fails) fail("bad_main", main_fn->pos, "bad_main.fails", NULL);
        main_fn->used = true;
    }
    for (int k = 0; k < calls.len; k++) {
        Call *c = calls.items[k];
        Vec seen = {0};
        if (!calls_reach(c->callee, c->caller, &seen)) continue;
        const char *fname = c->caller->kind == IT_TEST ? BARE "this test" : c->caller->name;
        if (c->callee == c->caller) fail("recursion", c->pos, "recursion.self", "fn", fname, NULL);
        fail("recursion", c->pos, "recursion.cycle", "fn", fname, "callee", c->callee->name, NULL);
    }
}
