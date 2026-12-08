/* The parser: SPEC.md section 4. Recursive descent. Each place where
 * parsing can fail reports its own MESSAGES.md entry (section 6), with the
 * token found. A lexing error is a T_ERROR token: it is reported when the
 * parser reaches it, so an earlier syntax error wins. Whitespace means
 * nothing (section 4.1). */
#include "messages.h"

#include <string.h>

typedef struct {
    const char *word; /* function, test, if, while, for, match, else */
    int line;         /* the line of the token that opened it */
} Open;

typedef struct {
    Token *toks;
    int count;
    int i;
    Open *open;       /* the blocks open now (innermost last), for messages */
    int nopen;
    int cap;
    Module *mod;
    int level;        /* the level of the innermost statement, value or type */
} Parser;

/* SPEC.md section 4.3: the deepest level a statement, value or type may have. */
enum { MAX_LEVEL = 200 };

static Token *peek(Parser *p) { return &p->toks[p->i]; }
static Token *peek_n(Parser *p, int n) {
    int k = p->i;
    for (int j = 0; j < n; j++) {
        if (p->toks[k].kind == T_EOF || p->toks[k].kind == T_ERROR) break;
        k++;
    }
    return &p->toks[k];
}
static TokKind kind(Parser *p) { return p->toks[p->i].kind; }

/* ${found}, MESSAGES.md section 3 */
static const char *found(const Token *t) {
    if (t->kind == T_EOF) return "the end of the file";
    if (t->kind == T_STRING) return "a string";
    return ticked(t->text);
}

/* Accept the current token. */
static Token *advance(Parser *p) {
    Token *t = &p->toks[p->i];
    if (t->kind == T_ERROR) report(*t->err);
    if (t->kind != T_EOF) p->i++;
    return t;
}

/* The current token begins a statement or item. Whitespace means nothing
 * (SPEC.md section 4.1), so this only reports a lexing error found here. */
static void starter(Parser *p, int depth) {
    (void)depth;
    Token *t = peek(p);
    if (t->kind == T_ERROR) report(*t->err);
}

/* A syntax_error with template `key`; ${found} is filled in, plus up to
 * three more name/value pairs. With name_rule (entries marked "(name)"), a
 * keyword found gets the keyword help line instead. */
static _Noreturn void syntax(const Token *t, const char *key, bool name_rule, const char *n1, const char *v1,
                             const char *n2, const char *v2, const char *n3, const char *v3) {
    if (t->kind == T_ERROR) report(*t->err);
    const char *f = found(t);
    Diag d = diag("syntax_error", t->pos, key, "found", f, n1, v1, n2, v2, n3, v3, NULL);
    if (name_rule && IS_KEYWORD(t->kind)) d.help = fill(KEYWORD_NAME_HELP, "found", f, NULL);
    report(d);
}

/* One level deeper, for the statement, value or type that begins at the
 * current token (SPEC.md section 4.3). A lexing error there is reported
 * instead. */
static void enter(Parser *p) {
    Token *t = peek(p);
    if (p->level >= MAX_LEVEL) {
        if (t->kind == T_ERROR) report(*t->err);
        fail("nesting_too_deep", t->pos, "nesting_too_deep", NULL);
    }
    p->level++;
}

static void leave(Parser *p) { p->level--; }

#define SYN0(t, key) syntax((t), (key), false, NULL, NULL, NULL, NULL, NULL, NULL)
#define SYN1(t, key, n1, v1) syntax((t), (key), false, (n1), (v1), NULL, NULL, NULL, NULL)
#define SYN2(t, key, n1, v1, n2, v2) syntax((t), (key), false, (n1), (v1), (n2), (v2), NULL, NULL)
#define NSYN0(t, key) syntax((t), (key), true, NULL, NULL, NULL, NULL, NULL, NULL)
#define NSYN1(t, key, n1, v1) syntax((t), (key), true, (n1), (v1), NULL, NULL, NULL, NULL)
#define NSYN2(t, key, n1, v1, n2, v2) syntax((t), (key), true, (n1), (v1), (n2), (v2), NULL, NULL)

/* INT token value; literal_overflow above the largest u64. */
static uint64_t int_value(const Token *t) {
    const char *s = t->text;
    unsigned base = 10;
    if (s[0] == '0' && (s[1] == 'x' || s[1] == 'o' || s[1] == 'b')) {
        base = s[1] == 'x' ? 16 : s[1] == 'o' ? 8 : 2;
        s += 2;
    }
    uint64_t v = 0;
    for (; *s; s++) {
        unsigned d = *s >= 'a' ? (unsigned)(*s - 'a' + 10) : (unsigned)(*s - '0');
        if (v > (UINT64_MAX - d) / base) fail("literal_overflow", t->pos, "literal_overflow", "text", t->text, NULL);
        v = v * base + d;
    }
    return v;
}

static Expr *new_expr(ExprKind k, Pos pos) {
    Expr *e = xalloc(sizeof *e);
    e->kind = k;
    e->pos = pos;
    return e;
}

/* ---- types --------------------------------------------------------------- */

static TypeExpr *parse_type_inner(Parser *p);

