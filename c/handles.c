/* The handle walk: SPEC.md sections 7.4 and 11.3. Each handle variable is
 * live or consumed; the walk follows the body in source order and reports
 * the first error it finds. */
#include "messages.h"

#include <string.h>

typedef struct {
    int *consumed; /* per handle: 0 if live, else the line of the sink or return */
} State;

typedef struct {
    int mark;      /* scope length when the loop started */
    State start;
} Loop;

static Local **H;  /* the handle variables of the function */
static int NH;
static int *scope; /* indexes into H, innermost last */
static int nscope;

static int index_of(const Local *l) {
    for (int k = 0; k < NH; k++) {
        if (H[k] == l) return k;
    }
    return -1;
}

static void add_handle(Local *l) {
    if (index_of(l) >= 0) return;
    Local **h = xalloc(sizeof(Local *) * (size_t)(NH + 1));
    if (NH) memcpy(h, H, sizeof(Local *) * (size_t)NH);
    h[NH++] = l;
    H = h;
}

static State copy(State s) {
    State c;
    c.consumed = xalloc(sizeof(int) * (size_t)(NH + 1));
    memcpy(c.consumed, s.consumed, sizeof(int) * (size_t)NH);
    return c;
}

static const char *close_text(const Local *l) {
    /* the label is left out when the handle is named like the parameter (SPEC.md section 8.1) */
    const char *label = l->type->k == TK_FILE ? "handle" : l->type->k == TK_CONN ? "peer" : "server";
    char *arg = strcmp(l->name, label) == 0 ? strf("sink %s", l->name) : strf("%s: sink %s", label, l->name);
    if (l->type->k == TK_FILE) return strf("`file_close(%s) else as failure`", arg);
    if (l->type->k == TK_CONN) return strf("`connection_close(%s, linger_milliseconds: 1000) ...`", arg);
    return strf("`listener_close(%s) ...`", arg);
}

static _Noreturn void not_closed(const Local *l, Pos pos) {
    fail("handle_not_closed", pos, "handle_not_closed", "name", l->name, "close", close_text(l), NULL);
}

static void push_scope(int h) {
    int *s = xalloc(sizeof(int) * (size_t)(nscope + 1));
    if (nscope) memcpy(s, scope, sizeof(int) * (size_t)nscope);
    s[nscope++] = h;
    scope = s;
}

static Local *handle_name(const Expr *e) {
    if (e->kind != E_PATH || e->nsegs != 0 || e->root != R_LOCAL || !e->local) return NULL;
    return index_of(e->local) >= 0 ? e->local : NULL;
}

static void use_handle(const Expr *e, State st, bool consume) {
    Local *l = handle_name(e);
    if (!l) return;
    int h = index_of(l);
    if (st.consumed[h])
        fail("handle_used_after_close", e->pos, "handle_used_after_close", "name", l->name, "line",
             strf("%d", st.consumed[h]), NULL);
    if (consume) st.consumed[h] = e->pos.line;
}

static void walk_expr(Expr *e, State st) {
    if (!e) return;
    switch (e->kind) {
    case E_SOME:
    case E_CONV:
        walk_expr(e->inner, st);
        break;
    case E_ARRAY:
        for (int k = 0; k < e->nelems; k++) walk_expr(e->elems[k], st);
        break;
    case E_STRUCT:
        for (int k = 0; k < e->nfields; k++) walk_expr(e->fields[k].value, st);
        break;
    case E_PATH:
    case E_CALL:
        for (int k = 0; k < e->nsegs; k++) {
            if (e->segs[k].kind != SEG_FIELD) {
                walk_expr(e->segs[k].index, st);
                walk_expr(e->segs[k].hi, st);
            }
        }
        for (int k = 0; k < e->nargs; k++) {
            Arg *a = &e->args[k];
            if (a->mode == MODE_SINK) use_handle(a->expr, st, true);
            else if (a->mode == MODE_INOUT && handle_name(a->expr)) use_handle(a->expr, st, false);
            else walk_expr(a->expr, st);
        }
        break;
    default:
        break;
    }
}

static bool walk_block(Block *b, State st, Loop *loop, Local **extra, int nextra);

/* Branches that don't end must agree on the handles in scope. */
static void merge(State *outs, bool *ends, int n, State st, Pos at) {
    int first = -1;
    for (int k = 0; k < n; k++) {
        if (ends[k]) continue;
        if (first < 0) {
            first = k;
            continue;
        }
        for (int j = 0; j < nscope; j++) {
            int h = scope[j];
            if ((outs[k].consumed[h] != 0) != (outs[first].consumed[h] != 0))
                fail("handle_maybe_closed", at, "handle_maybe_closed", "name", H[h]->name, NULL);
        }
    }
    if (first >= 0) memcpy(st.consumed, outs[first].consumed, sizeof(int) * (size_t)NH);
}

/* break or continue: leave the loop's scopes, keep the outer handles. */
static void loop_exit(Loop *loop, State st, Pos pos) {
    for (int j = nscope - 1; j >= loop->mark; j--) {
        int h = scope[j];
        if (!st.consumed[h]) not_closed(H[h], pos);
    }
    for (int j = 0; j < loop->mark; j++) {
        int h = scope[j];
        if ((st.consumed[h] != 0) != (loop->start.consumed[h] != 0))
            fail("handle_closed_in_loop", pos, "handle_closed_in_loop", "name", H[h]->name, NULL);
    }
}

