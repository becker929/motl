/* The parser: SPEC.md section 4. Recursive descent. Each place where
 * parsing can fail reports its own MESSAGES.md entry (section 6), with the
 * token found. A lexing error is a T_ERROR token: it is reported when the
 * parser reaches it, so an earlier syntax error wins. */
#include "messages.h"

#include <string.h>

typedef struct {
    Token *toks;
    int count;
    int i;
    int *braces; /* lines of the open { of blocks (innermost last) */
    int depth;
    int cap;
    Module *mod;
} Parser;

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

static Token *advance(Parser *p) {
    Token *t = &p->toks[p->i];
    if (t->kind == T_ERROR) report(*t->err);
    if (t->kind != T_EOF) p->i++;
    return t;
}

/* ${found}, MESSAGES.md section 3 */
static const char *found(const Token *t) {
    if (t->kind == T_EOF) return "the end of the file";
    if (t->kind == T_STRING) return "a string";
    return ticked(t->text);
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

#define SYN0(t, key) syntax((t), (key), false, NULL, NULL, NULL, NULL, NULL, NULL)
#define SYN1(t, key, n1, v1) syntax((t), (key), false, (n1), (v1), NULL, NULL, NULL, NULL)
#define SYN2(t, key, n1, v1, n2, v2) syntax((t), (key), false, (n1), (v1), (n2), (v2), NULL, NULL)
#define NSYN0(t, key) syntax((t), (key), true, NULL, NULL, NULL, NULL, NULL, NULL)
#define NSYN1(t, key, n1, v1) syntax((t), (key), true, (n1), (v1), NULL, NULL, NULL, NULL)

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

static TypeExpr *parse_type(Parser *p) {
    Token *t = peek(p);
    TypeExpr *ty = xalloc(sizeof *ty);
    ty->pos = t->pos;
    if (t->kind == T_LBRACKET) {
        advance(p);
        if (kind(p) == T_RBRACKET) {
            advance(p);
            ty->kind = TX_SLICE;
            ty->elem = parse_type(p);
            ty->text = strf("[]%s", ty->elem->text);
            return ty;
        }
        if (kind(p) != T_INT) SYN0(peek(p), "syntax.array_size");
        Token *n = advance(p);
        ty->kind = TX_ARRAY;
        ty->size = int_value(n);
        ty->size_text = n->text;
        ty->size_pos = n->pos;
        if (kind(p) != T_RBRACKET) SYN0(peek(p), "syntax.array_close");
        advance(p);
        ty->elem = parse_type(p);
        ty->text = strf("[%s]%s", n->text, ty->elem->text);
        return ty;
    }
    if (t->kind == T_QUESTION) {
        advance(p);
        ty->kind = TX_OPT;
        ty->elem = parse_type(p);
        ty->text = strf("?%s", ty->elem->text);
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

typedef enum { EC_VALUE, EC_ARG, EC_RETURN, EC_FAIL, EC_MODE } ECtx;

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

/* path = IDENT { "." IDENT | "[" expr [ ".." expr ] "]" } ; the IDENT is current */
/* The source text of tokens from..p->i, with no spaces: a callee as written. */
static char *written(Parser *p, int from) {
    Buf b = {0};
    for (int k = from; k < p->i; k++) buf_puts(&b, p->toks[k].text);
    return buf_str(&b);
}

static Expr *parse_path(Parser *p) {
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
        } else if (kind(p) == T_LBRACKET) {
            Token *open = advance(p);
            Seg *s = xalloc(sizeof *s);
            s->kind = SEG_INDEX;
            s->pos = open->pos;
            s->index = parse_expr(p, EC_VALUE, NULL);
            if (kind(p) == T_DOTDOT) {
                s->dotdot = advance(p)->pos;
                s->kind = SEG_SLICE;
                s->hi = parse_expr(p, EC_VALUE, NULL);
                if (kind(p) != T_RBRACKET) SYN0(peek(p), "syntax.slice_close");
            } else if (kind(p) != T_RBRACKET) {
                SYN0(peek(p), "syntax.index_close");
            }
            advance(p);
            vec_push(&segs, s);
        } else {
            break;
        }
    }
    e->nsegs = segs.len;
    e->segs = xalloc(sizeof(Seg) * (size_t)(segs.len + 1));
    for (int k = 0; k < segs.len; k++) e->segs[k] = *(Seg *)segs.items[k];
    e->text = written(p, from);
    return e;
}

/* args = "(" [ arg { "," arg } ] ")" ; e is the callee path, ( is current */
static Expr *parse_args(Parser *p, Expr *e) {
    e->kind = E_CALL;
    e->paren = advance(p)->pos;
    char *name = e->text; /* the callee as written */
    Vec args = {0};
    if (kind(p) == T_RPAREN) {
        advance(p);
    } else {
        for (;;) {
            Arg *a = xalloc(sizeof *a);
            a->pos = peek(p)->pos;
            if (kind(p) == T_INOUT || kind(p) == T_SINK) {
                Token *m = advance(p);
                a->mode = m->kind == T_INOUT ? MODE_INOUT : MODE_SINK;
                a->expr = parse_expr(p, EC_MODE, m->text);
            } else {
                a->expr = parse_expr(p, EC_ARG, name);
            }
            vec_push(&args, a);
            if (kind(p) == T_RPAREN) {
                advance(p);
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

/* struct_body = "{" IDENT ":" expr { "," IDENT ":" expr } "}" */
static Expr *parse_struct_body(Parser *p, Expr *e) {
    e->kind = E_STRUCT;
    e->paren = advance(p)->pos; /* { */
    Vec fields = {0};
    for (;;) {
        Token *n = advance(p); /* IDENT, checked by the caller or below */
        FieldInit *f = xalloc(sizeof *f);
        f->name = n->text;
        f->pos = n->pos;
        if (kind(p) != T_COLON) SYN1(peek(p), "syntax.struct_colon", "name", n->text);
        advance(p);
        f->value = parse_expr(p, EC_VALUE, NULL);
        vec_push(&fields, f);
        if (kind(p) == T_RBRACE) {
            e->close = advance(p)->pos;
            break;
        }
        if (kind(p) != T_COMMA) SYN1(peek(p), "syntax.struct_after", "name", n->text);
        advance(p);
        if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.struct_field");
    }
    e->nfields = fields.len;
    e->fields = xalloc(sizeof(FieldInit) * (size_t)(fields.len + 1));
    for (int k = 0; k < fields.len; k++) e->fields[k] = *(FieldInit *)fields.items[k];
    return e;
}

static _Noreturn void no_value(Parser *p, ECtx ctx, const char *aux) {
    Token *t = peek(p);
    if (ctx == EC_MODE) SYN1(t, "syntax.mode_value", "kw", aux);
    if (t->kind == T_LPAREN) SYN0(t, "syntax.value_paren");
    if (ctx == EC_ARG) SYN1(t, "syntax.argument", "name", aux);
    if (ctx == EC_RETURN) SYN0(t, "syntax.return");
    if (ctx == EC_FAIL) SYN0(t, "syntax.fail");
    SYN0(t, "syntax.value");
}

static Expr *parse_expr(Parser *p, ECtx ctx, const char *aux) {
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
        if (kind(p) != T_LPAREN) SYN0(peek(p), "syntax.some_paren");
        advance(p);
        e->inner = parse_expr(p, EC_VALUE, NULL);
        if (kind(p) != T_RPAREN) SYN0(peek(p), "syntax.close_paren");
        advance(p);
        return e;
    case T_AS:
    case T_TRUNCATE:
    case T_BITCAST:
        advance(p);
        e = new_expr(E_CONV, t->pos);
        e->conv = t->kind == T_AS ? CONV_AS : t->kind == T_TRUNCATE ? CONV_TRUNCATE : CONV_BITCAST;
        if (kind(p) != T_LPAREN) SYN1(peek(p), "syntax.convert_paren", "kw", t->text);
        advance(p);
        e->conv_type = parse_type(p);
        if (kind(p) != T_COMMA) SYN1(peek(p), "syntax.convert_comma", "kw", t->text);
        advance(p);
        e->inner = parse_expr(p, EC_VALUE, NULL);
        if (kind(p) != T_RPAREN) SYN1(peek(p), "syntax.convert_close", "kw", t->text);
        advance(p);
        return e;
    case T_LBRACKET: {
        advance(p);
        e = new_expr(E_ARRAY, t->pos);
        Vec elems = {0};
        for (;;) {
            vec_push(&elems, parse_expr(p, EC_VALUE, NULL));
            if (kind(p) == T_RBRACKET) {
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
        e = parse_path(p);
        if (kind(p) == T_LPAREN) return parse_args(p, e);
        if (kind(p) == T_LBRACE && peek_n(p, 1)->kind == T_IDENT && peek_n(p, 2)->kind == T_COLON)
            return parse_struct_body(p, e);
        return e;
    default:
        no_value(p, ctx, aux);
    }
}

/* ---- statements ---------------------------------------------------------- */

static Block *parse_block(Parser *p);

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

/* else_clause = "else" [ IDENT | "_" ] block ; else is current */
static ElseClause *parse_else_clause(Parser *p) {
    ElseClause *ec = xalloc(sizeof *ec);
    ec->pos = advance(p)->pos;
    if (kind(p) == T_IDENT || kind(p) == T_UNDERSCORE) {
        Token *b = advance(p);
        ec->has_binding = true;
        ec->binding = b->kind == T_IDENT ? b->text : NULL;
        ec->binding_pos = b->pos;
        if (kind(p) != T_LBRACE) SYN1(peek(p), "syntax.else_block", "name", b->text);
    } else if (kind(p) != T_LBRACE) {
        SYN0(peek(p), "syntax.else_clause");
    }
    ec->block = parse_block(p);
    return ec;
}

static Stmt *parse_decl(Parser *p, StmtKind k) {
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
        s->ec = parse_else_clause(p);
    } else if (kind(p) == T_SEMI) {
        advance(p);
    } else {
        syntax(peek(p), "syntax.decl_end", false, "kw", kw, "name", name->text, "type", s->type->text);
    }
    return s;
}

static void cond_block(Parser *p, Stmt *s, const char *kw) {
    s->expr = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) != T_LBRACE) SYN1(peek(p), "syntax.cond_block", "kw", kw);
    s->then = parse_block(p);
}

static Stmt *parse_if(Parser *p) {
    Stmt *s = new_stmt(S_IF, advance(p)->pos);
    cond_block(p, s, "if");
    if (kind(p) == T_ELSE) {
        advance(p);
        if (kind(p) == T_IF) s->elif = parse_if(p);
        else if (kind(p) == T_LBRACE) s->els = parse_block(p);
        else SYN0(peek(p), "syntax.else");
    }
    return s;
}

static Stmt *parse_for(Parser *p) {
    Stmt *s = new_stmt(S_FOR, advance(p)->pos);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.for_name");
    Token *n = advance(p);
    s->name = n->text;
    s->name_pos = n->pos;
    if (kind(p) != T_IN) SYN1(peek(p), "syntax.for_in", "name", n->text);
    advance(p);
    s->expr = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) != T_DOTDOT) SYN1(peek(p), "syntax.for_range", "name", n->text);
    advance(p);
    s->hi = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) != T_LBRACE) SYN1(peek(p), "syntax.for_block", "name", n->text);
    s->then = parse_block(p);
    return s;
}