/* A type, one level deeper than what holds it. */
static TypeExpr *parse_type(Parser *p) {
    enter(p);
    TypeExpr *ty = parse_type_inner(p);
    leave(p);
    return ty;
}

/* type = "array" INT "of" type | "slice" "of" type | "optional" type | IDENT [ "." IDENT ] */
static TypeExpr *parse_type_inner(Parser *p) {
    Token *t = peek(p);
    TypeExpr *ty = xalloc(sizeof *ty);
    ty->pos = t->pos;
    if (t->kind == T_ARRAY) {
        advance(p);
        if (kind(p) != T_INT) SYN0(peek(p), "syntax.array_size");
        Token *n = advance(p);
        ty->kind = TX_ARRAY;
        ty->size = int_value(n);
        ty->size_text = n->text;
        ty->size_pos = n->pos;
        if (kind(p) != T_OF) SYN0(peek(p), "syntax.array_of");
        advance(p);
        ty->elem = parse_type(p);
        ty->text = strf("array %s of %s", n->text, ty->elem->text);
        return ty;
    }
    if (t->kind == T_SLICE) {
        advance(p);
        if (kind(p) != T_OF) SYN0(peek(p), "syntax.slice_of");
        advance(p);
        ty->kind = TX_SLICE;
        ty->elem = parse_type(p);
        ty->text = strf("slice of %s", ty->elem->text);
        return ty;
    }
    if (t->kind == T_OPTIONAL) {
        advance(p);
        ty->kind = TX_OPT;
        ty->elem = parse_type(p);
        ty->text = strf("optional %s", ty->elem->text);
        return ty;
    }
    if (t->kind != T_IDENT) SYN0(t, "syntax.type");
    advance(p);
    ty->kind = TX_NAME;
    ty->name = t->text;
    ty->name_pos = t->pos;
    ty->text = t->text;
    if (kind(p) == T_DOT) {
        advance(p);
        if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.type_after_dot");
        Token *n = advance(p);
        ty->name2 = n->text;
        ty->name2_pos = n->pos;
        ty->text = strf("%s.%s", t->text, n->text);
    }
    return ty;
}

/* ---- expressions --------------------------------------------------------- */

typedef enum { EC_VALUE, EC_RETURN, EC_FAIL, EC_MODE } ECtx;

static Expr *parse_expr(Parser *p, ECtx ctx, const char *aux);

/* The path's text when it is only names (`http.parse`), else its first name
 * ... last name. Used for ${name} in call messages. */
char *path_name(const Expr *e) {
    Buf b = {0};
    buf_puts(&b, e->name);
    for (int k = 0; k < e->nsegs; k++) {
        if (e->segs[k].kind == SEG_FIELD) buf_printf(&b, ".%s", e->segs[k].name);
    }
    return buf_str(&b);
}

static char *last_name(const Expr *e) {
    char *n = e->name;
    for (int k = 0; k < e->nsegs; k++) {
        if (e->segs[k].kind == SEG_FIELD) n = e->segs[k].name;
    }
    return n;
}

/* The source text of tokens from..p->i, spaced as SPEC.md section 3 says:
 * a callee or assignment target as written. */
static char *written(Parser *p, int from) {
    Buf b = {0};
    buf_puts(&b, "");
    for (int k = from; k < p->i; k++) {
        if (k > from && !no_space_between(p->toks[k - 1].kind, p->toks[k].kind)) buf_putc(&b, ' ');
        buf_puts(&b, p->toks[k].text);
    }
    return buf_str(&b);
}

static Expr *parse_args(Parser *p, Expr *e);
static Expr *parse_value(Parser *p, ECtx ctx, const char *aux);

/* index = INT | IDENT [ args ]: a value, even when it is a name. */
static Expr *parse_index(Parser *p) {
    enter(p);
    Token *t = peek(p);
    Expr *e;
    if (t->kind == T_INT) {
        e = parse_value(p, EC_VALUE, NULL);
    } else {
        if (t->kind != T_IDENT) SYN0(t, "syntax.index");
        advance(p);
        e = new_expr(E_PATH, t->pos);
        e->name = t->text;
        e->text = t->text;
        e->segs = xalloc(sizeof(Seg));
        if (kind(p) == T_LPAREN) e = parse_args(p, e);
    }
    leave(p);
    return e;
}

/* place = IDENT { "." IDENT } place_rest ;
 * place_rest = { "at" index { "." IDENT } } [ "from" expr "to" expr ] ;
 * the IDENT is current. With names_only, only IDENT { "." IDENT }. */