static void walk_loop(Block *body, State st) {
    Loop loop = {nscope, copy(st)};
    State in = copy(st);
    bool ends = walk_block(body, in, &loop, NULL, 0);
    if (!ends) {
        for (int j = 0; j < loop.mark; j++) {
            int h = scope[j];
            if ((in.consumed[h] != 0) != (st.consumed[h] != 0))
                fail("handle_closed_in_loop", body->close, "handle_closed_in_loop", "name", H[h]->name, NULL);
        }
    }
}

/* Returns whether the statement ends. */
static bool walk_stmt(Stmt *s, State st, Loop *loop) {
    switch (s->kind) {
    case S_LET:
    case S_VAR:
        walk_expr(s->expr, st);
        if (s->ec) walk_block(s->ec->block, copy(st), loop, NULL, 0);
        return false;
    case S_ASSIGN:
        walk_expr(s->target, st);
        walk_expr(s->expr, st);
        return false;
    case S_DISCARD:
        walk_expr(s->expr, st);
        return false;
    case S_CALL:
        walk_expr(s->expr, st);
        if (s->is_exit) return true;
        if (s->ec) walk_block(s->ec->block, copy(st), loop, NULL, 0);
        return false;
    case S_RETURN:
        if (s->expr && handle_name(s->expr)) use_handle(s->expr, st, true);
        else walk_expr(s->expr, st);
        for (int j = nscope - 1; j >= 0; j--) {
            if (!st.consumed[scope[j]]) not_closed(H[scope[j]], s->pos);
        }
        return true;
    case S_FAIL:
        walk_expr(s->expr, st);
        for (int j = nscope - 1; j >= 0; j--) {
            if (!st.consumed[scope[j]]) not_closed(H[scope[j]], s->pos);
        }
        return true;
    case S_BREAK:
    case S_CONTINUE:
        if (loop) loop_exit(loop, st, s->pos);
        return true;
    case S_IF: {
        walk_expr(s->expr, st);
        State outs[2] = {copy(st), copy(st)};
        bool ends[2];
        ends[0] = walk_block(s->then, outs[0], loop, NULL, 0);
        if (s->els) ends[1] = walk_block(s->els, outs[1], loop, NULL, 0);
        else if (s->elif) ends[1] = walk_stmt(s->elif, outs[1], loop);
        else ends[1] = false;
        merge(outs, ends, 2, st, s->pos);
        return ends[0] && ends[1];
    }
    case S_MATCH: {
        walk_expr(s->expr, st);
        int n = s->narms + (s->else_arm ? 1 : 0);
        State *outs = xalloc(sizeof(State) * (size_t)(n + 1));
        bool *ends = xalloc(sizeof(bool) * (size_t)(n + 1));
        bool all = true;
        for (int k = 0; k < n; k++) {
            outs[k] = copy(st);
            Block *b = k < s->narms ? s->arms[k].block : s->else_arm;
            ends[k] = walk_block(b, outs[k], loop, NULL, 0);
            if (!ends[k]) all = false;
        }
        merge(outs, ends, n, st, s->pos);
        return all;
    }
    case S_WHILE:
        walk_expr(s->expr, st);
        walk_loop(s->then, st);
        return false;
    case S_FOR:
        walk_expr(s->expr, st);
        walk_expr(s->hi, st);
        walk_loop(s->then, st);
        return false;
    }
    return false;
}

static bool walk_block(Block *b, State st, Loop *loop, Local **extra, int nextra) {
    int mark = nscope;
    for (int k = 0; k < nextra; k++) push_scope(index_of(extra[k]));
    for (int k = 0; k < b->n; k++) {
        Stmt *s = b->stmts[k];
        bool ends = walk_stmt(s, st, loop);
        if ((s->kind == S_LET || s->kind == S_VAR) && s->local && is_handle(s->local->type)) {
            int h = index_of(s->local);
            st.consumed[h] = 0;
            push_scope(h);
        }
        if (ends) {
            nscope = mark;
            return true;
        }
    }
    for (int j = nscope - 1; j >= mark; j--) {
        if (!st.consumed[scope[j]]) not_closed(H[scope[j]], b->close);
    }
    nscope = mark;
    return false;
}

static void collect(Block *b);

static void collect_stmt(Stmt *s) {
    if ((s->kind == S_LET || s->kind == S_VAR) && s->local && is_handle(s->local->type)) add_handle(s->local);
    if (s->ec) collect(s->ec->block);
    if (s->then) collect(s->then);
    if (s->els) collect(s->els);
    if (s->elif) collect_stmt(s->elif);
    for (int k = 0; k < s->narms; k++) collect(s->arms[k].block);
    if (s->else_arm) collect(s->else_arm);
}

static void collect(Block *b) {
    for (int k = 0; k < b->n; k++) collect_stmt(b->stmts[k]);
}

void handle_walk(Item *fn) {
    H = NULL;
    NH = 0;
    scope = NULL;
    nscope = 0;
    Local **params = xalloc(sizeof(Local *) * (size_t)(fn->nparams + 1));
    int np = 0;
    for (int k = 0; k < fn->nparams; k++) {
        Param *p = &fn->params[k];
        if (p->mode == MODE_SINK && p->local && is_handle(p->local->type)) {
            add_handle(p->local);
            params[np++] = p->local;
        }
    }
    collect(fn->body);
    if (NH == 0) return;
    State st = {xalloc(sizeof(int) * (size_t)NH)};
    walk_block(fn->body, st, NULL, params, np);
}
