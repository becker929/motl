/* The checker: names, types and flow (SPEC.md sections 5 to 8).
 *
 * Order (section 8): function names (reserved_name, duplicate_function)
 * for every function in source order; then each function in source order:
 * its signature left to right, its body one statement at a time, then
 * unused_variable / var_never_assigned per declaration, then
 * missing_return; then main; then recursion.
 *
 * Within one statement every error is collected (checking carries on with
 * TY_ANY where a type is unknown) and the one at the smallest position is
 * reported, ties broken by PRIORITY. For if and while, the statement is the
 * keyword and its condition; the blocks are statements of their own. */
#include "messages.h"

#include <stdarg.h>
#include <stdio.h>
#include <string.h>

const Builtin BUILTINS[] = {
    {"add", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_add"},
    {"sub", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_sub"},
    {"mul", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_mul"},
    {"neg", 1, {TY_I64}, TY_I64, OP_RUNTIME, "motl_neg"},
    {"div_trunc", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_div_trunc"},
    {"div_floor", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_div_floor"},
    {"rem", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_rem"},
    {"mod", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_mod"},
    {"wrap_add", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_wrap_add"},
    {"wrap_sub", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_wrap_sub"},
    {"wrap_mul", 2, {TY_I64, TY_I64}, TY_I64, OP_RUNTIME, "motl_wrap_mul"},
    {"eq", 2, {TY_I64, TY_I64}, TY_BOOL, OP_INFIX, "=="},
    {"ne", 2, {TY_I64, TY_I64}, TY_BOOL, OP_INFIX, "!="},
    {"lt", 2, {TY_I64, TY_I64}, TY_BOOL, OP_INFIX, "<"},
    {"le", 2, {TY_I64, TY_I64}, TY_BOOL, OP_INFIX, "<="},
    {"gt", 2, {TY_I64, TY_I64}, TY_BOOL, OP_INFIX, ">"},
    {"ge", 2, {TY_I64, TY_I64}, TY_BOOL, OP_INFIX, ">="},
    {"and", 2, {TY_BOOL, TY_BOOL}, TY_BOOL, OP_INFIX, "&&"},
    {"or", 2, {TY_BOOL, TY_BOOL}, TY_BOOL, OP_INFIX, "||"},
    {"not", 1, {TY_BOOL}, TY_BOOL, OP_NOT, "!"},
    {"print", 1, {TY_STR}, TY_VOID, OP_PRINT, "motl_print"},
    {"print_i64", 1, {TY_I64}, TY_VOID, OP_RUNTIME, "motl_print_i64"},
    {"print_bool", 1, {TY_BOOL}, TY_VOID, OP_RUNTIME, "motl_print_bool"},
    {"exit", 1, {TY_I64}, TY_VOID, OP_RUNTIME, "motl_exit"},
};
const int NBUILTINS = (int)(sizeof BUILTINS / sizeof BUILTINS[0]);

typedef struct {
    Func *caller;
    Func *callee;
    Pos pos;
} Call;


/* Tie-break order for errors at the same position in one statement. */
static const char *const PRIORITY[] = {
    "unreachable_code", "unknown_name", "reserved_name", "shadowing", "unknown_type",
    "wrong_arity", "not_assignable", "void_value", "unused_result", "type_mismatch",
};

/* A parameter, let or var anywhere in the function being checked. */
typedef struct {
    char *name;
    Pos pos;
} Decl;

typedef struct {
    Program *prog;
    Diag err;      /* the best error so far in the current statement */
    bool has_err;
    Func *fn;      /* the function being checked */
    Vec decls;     /* every declaration in fn, in source order (Decl *) */
    Vec locals;    /* the parameters and locals of fn checked so far */
    Vec scope;     /* the locals visible now (a stack) */
    Vec calls;     /* calls to user functions, in source order */
    const char *declaring; /* the let/var whose initializer is being checked */
} Checker;

/* Where a value is used, for choosing the type_mismatch / void_value entry. */
typedef enum { C_ARG, C_DECL, C_ASSIGN, C_COND, C_RETURN, C_DISCARD } CtxKind;

typedef struct {
    CtxKind kind;
    const char *name;      /* C_ARG: the callee; C_DECL, C_ASSIGN: the variable */
    int index;             /* C_ARG: argument number from 1 */
    const char *signature; /* C_ARG */
    const char *type;      /* the expected type, as shown */
    const char *kw;        /* C_COND: if or while */
} Ctx;

static int priority(const char *code) {
    int n = (int)(sizeof PRIORITY / sizeof PRIORITY[0]);
    for (int k = 0; k < n; k++) {
        if (strcmp(PRIORITY[k], code) == 0) return k;
    }
    return n;
}

static bool before(Pos a, Pos b) {
    return a.line < b.line || (a.line == b.line && a.col < b.col);
}

static bool same_pos(Pos a, Pos b) { return a.line == b.line && a.col == b.col; }

/* Record an error in the current statement; keep the one that wins. The
 * variadic part is the template's name/value pairs, ended by NULL. */
static void note(Checker *c, const char *code, Pos pos, const char *key, ...) {
    if (c->has_err) {
        if (before(c->err.pos, pos)) return;
        if (same_pos(c->err.pos, pos) && priority(c->err.code) <= priority(code)) return;
    }
    va_list ap;
    va_start(ap, key);
    c->err = diag_va(code, pos, key, ap);
    va_end(ap);
    c->has_err = true;
}

/* End of a statement (or of a signature item): report what it found. */
static void flush(Checker *c) {
    if (c->has_err) report(c->err);
}

static char *line_of(Pos p) { return strf("%d", p.line); }

static int find_builtin(const char *name) {
    for (int k = 0; k < NBUILTINS; k++) {
        if (strcmp(BUILTINS[k].name, name) == 0) return k;
    }
    return -1;
}

/* Reserved for later (SPEC.md section 6). */
static bool is_future_word(const char *name) {
    static const char *const words[] = {"for", "loop", "do", "until", "repeat", "foreach", "switch",
                                        "match", "case", "select", "elif", "elsif", "elseif"};
    for (size_t k = 0; k < sizeof words / sizeof words[0]; k++) {
        if (strcmp(words[k], name) == 0) return true;
    }
    return false;
}

static bool is_type_name(const char *name) {
    return strcmp(name, "i64") == 0 || strcmp(name, "bool") == 0 || strcmp(name, "str") == 0;
}

static Func *find_func(Program *prog, const char *name) {
    for (int k = 0; k < prog->nfuncs; k++) {
        if (strcmp(prog->funcs[k]->name, name) == 0) return prog->funcs[k];
    }
    return NULL;
}

static bool is_function(Checker *c, const char *name) {
    return find_builtin(name) >= 0 || find_func(c->prog, name) != NULL;
}

/* TY_ANY stands for an unknown type name; it is reported (unknown_type)
 * where it is written, and accepted anywhere a value is needed. */
static Type type_from_name(const char *name) {
    if (strcmp(name, "i64") == 0) return TY_I64;
    if (strcmp(name, "bool") == 0) return TY_BOOL;
    return TY_ANY;
}

static Type resolve_type(Checker *c, const char *name, Pos pos) {
    Type t = type_from_name(name);
    if (t == TY_ANY) note(c, "unknown_type", pos, "unknown_type", "name", name, NULL);
    return t;
}

/* A type as shown in messages; name is its source text (for unknown types). */
static const char *show_type(Type t, const char *name) {
    switch (t) {
    case TY_I64: return "`i64`";
    case TY_BOOL: return "`bool`";
    case TY_STR: return "a string";
    default: return ticked(name ? name : "?");
    }
}

static const char *builtin_type(Type t) {
    return t == TY_I64 ? "i64" : t == TY_BOOL ? "bool" : "string";
}

static const char *signature(int builtin, const Func *f) {
    Buf b = {0};
    buf_putc(&b, '`');
    if (builtin >= 0) {
        const Builtin *bi = &BUILTINS[builtin];
        buf_printf(&b, "%s(", bi->name);
        for (int k = 0; k < bi->nparams; k++) buf_printf(&b, "%s%s", k ? ", " : "", builtin_type(bi->params[k]));
        buf_putc(&b, ')');
        if (bi->result != TY_VOID) buf_printf(&b, ": %s", builtin_type(bi->result));
    } else {
        buf_printf(&b, "%s(", f->name);
        for (int k = 0; k < f->nparams; k++)
            buf_printf(&b, "%s%s: %s", k ? ", " : "", f->params[k].name, f->params[k].type_name);
        buf_putc(&b, ')');
        if (f->ret_name) buf_printf(&b, ": %s", f->ret_name);
    }
    buf_putc(&b, '`');
    return b.data;
}

/* ---- names --------------------------------------------------------------- */

static Local *find_visible(Checker *c, const char *name) {
    for (int k = c->scope.len - 1; k >= 0; k--) {
        Local *l = c->scope.items[k];
        if (strcmp(l->name, name) == 0) return l;
    }
    return NULL;
}

/* The first declaration of name anywhere in the function, or NULL. */
static Decl *find_decl(Checker *c, const char *name) {
    for (int k = 0; k < c->decls.len; k++) {
        Decl *d = c->decls.items[k];
        if (strcmp(d->name, name) == 0) return d;
    }
    return NULL;
}

static Local *find_local(Checker *c, const char *name) {
    for (int k = 0; k < c->locals.len; k++) {
        Local *l = c->locals.items[k];
        if (strcmp(l->name, name) == 0) return l;
    }
    return NULL;
}

static void collect_decls(Vec *out, const Block *b) {
    for (int k = 0; k < b->n; k++) {
        const Stmt *s = b->stmts[k];
        if (s->kind == S_LET || s->kind == S_VAR) {
            Decl *d = xalloc(sizeof *d);
            d->name = s->name;
            d->pos = s->name_pos;
            vec_push(out, d);
        }
        if (s->then) collect_decls(out, s->then);
        if (s->els) collect_decls(out, s->els);
    }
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

/* Keep the best suggestion: smallest distance (at most 2), then byte order. */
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
    {"print_integer", "print_i64"},
    {"plus", "add"}, {"minus", "sub"}, {"subtract", "sub"}, {"times", "mul"}, {"multiply", "mul"},
    {"div", "div_trunc"}, {"divide", "div_trunc"}, {"modulo", "mod"},
    {"equals", "eq"}, {"equal", "eq"}, {"is_equal", "eq"},
    {"less", "lt"}, {"less_than", "lt"}, {"greater", "gt"}, {"greater_than", "gt"},
    {"negate", "neg"}, {"quit", "exit"},
};

static const char *suggest_call(Checker *c, const char *name) {
    for (size_t k = 0; k < sizeof ALIASES / sizeof ALIASES[0]; k++) {
        if (strcmp(ALIASES[k].from, name) == 0) return ALIASES[k].to;
    }
    const char *best = NULL;
    int best_d = 0;
    for (int k = 0; k < NBUILTINS; k++) consider(name, BUILTINS[k].name, &best, &best_d);
    for (int k = 0; k < c->prog->nfuncs; k++) consider(name, c->prog->funcs[k]->name, &best, &best_d);
    return best;
}

static const char *suggest_value(Checker *c, const char *name) {
    const char *best = NULL;
    int best_d = 0;
    for (int k = 0; k < c->scope.len; k++) consider(name, ((Local *)c->scope.items[k])->name, &best, &best_d);
    return best;
}

/* unknown_name for a name that is not visible, used as a value or (when
 * assign is set) as an assignment's target. Function names are handled by
 * the caller. */
static void unknown_variable(Checker *c, const char *name, Pos pos, bool assign) {
    if (c->declaring && strcmp(c->declaring, name) == 0) {
        note(c, "unknown_name", pos, "unknown_name.own_declaration", "name", name, NULL);
        return;
    }
    Decl *d = find_decl(c, name);
    if (d && before(pos, d->pos)) {
        note(c, "unknown_name", pos, "unknown_name.before_declaration", "name", name, "line", line_of(d->pos), NULL);
        return;
    }
    if (d) {
        Local *l = find_local(c, name);
        if (l && l->ended) {
            note(c, "unknown_name", pos, "unknown_name.out_of_scope", "name", name, "line", line_of(d->pos), NULL);
            return;
        }
    }
    const char *s = suggest_value(c, name);
    if (s) note(c, "unknown_name", pos, "unknown_name.suggest", "name", name, "s", s, NULL);
    else if (assign) note(c, "unknown_name", pos, "unknown_name.assign_target", "name", name, NULL);
    else note(c, "unknown_name", pos, "unknown_name.value", "name", name, NULL);
}

/* reserved_name, then shadowing, for a parameter or local named at pos. */
static Local *declare(Checker *c, char *name, Pos pos, LocalKind kind, char *type_name) {
    const char *what = kind == L_PARAM ? "parameter" : "variable";
    if (find_builtin(name) >= 0)
        note(c, "reserved_name", pos, "reserved_name.builtin", "name", name, "kind", what, NULL);
    else if (is_future_word(name))
        note(c, "reserved_name", pos, "reserved_name.future", "name", name, "kind", what, NULL);
    else if (is_type_name(name))
        note(c, "reserved_name", pos, "reserved_name.type", "name", name, "kind", what, NULL);
    Func *f = find_func(c->prog, name);
    if (f) note(c, "shadowing", pos, "shadowing.function", "name", name, "line", line_of(f->pos), NULL);
    Local *prev = find_local(c, name);
    if (prev) note(c, "shadowing", pos, "shadowing.local", "name", name, "line", line_of(prev->pos), NULL);
    Local *l = xalloc(sizeof *l);
    l->name = name;
    l->pos = pos;
    l->kind = kind;
    l->type_name = type_name;
    vec_push(&c->locals, l);
    return l;
}

/* ---- expressions --------------------------------------------------------- */

static Type check_expr(Checker *c, Expr *e);

/* Check e where a value of type want is needed. TY_ANY as want accepts any
 * value except a str. */
static void check_value(Checker *c, Expr *e, Type want, const Ctx *ctx) {
    Type got = check_expr(c, e);
    if (got == TY_VOID) {
        note(c, "void_value", e->pos, ctx->kind == C_DISCARD ? "void_value.discard" : "void_value", "name", e->name, NULL);
        return;
    }
    if (got == TY_STR && want != TY_STR) {
        if (ctx->kind == C_ARG)
            note(c, "type_mismatch", e->pos, "type_mismatch.string_argument", "i", strf("%d", ctx->index), "name",
                 ctx->name, "expected", ctx->type, "signature", ctx->signature, NULL);
        else
            note(c, "type_mismatch", e->pos, "type_mismatch.string", NULL);
        return;
    }
    if (got == TY_ANY || want == TY_ANY || got == want) return;
    const char *actual = show_type(got, NULL);
    switch (ctx->kind) {
    case C_ARG:
        if (strcmp(ctx->name, "print") == 0)
            note(c, "type_mismatch", e->pos, "type_mismatch.print_argument", "actual", actual, NULL);
        else
            note(c, "type_mismatch", e->pos, "type_mismatch.argument", "i", strf("%d", ctx->index), "name", ctx->name,
                 "expected", ctx->type, "actual", actual, "signature", ctx->signature, NULL);
        break;
    case C_COND:
        note(c, "type_mismatch", e->pos, "type_mismatch.condition", "kw", ctx->kw, "actual", actual, NULL);
        break;
    case C_DECL:
        note(c, "type_mismatch", e->pos, "type_mismatch.declaration", "name", ctx->name, "type", ctx->type, "actual",
             actual, NULL);
        break;
    case C_ASSIGN:
        note(c, "type_mismatch", e->pos, "type_mismatch.assignment", "name", ctx->name, "type", ctx->type, "actual",
             actual, NULL);
        break;
    case C_RETURN:
        note(c, "type_mismatch", e->pos, "type_mismatch.return_value", "fn", c->fn->name, "type", ctx->type, "actual",
             actual, NULL);
        break;
    case C_DISCARD:
        break;
    }
}

static Type check_call(Checker *c, Expr *e) {
    int b = find_builtin(e->name);
    Func *f = b < 0 ? find_func(c->prog, e->name) : NULL;
    if (b < 0 && !f) {
        const char *s;
        if (find_decl(c, e->name))
            note(c, "unknown_name", e->pos, "unknown_name.call_variable", "name", e->name, NULL);
        else if ((s = suggest_call(c, e->name)))
            note(c, "unknown_name", e->pos, "unknown_name.call_suggest", "name", e->name, "s", s, NULL);
        else
            note(c, "unknown_name", e->pos, "unknown_name.call", "name", e->name, NULL);
        for (int k = 0; k < e->nargs; k++) check_expr(c, e->args[k]);
        return TY_ANY;
    }
    int nparams = b >= 0 ? BUILTINS[b].nparams : f->nparams;
    const char *sig = signature(b, f);
    if (e->nargs != nparams)
        note(c, "wrong_arity", e->pos, "wrong_arity", "name", e->name, "args_n", count_args(nparams), "args_m",
             count_args(e->nargs), "signature", sig, NULL);
    if (f) {
        Call *call = xalloc(sizeof *call);
        call->caller = c->fn;
        call->callee = f;
        call->pos = e->pos;
        vec_push(&c->calls, call);
        f->called = true;
    }
    for (int k = 0; k < e->nargs; k++) {
        if (k >= nparams) {
            check_expr(c, e->args[k]);
            continue;
        }
        Type want = b >= 0 ? BUILTINS[b].params[k] : f->param_types[k];
        Ctx ctx = {C_ARG, e->name, k + 1, sig, show_type(want, f ? f->params[k].type_name : NULL), NULL};
        check_value(c, e->args[k], want, &ctx);
    }
    e->builtin = b;
    e->func = f;
    return b >= 0 ? BUILTINS[b].result : f->ret;
}

static Type check_expr(Checker *c, Expr *e) {
    switch (e->kind) {
    case E_INT: e->type = TY_I64; break;
    case E_BOOL: e->type = TY_BOOL; break;
    case E_STR: e->type = TY_STR; break;
    case E_NAME: {
        e->type = TY_ANY;
        Local *l = find_visible(c, e->name);
        if (l) {
            l->read = true;
            e->local = l;
            e->type = l->type;
        } else if (is_function(c, e->name)) {
            note(c, "unknown_name", e->pos, "unknown_name.function_as_value", "name", e->name, NULL);
        } else {
            unknown_variable(c, e->name, e->pos, false);
        }
        break;
    }
    case E_CALL: e->type = check_call(c, e); break;
    }
    return e->type;
}

/* ---- statements ---------------------------------------------------------- */

static bool check_block(Checker *c, Block *b);

/* Returns whether the statement always returns. */
static bool check_stmt(Checker *c, Stmt *s) {
    switch (s->kind) {
    case S_LET:
    case S_VAR: {
        Local *l = declare(c, s->name, s->name_pos, s->kind == S_LET ? L_LET : L_VAR, s->type_name);
        l->type = resolve_type(c, s->type_name, s->type_pos);
        Ctx ctx = {C_DECL, s->name, 0, NULL, show_type(l->type, s->type_name), NULL};
        c->declaring = s->name;
        check_value(c, s->expr, l->type, &ctx);
        c->declaring = NULL;
        vec_push(&c->scope, l);
        s->local = l;
        return false;
    }
    case S_ASSIGN: {
        Local *l = find_visible(c, s->name);
        Ctx any = {C_ASSIGN, s->name, 0, NULL, NULL, NULL};
        if (!l) {
            if (is_function(c, s->name))
                note(c, "not_assignable", s->name_pos, "not_assignable.function", "name", s->name, NULL);
            else
                unknown_variable(c, s->name, s->name_pos, true);
            check_value(c, s->expr, TY_ANY, &any);
            return false;
        }
        if (l->kind == L_LET)
            note(c, "not_assignable", s->name_pos, "not_assignable.let", "name", s->name, "line", line_of(l->pos), "t",
                 l->type_name, NULL);
        else if (l->kind == L_PARAM)
            note(c, "not_assignable", s->name_pos, "not_assignable.parameter", "name", s->name, "t", l->type_name, NULL);
        Ctx ctx = {C_ASSIGN, s->name, 0, NULL, show_type(l->type, l->type_name), NULL};
        check_value(c, s->expr, l->type, &ctx);
        l->assigned = true;
        s->local = l;
        return false;
    }
    case S_DISCARD: {
        Ctx ctx = {C_DISCARD, NULL, 0, NULL, NULL, NULL};
        check_value(c, s->expr, TY_ANY, &ctx);
        return false;
    }
    case S_IF: {
        Ctx ctx = {C_COND, NULL, 0, NULL, NULL, "if"};
        check_value(c, s->expr, TY_BOOL, &ctx);
        flush(c);
        bool then_returns = check_block(c, s->then);
        bool else_returns = s->els ? check_block(c, s->els) : false;
        return then_returns && else_returns;
    }
    case S_WHILE: {
        Ctx ctx = {C_COND, NULL, 0, NULL, NULL, "while"};
        check_value(c, s->expr, TY_BOOL, &ctx);
        flush(c);
        check_block(c, s->then);
        return false;
    }
    case S_RETURN: {
        Func *f = c->fn;
        if (f->ret == TY_VOID) {
            Ctx any = {C_RETURN, NULL, 0, NULL, NULL, NULL};
            if (s->expr) {
                note(c, "type_mismatch", s->pos, "type_mismatch.return_extra", "fn", f->name, NULL);
                check_value(c, s->expr, TY_ANY, &any);
            }
        } else if (!s->expr) {
            note(c, "type_mismatch", s->pos, "type_mismatch.return_missing", "fn", f->name, "type",
                 show_type(f->ret, f->ret_name), NULL);
        } else {
            Ctx ctx = {C_RETURN, NULL, 0, NULL, show_type(f->ret, f->ret_name), NULL};
            check_value(c, s->expr, f->ret, &ctx);
        }
        return true;
    }
    case S_CALL:
        if (check_expr(c, s->expr) != TY_VOID)
            note(c, "unused_result", s->expr->pos, "unused_result", "name", s->expr->name, NULL);
        return false;
    }
    return false;
}

/* Returns whether the block always returns. */
static bool check_block(Checker *c, Block *b) {
    int mark = c->scope.len;
    bool returns = false;
    for (int k = 0; k < b->n; k++) {
        if (returns) note(c, "unreachable_code", b->stmts[k]->pos, "unreachable_code", NULL);
        returns = check_stmt(c, b->stmts[k]);
        flush(c);
    }
    for (int k = mark; k < c->scope.len; k++) ((Local *)c->scope.items[k])->ended = true;
    c->scope.len = mark;
    return returns;
}

static void check_function(Checker *c, Func *f) {
    c->fn = f;
    c->locals.len = 0;
    c->scope.len = 0;
    c->decls.len = 0;
    for (int k = 0; k < f->nparams; k++) {
        Decl *d = xalloc(sizeof *d);
        d->name = f->params[k].name;
        d->pos = f->params[k].pos;
        vec_push(&c->decls, d);
    }
    collect_decls(&c->decls, f->body);

    for (int k = 0; k < f->nparams; k++) {
        Param *p = &f->params[k];
        Local *l = declare(c, p->name, p->pos, L_PARAM, p->type_name);
        flush(c);
        l->type = resolve_type(c, p->type_name, p->type_pos);
        flush(c);
        p->local = l;
        vec_push(&c->scope, l);
    }
    if (f->ret_name) resolve_type(c, f->ret_name, f->ret_pos);
    flush(c);

    bool returns = check_block(c, f->body);

    for (int k = 0; k < c->locals.len; k++) {
        Local *l = c->locals.items[k];
        if (!l->read) {
            const char *key = l->kind == L_PARAM ? "unused_variable.parameter"
                              : l->assigned      ? "unused_variable.write_only"
                                                 : "unused_variable.local";
            fail("unused_variable", l->pos, key, "name", l->name, NULL);
        }
        if (l->kind == L_VAR && !l->assigned)
            fail("var_never_assigned", l->pos, "var_never_assigned", "name", l->name, "t", l->type_name, NULL);
    }
    if (f->ret != TY_VOID && !returns)
        fail("missing_return", f->close, "missing_return", "fn", f->name, "type", show_type(f->ret, f->ret_name), NULL);
}

/* Can `from` reach `to` through calls? Depth-first over the call list. */
static bool reaches(Checker *c, Func *from, Func *to, bool *seen) {
    if (from == to) return true;
    if (seen[from->index]) return false;
    seen[from->index] = true;
    for (int k = 0; k < c->calls.len; k++) {
        Call *call = c->calls.items[k];
        if (call->caller == from && reaches(c, call->callee, to, seen)) return true;
    }
    return false;
}

void check(Program *prog, Pos end) {
    Checker c = {0};
    c.prog = prog;

    for (int k = 0; k < prog->nfuncs; k++) {
        Func *f = prog->funcs[k];
        f->index = k;
        if (find_builtin(f->name) >= 0)
            fail("reserved_name", f->pos, "reserved_name.builtin", "name", f->name, "kind", "function", NULL);
        if (is_future_word(f->name))
            fail("reserved_name", f->pos, "reserved_name.future", "name", f->name, "kind", "function", NULL);
        if (is_type_name(f->name))
            fail("reserved_name", f->pos, "reserved_name.type", "name", f->name, "kind", "function", NULL);
        Func *first = find_func(prog, f->name);
        if (first != f) fail("duplicate_function", f->pos, "duplicate_function", "name", f->name, "line", line_of(first->pos), NULL);
        f->param_types = xalloc(sizeof(Type) * (size_t)(f->nparams ? f->nparams : 1));
        for (int j = 0; j < f->nparams; j++) f->param_types[j] = type_from_name(f->params[j].type_name);
        f->ret = f->ret_name ? type_from_name(f->ret_name) : TY_VOID;
    }

    for (int k = 0; k < prog->nfuncs; k++) check_function(&c, prog->funcs[k]);

    Func *main_fn = find_func(prog, "main");
    if (!main_fn) fail("missing_main", end, "missing_main", NULL);
    if (main_fn->nparams) fail("bad_main", main_fn->pos, "bad_main.parameters", NULL);
    if (main_fn->ret_name) fail("bad_main", main_fn->pos, "bad_main.result", NULL);

    bool *seen = xalloc(sizeof(bool) * (size_t)(prog->nfuncs ? prog->nfuncs : 1));
    for (int k = 0; k < c.calls.len; k++) {
        Call *call = c.calls.items[k];
        memset(seen, 0, sizeof(bool) * (size_t)prog->nfuncs);
        if (!reaches(&c, call->callee, call->caller, seen)) continue;
        if (call->callee == call->caller) fail("recursion", call->pos, "recursion.self", "fn", call->caller->name, NULL);
        fail("recursion", call->pos, "recursion.cycle", "fn", call->caller->name, "callee", call->callee->name, NULL);
    }
}