static Expr *parse_path(Parser *p, bool names_only) {
    int from = p->i;
    Token *t = advance(p);
    Expr *e = new_expr(E_PATH, t->pos);
    e->name = t->text;
    Vec segs = {0};
    for (;;) {
        if (kind(p) == T_DOT) {
            advance(p);
            if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.after_dot");
            Token *n = advance(p);
            Seg *s = xalloc(sizeof *s);
            s->kind = SEG_FIELD;
            s->pos = n->pos;
            s->name = n->text;
            vec_push(&segs, s);
        } else if (kind(p) == T_AT && !names_only) {
            Seg *s = xalloc(sizeof *s);
            s->kind = SEG_INDEX;
            s->pos = advance(p)->pos;
            s->index = parse_index(p);
            vec_push(&segs, s);
        } else {
            break;
        }
    }
    if (kind(p) == T_FROM && !names_only) {
        Seg *s = xalloc(sizeof *s);
        s->kind = SEG_SLICE;
        s->pos = advance(p)->pos;
        s->index = parse_expr(p, EC_VALUE, NULL);
        if (kind(p) != T_TO) SYN0(peek(p), "syntax.slice_to");
        s->dotdot = advance(p)->pos;
        s->hi = parse_expr(p, EC_VALUE, NULL);
        vec_push(&segs, s);
    }
    e->nsegs = segs.len;
    e->segs = xalloc(sizeof(Seg) * (size_t)(segs.len + 1));
    for (int k = 0; k < segs.len; k++) e->segs[k] = *(Seg *)segs.items[k];
    e->text = written(p, from);
    return e;
}

static bool value_start(TokKind k);

/* args = "(" [ arg { "," arg } ] ")" ;
 * arg = IDENT ( ":" [ mode ] expr | name_tail ) | mode expr | value ;
 * e is the callee path, ( is current. An argument's label is NULL when it
 * isn't written. */
static Expr *parse_args(Parser *p, Expr *e) {
    e->kind = E_CALL;
    e->paren = advance(p)->pos;
    char *name = e->text; /* the callee as written */
    Vec args = {0};
    if (kind(p) == T_RPAREN) {
        e->close = advance(p)->pos;
    } else {
        for (;;) {
            Arg *a = xalloc(sizeof *a);
            if (kind(p) == T_IDENT && peek_n(p, 1)->kind == T_COLON) {
                Token *l = advance(p);
                advance(p);
                a->label = l->text;
                a->label_pos = l->pos;
            } else if (!value_start(kind(p)) && kind(p) != T_INOUT && kind(p) != T_SINK) {
                SYN1(peek(p), "syntax.argument", "name", name);
            }
            a->pos = peek(p)->pos;
            if (kind(p) == T_INOUT || kind(p) == T_SINK) {
                Token *m = advance(p);
                a->mode = m->kind == T_INOUT ? MODE_INOUT : MODE_SINK;
                a->expr = parse_expr(p, EC_MODE, m->text);
            } else {
                a->expr = parse_expr(p, EC_VALUE, NULL);
            }
            vec_push(&args, a);
            if (kind(p) == T_RPAREN) {
                e->close = advance(p)->pos;
                break;
            }
            if (kind(p) != T_COMMA) SYN1(peek(p), "syntax.call_after", "name", name);
            advance(p);
        }
    }
    e->nargs = args.len;
    e->args = xalloc(sizeof(Arg) * (size_t)(args.len + 1));
    for (int k = 0; k < args.len; k++) e->args[k] = *(Arg *)args.items[k];
    return e;
}

/* The tokens an expression can begin with. */
static bool value_start(TokKind k) {
    switch (k) {
    case T_IDENT: case T_INT: case T_FLOAT: case T_STRING: case T_TRUE: case T_FALSE: case T_NONE: case T_SOME:
    case T_CONVERT: case T_TRUNCATE: case T_BITCAST: case T_ARRAY:
        return true;
    default:
        return false;
    }
}

static _Noreturn void no_value(Parser *p, ECtx ctx, const char *aux) {
    Token *t = peek(p);
    if (ctx == EC_MODE) SYN1(t, "syntax.mode_value", "kw", aux);
    if (t->kind == T_LPAREN) SYN0(t, "syntax.value_paren");
    if (ctx == EC_RETURN) SYN0(t, "syntax.return");
    if (ctx == EC_FAIL) SYN0(t, "syntax.fail");
    SYN0(t, "syntax.value");
}

/* A value, one level deeper than what holds it. */
static Expr *parse_expr(Parser *p, ECtx ctx, const char *aux) {
    enter(p);
    Expr *e = parse_value(p, ctx, aux);
    leave(p);
    return e;
}