static Stmt *parse_match(Parser *p) {
    Stmt *s = new_stmt(S_MATCH, advance(p)->pos);
    s->expr = parse_expr(p, EC_VALUE, NULL);
    if (kind(p) != T_LBRACE) SYN0(peek(p), "syntax.match_open");
    advance(p);
    Vec arms = {0};
    for (;;) {
        TokKind k = kind(p);
        if (k == T_WHEN) {
            Arm *a = xalloc(sizeof *a);
            a->pos = advance(p)->pos;
            Vec vals = {0};
            for (;;) {
                vec_push(&vals, parse_expr(p, EC_VALUE, NULL));
                if (kind(p) == T_LBRACE) break;
                if (kind(p) != T_COMMA) SYN0(peek(p), "syntax.arm_after");
                advance(p);
            }
            a->values = (Expr **)vals.items;
            a->nvalues = vals.len;
            a->block = parse_block(p);
            vec_push(&arms, a);
            continue;
        }
        if (arms.len > 0 && k == T_ELSE) {
            s->else_pos = advance(p)->pos;
            if (kind(p) != T_LBRACE) SYN0(peek(p), "syntax.match_else");
            s->else_arm = parse_block(p);
            if (kind(p) != T_RBRACE) SYN0(peek(p), "syntax.match_end");
            s->close = advance(p)->pos;
            break;
        }
        if (arms.len > 0 && k == T_RBRACE) {
            s->close = advance(p)->pos;
            break;
        }
        SYN0(peek(p), "syntax.match_arm");
    }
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

static Stmt *parse_name_stmt(Parser *p) {
    static const char *const loops[] = {"loop", "do", "until", "repeat", "foreach", NULL};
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
    if (next->kind != T_LPAREN && next->kind != T_ASSIGN) {
        if (word_in(t->text, consts)) SYN1(t, "syntax.foreign_const", "name", t->text);
        if (word_in(t->text, types)) SYN1(t, "syntax.foreign_type", "name", t->text);
        if (next->kind != T_DOT && next->kind != T_LBRACKET && is_builtin_name(t->text)) {
            if (next->kind == T_ERROR) report(*next->err);
            SYN1(next, "syntax.after_builtin", "name", t->text);
        }
    }
    Expr *path = parse_path(p);
    Stmt *s;
    if (kind(p) == T_ASSIGN) {
        s = new_stmt(S_ASSIGN, t->pos);
        s->target = path;
        s->eq_pos = advance(p)->pos;
        s->expr = parse_expr(p, EC_VALUE, NULL);
        expect_semicolon(p);
        return s;
    }
    if (kind(p) == T_LPAREN) {
        s = new_stmt(S_CALL, t->pos);
        s->expr = parse_args(p, path);
        if (kind(p) == T_ELSE) s->ec = parse_else_clause(p);
        else if (kind(p) == T_SEMI) advance(p);
        else SYN1(peek(p), "syntax.call_end", "name", path->text);
        return s;
    }
    SYN1(peek(p), "syntax.after_name", "name", last_name(path));
}

static Stmt *parse_stmt(Parser *p) {
    Token *t = peek(p);
    Stmt *s;
    switch (t->kind) {
    case T_LET:
        return parse_decl(p, S_LET);
    case T_VAR:
        return parse_decl(p, S_VAR);
    case T_IF:
        return parse_if(p);
    case T_WHILE:
        s = new_stmt(S_WHILE, advance(p)->pos);
        cond_block(p, s, "while");
        return s;
    case T_FOR:
        return parse_for(p);
    case T_MATCH:
        return parse_match(p);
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
    case T_UNDERSCORE:
        s = new_stmt(S_DISCARD, advance(p)->pos);
        if (kind(p) != T_ASSIGN) SYN0(peek(p), "syntax.discard_equals");
        advance(p);
        s->expr = parse_expr(p, EC_VALUE, NULL);
        expect_semicolon(p);
        return s;
    case T_IDENT:
        return parse_name_stmt(p);
    case T_CONST:
        SYN0(t, "syntax.local_const");
    default:
        SYN0(t, "syntax.statement");
    }
}

/* block = "{" { statement } "}" ; { is current */
static Block *parse_block(Parser *p) {
    Token *open = advance(p);
    if (p->depth == p->cap) {
        int cap = p->cap ? p->cap * 2 : 64;
        int *braces = xalloc(sizeof(int) * (size_t)cap);
        for (int k = 0; k < p->depth; k++) braces[k] = p->braces[k];
        p->braces = braces;
        p->cap = cap;
    }
    p->braces[p->depth++] = open->pos.line;
    Vec stmts = {0};
    for (;;) {
        Token *t = peek(p);
        if (t->kind == T_RBRACE) break;
        const char *line = strf("%d", p->braces[p->depth - 1]);
        switch (t->kind) {
        case T_EOF: SYN1(t, "syntax.block_eof", "line", line);
        case T_FN: SYN1(t, "syntax.block_fn", "line", line);
        case T_STRUCT: case T_ENUM: case T_USE: case T_PUB: case T_TEST:
            SYN1(t, "syntax.block_item", "line", line);
        default: break;
        }
        vec_push(&stmts, parse_stmt(p));
    }
    Block *b = xalloc(sizeof *b);
    b->open = open->pos;
    b->close = advance(p)->pos;
    p->depth--;
    b->stmts = (Stmt **)stmts.items;
    b->n = stmts.len;
    return b;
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

static Item *parse_function(Parser *p, bool pub) {
    advance(p); /* fn */
    Item *f = new_item(p, IT_FN, pub);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.fn_name");
    Token *name = advance(p);
    f->name = name->text;
    f->pos = name->pos;
    if (kind(p) != T_LPAREN) SYN1(peek(p), "syntax.fn_paren", "name", name->text);
    advance(p);
    Vec params = {0};
    if (kind(p) == T_RPAREN) {
        advance(p);
    } else {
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
            if (kind(p) == T_RPAREN) {
                advance(p);
                break;
            }
            if (kind(p) != T_COMMA) SYN1(peek(p), "syntax.param_after", "name", pn->text);
            advance(p);
            if (!param_start(kind(p))) NSYN0(peek(p), "syntax.param_next");
        }
    }
    f->nparams = params.len;
    f->params = xalloc(sizeof(Param) * (size_t)(params.len + 1));
    for (int k = 0; k < params.len; k++) f->params[k] = *(Param *)params.items[k];
    if (kind(p) == T_COLON) {
        advance(p);
        f->ret = parse_type(p);
        if (kind(p) != T_LBRACE && kind(p) != T_FAILS) SYN1(peek(p), "syntax.fn_body_after_type", "name", name->text);
    }
    if (kind(p) == T_FAILS) {
        advance(p);
        f->fails = parse_type(p);
        if (kind(p) != T_LBRACE) SYN1(peek(p), "syntax.fn_body_after_fails", "name", name->text);
    }
    if (kind(p) != T_LBRACE) SYN1(peek(p), "syntax.fn_body", "name", name->text);
    f->body = parse_block(p);
    return f;
}

static Item *parse_struct(Parser *p, bool pub) {
    advance(p);
    Item *s = new_item(p, IT_STRUCT, pub);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.struct_name");
    Token *name = advance(p);
    s->name = name->text;
    s->pos = name->pos;
    if (kind(p) != T_LBRACE) SYN1(peek(p), "syntax.struct_open", "name", name->text);
    advance(p);
    Vec fields = {0};
    for (;;) {
        if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.field_name");
        Token *fn = advance(p);
        Field *f = xalloc(sizeof *f);
        f->name = fn->text;
        f->pos = fn->pos;
        if (kind(p) != T_COLON) SYN1(peek(p), "syntax.field_colon", "name", fn->text);
        advance(p);
        f->type = parse_type(p);
        vec_push(&fields, f);
        if (kind(p) == T_RBRACE) {
            advance(p);
            break;
        }
        if (kind(p) != T_COMMA) SYN1(peek(p), "syntax.field_after", "name", fn->text);
        advance(p);
    }
    s->nfields = fields.len;
    s->fields = xalloc(sizeof(Field) * (size_t)(fields.len + 1));
    for (int k = 0; k < fields.len; k++) s->fields[k] = *(Field *)fields.items[k];
    return s;
}

static Item *parse_enum(Parser *p, bool pub) {
    advance(p);
    Item *e = new_item(p, IT_ENUM, pub);
    if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.enum_name");
    Token *name = advance(p);
    e->name = name->text;
    e->pos = name->pos;
    if (kind(p) != T_LBRACE) SYN1(peek(p), "syntax.enum_open", "name", name->text);
    advance(p);
    Vec names = {0}, poss = {0};
    for (;;) {
        if (kind(p) != T_IDENT) NSYN0(peek(p), "syntax.variant_name");
        Token *v = advance(p);
        vec_push(&names, v->text);
        Pos *vp = xalloc(sizeof *vp);
        *vp = v->pos;
        vec_push(&poss, vp);
        if (kind(p) == T_RBRACE) {
            advance(p);
            break;
        }
        if (kind(p) != T_COMMA) SYN1(peek(p), "syntax.variant_after", "name", v->text);
        advance(p);
    }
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
    advance(p);
    Item *t = new_item(p, IT_TEST, false);
    if (kind(p) != T_STRING) SYN0(peek(p), "syntax.test_name");
    Token *d = advance(p);
    t->desc = d->bytes;
    t->desc_len = d->nbytes;
    t->pos = d->pos;
    if (kind(p) != T_LBRACE) SYN0(peek(p), "syntax.test_body");
    t->body = parse_block(p);
    return t;
}

static Use *parse_use(Parser *p) {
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
            advance(p);
            pub = true;
            TokKind k = kind(p);
            if (k != T_FN && k != T_STRUCT && k != T_ENUM && k != T_CONST) SYN0(peek(p), "syntax.pub_item");
            t = peek(p);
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