static Expr *parse_value(Parser *p, ECtx ctx, const char *aux) {
    Token *t = peek(p);
    Expr *e;
    switch (t->kind) {
    case T_INT:
        advance(p);
        e = new_expr(E_INT, t->pos);
        e->ival = int_value(t);
        e->text = t->text;
        return e;
    case T_FLOAT:
        advance(p);
        e = new_expr(E_FLOAT, t->pos);
        e->text = t->text;
        return e;
    case T_STRING:
        advance(p);
        e = new_expr(E_STR, t->pos);
        e->bytes = t->bytes;
        e->nbytes = t->nbytes;
        return e;
    case T_TRUE:
    case T_FALSE:
        advance(p);
        e = new_expr(E_BOOL, t->pos);
        e->bval = t->kind == T_TRUE;
        return e;
    case T_NONE:
        advance(p);
        return new_expr(E_NONE, t->pos);
    case T_SOME:
        advance(p);
        e = new_expr(E_SOME, t->pos);
        e->inner = parse_expr(p, EC_VALUE, NULL);
        return e;
    case T_CONVERT:
    case T_TRUNCATE:
    case T_BITCAST:
        advance(p);
        e = new_expr(E_CONV, t->pos);
        e->conv = t->kind == T_CONVERT ? CONV_AS : t->kind == T_TRUNCATE ? CONV_TRUNCATE : CONV_BITCAST;
        e->inner = parse_expr(p, EC_VALUE, NULL);
        if (kind(p) != T_TO) SYN1(peek(p), "syntax.convert_to", "kw", t->text);
        advance(p);
        e->conv_type = parse_type(p);
        return e;
    case T_ARRAY: {
        advance(p);
        e = new_expr(E_ARRAY, t->pos);
        if (kind(p) != T_LPAREN) SYN0(peek(p), "syntax.array_paren");
        advance(p);
        Vec elems = {0};
        for (;;) {
            vec_push(&elems, parse_expr(p, EC_VALUE, NULL));
            if (kind(p) == T_RPAREN) {
                e->close = advance(p)->pos;
                break;
            }
            if (kind(p) != T_COMMA) SYN0(peek(p), "syntax.array_after");
            advance(p);
        }
        e->elems = (Expr **)elems.items;
        e->nelems = elems.len;
        return e;
    }
    case T_IDENT:
        /* IDENT { "." IDENT } ( args | place_rest ) */
        e = parse_path(p, false);
        if (kind(p) == T_LPAREN && e->nsegs == 0) return parse_args(p, e);
        if (kind(p) == T_LPAREN) {
            bool names = true;
            for (int k = 0; k < e->nsegs; k++) names = names && e->segs[k].kind == SEG_FIELD;
            if (names) return parse_args(p, e);
        }
        return e;
    default:
        no_value(p, ctx, aux);
    }
}

/* ---- statements ---------------------------------------------------------- */

enum { TERM_ELSE = 1, TERM_WHEN = 2 };

static Stmt *parse_stmt(Parser *p, int depth);

static Stmt *new_stmt(StmtKind k, Pos pos) {
    Stmt *s = xalloc(sizeof *s);
    s->kind = k;
    s->pos = pos;
    return s;
}

static void expect_semicolon(Parser *p) {
    if (kind(p) != T_SEMI) SYN0(peek(p), "syntax.semicolon");
    advance(p);
}

/* { statement }, at depth, until `end` or one of `terms`. The block is the
 * `word` that opens on `line`. */
static Block *parse_body(Parser *p, int depth, const char *word, int line, int terms) {
    if (p->nopen == p->cap) {
        int cap = p->cap ? p->cap * 2 : 64;
        Open *open = xalloc(sizeof(Open) * (size_t)cap);
        for (int k = 0; k < p->nopen; k++) open[k] = p->open[k];
        p->open = open;
        p->cap = cap;
    }
    p->open[p->nopen].word = word;
    p->open[p->nopen++].line = line;
    Vec stmts = {0};
    for (;;) {
        Token *t = peek(p);
        TokKind k = t->kind;
        if (k == T_END) break;
        if ((terms & TERM_ELSE) && k == T_ELSE) break;
        if ((terms & TERM_WHEN) && (k == T_WHEN || k == T_ELSE)) break;
        const char *ln = strf("%d", line);
        switch (k) {
        case T_EOF: SYN2(t, "syntax.block_eof", "word", word, "line", ln);
        case T_FN: SYN2(t, "syntax.block_fn", "word", word, "line", ln);
        case T_STRUCT: case T_ENUM: case T_USE: case T_PUB: case T_TEST:
            SYN2(t, "syntax.block_item", "word", word, "line", ln);
        default: break;
        }
        vec_push(&stmts, parse_stmt(p, depth));
    }
    p->nopen--;
    Block *b = xalloc(sizeof *b);
    b->stmts = (Stmt **)stmts.items;
    b->n = stmts.len;
    b->close = peek(p)->pos;
    return b;
}

/* "end" WORD, closing the `word` that opened on `line`; end is current. */
static Pos parse_end(Parser *p, int depth, TokKind word_kind, const char *word, int line) {
    starter(p, depth);
    Pos pos = advance(p)->pos;
    if (kind(p) != word_kind) SYN2(peek(p), "syntax.end_word", "word", word, "line", strf("%d", line));
    advance(p);
    return pos;
}

/* else_clause = "else" [ "as" IDENT ] { statement } "end" "else" ; else is current */
static ElseClause *parse_else_clause(Parser *p, int depth) {
    ElseClause *ec = xalloc(sizeof *ec);
    ec->pos = advance(p)->pos;
    if (kind(p) == T_AS) {
        advance(p);
        if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.else_as");
        Token *b = advance(p);
        ec->has_binding = true;
        ec->binding = b->text;
        ec->binding_pos = b->pos;
    }
    ec->block = parse_body(p, depth + 1, "else", ec->pos.line, 0);
    ec->block->open = ec->pos;
    ec->block->close = parse_end(p, depth, T_ELSE, "else", ec->pos.line);
    return ec;
}

static Stmt *parse_decl(Parser *p, StmtKind k, int depth) {
    const char *kw = k == S_LET ? "let" : "mutable";
    Stmt *s = new_stmt(k, advance(p)->pos);
    if (kind(p) != T_IDENT) NSYN1(peek(p), "syntax.decl_name", "kw", kw);
    Token *name = advance(p);
    s->name = name->text;
    s->name_pos = name->pos;
    if (kind(p) != T_COLON) SYN2(peek(p), "syntax.decl_colon", "kw", kw, "name", name->text);
    advance(p);
    s->type = parse_type(p);
    if (kind(p) != T_ASSIGN)
        syntax(peek(p), "syntax.decl_equals", false, "kw", kw, "name", name->text, "type", s->type->text);
    advance(p);
    s->expr = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) == T_ELSE) {
        s->ec = parse_else_clause(p, depth);
    } else if (kind(p) == T_SEMI) {
        advance(p);
    } else {
        syntax(peek(p), "syntax.decl_end", false, "kw", kw, "name", name->text, "type", s->type->text);
    }
    return s;
}

/* if_stmt = "if" expr "then" { statement } [ "else" else_tail ] "end" "if" ;
 * else_tail = "if" expr "then" { statement } [ "else" else_tail ] | { statement } ;
 * `else` then `if` always continues the chain. */
static Stmt *parse_if(Parser *p, int depth) {
    Token *kw = advance(p);
    int line = kw->pos.line;
    Stmt *s = new_stmt(S_IF, kw->pos), *cur = s;
    int chain = 0; /* each `else if` is one level deeper (SPEC.md section 4.3) */
    for (;;) {
        cur->expr = parse_expr(p, EC_VALUE, NULL);
        if (kind(p) != T_THEN) SYN1(peek(p), "syntax.cond_then", "kw", cur == s ? "if" : "else if");
        advance(p);
        cur->then = parse_body(p, depth + 1, "if", line, TERM_ELSE);
        cur->then->open = cur->pos;
        if (kind(p) != T_ELSE || peek_n(p, 1)->kind != T_IF) break;
        starter(p, depth);
        enter(p);
        chain++;
        Stmt *next = new_stmt(S_IF, advance(p)->pos);
        advance(p);
        cur->elif = next;
        cur = next;
    }
    if (kind(p) == T_ELSE) {
        starter(p, depth);
        Pos at = advance(p)->pos;
        cur->els = parse_body(p, depth + 1, "if", line, 0);
        cur->els->open = at;
    }
    p->level -= chain;
    parse_end(p, depth, T_IF, "if", line);
    return s;
}

static Stmt *parse_while(Parser *p, int depth) {
    Token *kw = advance(p);
    Stmt *s = new_stmt(S_WHILE, kw->pos);
    s->expr = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) != T_DO) SYN0(peek(p), "syntax.cond_do");
    advance(p);
    s->then = parse_body(p, depth + 1, "while", kw->pos.line, 0);
    s->then->open = kw->pos;
    s->then->close = parse_end(p, depth, T_WHILE, "while", kw->pos.line);
    return s;
}

static Stmt *parse_for(Parser *p, int depth) {
    Token *kw = advance(p);
    Stmt *s = new_stmt(S_FOR, kw->pos);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.for_name");
    Token *n = advance(p);
    s->name = n->text;
    s->name_pos = n->pos;
    if (kind(p) != T_IN) SYN1(peek(p), "syntax.for_in", "name", n->text);
    advance(p);
    s->expr = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) != T_TO) SYN1(peek(p), "syntax.for_range", "name", n->text);
    advance(p);
    s->hi = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) != T_DO) SYN1(peek(p), "syntax.for_do", "name", n->text);
    advance(p);
    s->then = parse_body(p, depth + 1, "for", kw->pos.line, 0);
    s->then->open = kw->pos;
    s->then->close = parse_end(p, depth, T_FOR, "for", kw->pos.line);
    return s;
}

/* match_stmt = "match" expr arm { arm } [ "else" { statement } ] "end" "match" */
static Stmt *parse_match(Parser *p, int depth) {
    Token *kw = advance(p);
    int line = kw->pos.line;
    Stmt *s = new_stmt(S_MATCH, kw->pos);
    s->expr = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) != T_WHEN) SYN0(peek(p), "syntax.match_open");
    Vec arms = {0};
    while (kind(p) == T_WHEN) {
        starter(p, depth + 1);
        Arm *a = xalloc(sizeof *a);
        a->pos = advance(p)->pos;
        Vec vals = {0};
        for (;;) {
            vec_push(&vals, parse_expr(p, EC_VALUE, NULL));
            if (kind(p) == T_THEN) break;
            if (kind(p) != T_COMMA) SYN0(peek(p), "syntax.arm_after");
            advance(p);
        }
        advance(p);
        a->values = (Expr **)vals.items;
        a->nvalues = vals.len;
        a->block = parse_body(p, depth + 2, "match", line, TERM_WHEN);
        a->block->open = a->pos;
        vec_push(&arms, a);
    }
    if (kind(p) == T_ELSE) {
        starter(p, depth + 1);
        s->else_pos = advance(p)->pos;
        s->else_arm = parse_body(p, depth + 2, "match", line, 0);
        s->else_arm->open = s->else_pos;
    }
    s->close = parse_end(p, depth, T_MATCH, "match", line);
    s->narms = arms.len;
    s->arms = xalloc(sizeof(Arm) * (size_t)(arms.len + 1));
    for (int k = 0; k < arms.len; k++) s->arms[k] = *(Arm *)arms.items[k];
    return s;
}

static bool word_in(const char *word, const char *const *list) {
    for (; *list; list++) {
        if (strcmp(word, *list) == 0) return true;
    }
    return false;
}

extern bool is_builtin_name(const char *name);

/* MotL's keywords before they became whole words, and what they are now. */
static const char *old_keyword(const char *word) {
    static const char *const map[][2] = {
        {"fn", "function"}, {"pub", "public"}, {"const", "constant"}, {"enum", "choice"}, {"var", "mutable"},
    };
    for (size_t k = 0; k < sizeof map / sizeof map[0]; k++) {
        if (strcmp(map[k][0], word) == 0) return map[k][1];
    }
    return NULL;
}

static Stmt *parse_name_stmt(Parser *p, int depth) {
    static const char *const loops[] = {"loop", "until", "repeat", "foreach", NULL};
    static const char *const switches[] = {"switch", "case", "select", NULL};
    static const char *const elifs[] = {"elif", "elsif", "elseif", NULL};
    static const char *const consts[] = {"final", "static", "val", NULL};
    static const char *const types[] = {"int", "long", "short", "float", "double", "string", "char", "auto",
                                        "mut", "integer", "number", "boolean", NULL};
    Token *t = peek(p);
    if (old_keyword(t->text)) SYN2(t, "syntax.old_keyword", "name", t->text, "keyword", old_keyword(t->text));
    if (word_in(t->text, loops)) SYN1(t, "syntax.foreign_loop", "name", t->text);
    if (word_in(t->text, switches)) SYN1(t, "syntax.foreign_switch", "name", t->text);
    if (word_in(t->text, elifs)) SYN1(t, "syntax.foreign_elif", "name", t->text);
    Token *next = peek_n(p, 1);
    TokKind nk = next->kind;
    if (nk != T_LPAREN && nk != T_ASSIGN && nk != T_DOT && nk != T_AT) {
        if (word_in(t->text, consts)) SYN1(t, "syntax.foreign_const", "name", t->text);
        if (word_in(t->text, types)) SYN1(t, "syntax.foreign_type", "name", t->text);
        if (is_builtin_name(t->text)) {
            if (nk == T_ERROR) report(*next->err);
            SYN1(next, "syntax.after_builtin", "name", t->text);
        }
    }
    starter(p, depth);
    Expr *path = parse_path(p, true);
    if (kind(p) == T_ASSIGN) SYN1(peek(p), "syntax.old_assign", "name", last_name(path));
    if (kind(p) != T_LPAREN) SYN1(peek(p), "syntax.after_name", "name", last_name(path));
    Stmt *s = new_stmt(S_CALL, t->pos);
    s->expr = parse_args(p, path);
    if (kind(p) == T_ELSE) s->ec = parse_else_clause(p, depth);
    else if (kind(p) == T_SEMI) advance(p);
    else SYN1(peek(p), "syntax.call_end", "name", path->text);
    return s;
}

static Stmt *parse_set(Parser *p) {
    Stmt *s = new_stmt(S_ASSIGN, advance(p)->pos);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.set_target");
    s->target = parse_path(p, false);
    if (kind(p) != T_TO) SYN1(peek(p), "syntax.set_to", "name", s->target->text);
    s->eq_pos = advance(p)->pos;
    s->expr = parse_expr(p, EC_VALUE, NULL);
    expect_semicolon(p);
    return s;
}

static Stmt *parse_stmt_inner(Parser *p, int depth);

/* A statement, one level deeper than the statement whose block holds it. */
static Stmt *parse_stmt(Parser *p, int depth) {
    enter(p);
    Stmt *s = parse_stmt_inner(p, depth);
    leave(p);
    return s;
}

static Stmt *parse_stmt_inner(Parser *p, int depth) {
    Token *t = peek(p);
    Stmt *s;
    switch (t->kind) {
    case T_IDENT:
        return parse_name_stmt(p, depth);
    case T_CONST:
        SYN0(t, "syntax.local_const");
    case T_LET: case T_VAR: case T_SET: case T_IF: case T_WHILE: case T_FOR: case T_MATCH:
    case T_RETURN: case T_FAIL: case T_BREAK: case T_CONTINUE: case T_UNDERSCORE:
        break;
    default:
        SYN0(t, "syntax.statement");
    }
    starter(p, depth);
    switch (t->kind) {
    case T_LET:
        return parse_decl(p, S_LET, depth);
    case T_VAR:
        return parse_decl(p, S_VAR, depth);
    case T_SET:
        return parse_set(p);
    case T_IF:
        return parse_if(p, depth);
    case T_WHILE:
        return parse_while(p, depth);
    case T_FOR:
        return parse_for(p, depth);
    case T_MATCH:
        return parse_match(p, depth);
    case T_RETURN:
        s = new_stmt(S_RETURN, advance(p)->pos);
        if (kind(p) != T_SEMI) s->expr = parse_expr(p, EC_RETURN, NULL);
        expect_semicolon(p);
        return s;
    case T_FAIL:
        s = new_stmt(S_FAIL, advance(p)->pos);
        s->expr = parse_expr(p, EC_FAIL, NULL);
        expect_semicolon(p);
        return s;
    case T_BREAK:
    case T_CONTINUE:
        s = new_stmt(t->kind == T_BREAK ? S_BREAK : S_CONTINUE, advance(p)->pos);
        expect_semicolon(p);
        return s;
    default: /* T_UNDERSCORE */
        s = new_stmt(S_DISCARD, advance(p)->pos);
        if (kind(p) != T_ASSIGN) SYN0(peek(p), "syntax.discard_equals");
        advance(p);
        s->expr = parse_expr(p, EC_VALUE, NULL);
        expect_semicolon(p);
        return s;
    }
}

/* ---- items --------------------------------------------------------------- */

static Item *new_item(Parser *p, ItemKind k, bool pub) {
    Item *it = xalloc(sizeof *it);
    it->kind = k;
    it->pub = pub;
    it->mod = p->mod;
    return it;
}

static bool param_start(TokKind k) { return k == T_IDENT || k == T_INOUT || k == T_SINK; }

/* function = "function" IDENT [ "takes" param { "," param } ] [ "returns" type ] [ "fails" type ]
 *            { statement } "end" "function" */
static Item *parse_function(Parser *p, bool pub) {
    int line = advance(p)->pos.line; /* function */
    Item *f = new_item(p, IT_FN, pub);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.fn_name");
    Token *name = advance(p);
    f->name = name->text;
    f->pos = name->pos;
    if (kind(p) == T_LPAREN) SYN1(peek(p), "syntax.fn_paren", "name", name->text);
    Vec params = {0};
    if (kind(p) == T_TAKES) {
        advance(p);
        if (!param_start(kind(p))) NSYN0(peek(p), "syntax.param_first");
        for (;;) {
            Param *prm = xalloc(sizeof *prm);
            if (kind(p) == T_INOUT || kind(p) == T_SINK) {
                Token *m = advance(p);
                prm->mode = m->kind == T_INOUT ? MODE_INOUT : MODE_SINK;
                prm->mode_pos = m->pos;
                if (kind(p) != T_IDENT) NSYN1(peek(p), "syntax.param_mode", "kw", m->text);
            }
            Token *pn = advance(p);
            prm->name = pn->text;
            prm->pos = pn->pos;
            if (kind(p) != T_COLON) SYN1(peek(p), "syntax.param_colon", "name", pn->text);
            advance(p);
            prm->type = parse_type(p);
            vec_push(&params, prm);
            if (kind(p) != T_COMMA) break;
            advance(p);
            if (!param_start(kind(p))) NSYN0(peek(p), "syntax.param_next");
        }
    }
    f->nparams = params.len;
    f->params = xalloc(sizeof(Param) * (size_t)(params.len + 1));
    for (int k = 0; k < params.len; k++) f->params[k] = *(Param *)params.items[k];
    if (kind(p) == T_RETURNS) {
        advance(p);
        f->ret = parse_type(p);
    }
    if (kind(p) == T_FAILS) {
        advance(p);
        f->fails = parse_type(p);
    }
    f->body = parse_body(p, 1, "function", line, 0);
    f->body->close = parse_end(p, 0, T_FN, "function", line);
    return f;
}

/* struct_decl = "struct" IDENT field { field } "end" "struct" */
static Item *parse_struct(Parser *p, bool pub) {
    int line = advance(p)->pos.line;
    Item *s = new_item(p, IT_STRUCT, pub);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.struct_name");
    Token *name = advance(p);
    s->name = name->text;
    s->pos = name->pos;
    if (kind(p) != T_IDENT) NSYN1(peek(p), "syntax.field_first", "name", name->text);
    Vec fields = {0};
    for (;;) {
        starter(p, 1);
        Token *fn = advance(p);
        Field *f = xalloc(sizeof *f);
        f->name = fn->text;
        f->pos = fn->pos;
        if (kind(p) != T_COLON) SYN1(peek(p), "syntax.field_colon", "name", fn->text);
        advance(p);
        f->type = parse_type(p);
        vec_push(&fields, f);
        if (kind(p) == T_END) break;
        if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.field_next");
    }
    parse_end(p, 0, T_STRUCT, "struct", line);
    s->nfields = fields.len;
    s->fields = xalloc(sizeof(Field) * (size_t)(fields.len + 1));
    for (int k = 0; k < fields.len; k++) s->fields[k] = *(Field *)fields.items[k];
    return s;
}

/* choice_decl = "choice" IDENT IDENT { IDENT } "end" "choice" */
static Item *parse_enum(Parser *p, bool pub) {
    int line = advance(p)->pos.line;
    Item *e = new_item(p, IT_ENUM, pub);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.enum_name");
    Token *name = advance(p);
    e->name = name->text;
    e->pos = name->pos;
    if (kind(p) != T_IDENT) NSYN1(peek(p), "syntax.variant_first", "name", name->text);
    Vec names = {0}, poss = {0};
    for (;;) {
        starter(p, 1);
        Token *v = advance(p);
        vec_push(&names, v->text);
        Pos *vp = xalloc(sizeof *vp);
        *vp = v->pos;
        vec_push(&poss, vp);
        if (kind(p) == T_END) break;
        if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.variant_next");
    }
    parse_end(p, 0, T_ENUM, "choice", line);
    e->nvariants = names.len;
    e->variants = (char **)names.items;
    e->vpos = xalloc(sizeof(Pos) * (size_t)names.len);
    for (int k = 0; k < names.len; k++) e->vpos[k] = *(Pos *)poss.items[k];
    return e;
}

static Item *parse_const(Parser *p, bool pub) {
    advance(p);
    Item *c = new_item(p, IT_CONST, pub);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.const_name");
    Token *name = advance(p);
    c->name = name->text;
    c->pos = name->pos;
    if (kind(p) != T_COLON) SYN1(peek(p), "syntax.const_colon", "name", name->text);
    advance(p);
    c->ctype = parse_type(p);
    if (kind(p) != T_ASSIGN) SYN2(peek(p), "syntax.const_equals", "name", name->text, "type", c->ctype->text);
    advance(p);
    c->value = parse_expr(p, EC_VALUE, NULL);
    expect_semicolon(p);
    return c;
}

static Item *parse_test(Parser *p) {
    int line = advance(p)->pos.line;
    Item *t = new_item(p, IT_TEST, false);
    if (kind(p) != T_STRING) SYN0(peek(p), "syntax.test_name");
    Token *d = advance(p);
    t->desc = d->bytes;
    t->desc_len = d->nbytes;
    t->pos = d->pos;
    t->body = parse_body(p, 1, "test", line, 0);
    t->body->close = parse_end(p, 0, T_TEST, "test", line);
    return t;
}

static Use *parse_use(Parser *p) {
    starter(p, 0);
    Use *u = xalloc(sizeof *u);
    u->pos = advance(p)->pos;
    Vec parts = {0}, poss = {0};
    for (;;) {
        if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.use_name");
        Token *n = advance(p);
        vec_push(&parts, n->text);
        Pos *np = xalloc(sizeof *np);
        *np = n->pos;
        vec_push(&poss, np);
        if (kind(p) == T_SEMI) {
            advance(p);
            break;
        }
        if (kind(p) != T_DOT) SYN0(peek(p), "syntax.use_after");
        advance(p);
    }
    u->nparts = parts.len;
    u->parts = (char **)parts.items;
    u->part_pos = xalloc(sizeof(Pos) * (size_t)parts.len);
    Buf b = {0};
    for (int k = 0; k < parts.len; k++) {
        u->part_pos[k] = *(Pos *)poss.items[k];
        buf_printf(&b, "%s%s", k ? "." : "", u->parts[k]);
    }
    u->path = buf_str(&b);
    return u;
}

void parse_module(Module *m, Token *toks, int count) {
    Parser *p = xalloc(sizeof *p);
    p->toks = toks;
    p->count = count;
    p->mod = m;
    Vec uses = {0}, items = {0};
    while (kind(p) == T_USE) vec_push(&uses, parse_use(p));
    static const char *const foreign[] = {"def", "func", "fun", "proc", "sub", "int", "void", NULL};
    while (kind(p) != T_EOF) {
        Token *t = peek(p);
        bool pub = false;
        if (t->kind == T_PUB) {
            starter(p, 0);
            advance(p);
            pub = true;
            TokKind k = kind(p);
            if (k != T_FN && k != T_STRUCT && k != T_ENUM && k != T_CONST) SYN0(peek(p), "syntax.pub_item");
            t = peek(p);
        } else if (t->kind == T_FN || t->kind == T_STRUCT || t->kind == T_ENUM || t->kind == T_CONST ||
                   t->kind == T_TEST) {
            starter(p, 0);
        }
        switch (t->kind) {
        case T_FN: vec_push(&items, parse_function(p, pub)); break;
        case T_STRUCT: vec_push(&items, parse_struct(p, pub)); break;
        case T_ENUM: vec_push(&items, parse_enum(p, pub)); break;
        case T_CONST: vec_push(&items, parse_const(p, pub)); break;
        case T_TEST: vec_push(&items, parse_test(p)); break;
        case T_USE: SYN0(t, "syntax.program_use_late");
        case T_IDENT:
            if (old_keyword(t->text)) SYN2(t, "syntax.old_keyword", "name", t->text, "keyword", old_keyword(t->text));
            if (word_in(t->text, foreign)) SYN1(t, "syntax.program_foreign", "name", t->text);
            SYN0(t, "syntax.program");
        default:
            SYN0(t, "syntax.program");
        }
    }
    m->uses = (Use **)uses.items;
    m->nuses = uses.len;
    m->items = (Item **)items.items;
    m->nitems = items.len;
}
