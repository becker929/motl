/* The parser: SPEC.md section 4. Recursive descent. Each place where
 * parsing can fail reports its own MESSAGES.md entry (section 6), with the
 * token found; block errors also name the line of the innermost open {. */
#include "messages.h"

#include <string.h>

typedef struct {
    Token *toks;
    int count;
    int i;
    int *braces; /* lines of the open { (innermost last) */
    int depth;
    int cap;
} Parser;

static Token *peek(Parser *p) { return &p->toks[p->i]; }
static Token *peek2(Parser *p) { return &p->toks[p->i + 1 < p->count ? p->i + 1 : p->i]; }

static Token *advance(Parser *p) {
    Token *t = &p->toks[p->i];
    if (t->kind != T_EOF) p->i++;
    return t;
}

static bool is_keyword(TokKind k) { return k >= T_FN && k <= T_FALSE; }

/* ${found}, MESSAGES.md section 3 */
static const char *found(const Token *t) {
    if (t->kind == T_EOF) return "the end of the file";
    if (t->kind == T_STRING) return "a string";
    return ticked(t->text);
}

/* A syntax_error with template `key`; ${found} is filled in, plus up to three
 * more name/value pairs (unused ones NULL). With name_rule (the entries
 * marked "(name)"), a keyword found gets the keyword help line instead. */
static _Noreturn void syntax(const Token *t, const char *key, bool name_rule, const char *n1, const char *v1,
                             const char *n2, const char *v2, const char *n3, const char *v3) {
    const char *f = found(t);
    Diag d = diag("syntax_error", t->pos, key, "found", f, n1, v1, n2, v2, n3, v3, NULL);
    if (name_rule && is_keyword(t->kind)) d.help = fill(KEYWORD_NAME_HELP, "found", f, NULL);
    report(d);
}

#define SYNTAX0(t, key) syntax((t), (key), false, NULL, NULL, NULL, NULL, NULL, NULL)
#define SYNTAX1(t, key, n1, v1) syntax((t), (key), false, (n1), (v1), NULL, NULL, NULL, NULL)
#define NAME_SYNTAX0(t, key) syntax((t), (key), true, NULL, NULL, NULL, NULL, NULL, NULL)
#define NAME_SYNTAX1(t, key, n1, v1) syntax((t), (key), true, (n1), (v1), NULL, NULL, NULL, NULL)

/* INT token value; literal_overflow above 2^63 - 1. */
static int64_t int_value(const Token *t) {
    const char *s = t->text;
    unsigned base = 10;
    if (s[0] == '0' && (s[1] == 'x' || s[1] == 'o' || s[1] == 'b')) {
        base = s[1] == 'x' ? 16 : s[1] == 'o' ? 8 : 2;
        s += 2;
    }
    const uint64_t max = INT64_MAX;
    uint64_t v = 0;
    for (; *s; s++) {
        unsigned d = *s >= 'a' ? (unsigned)(*s - 'a' + 10) : (unsigned)(*s - '0');
        if (v > (max - d) / base) fail("literal_overflow", t->pos, "literal_overflow", "text", t->text, NULL);
        v = v * base + d;
    }
    return (int64_t)v;
}

static Expr *new_expr(ExprKind kind, Pos pos) {
    Expr *e = xalloc(sizeof *e);
    e->kind = kind;
    e->pos = pos;
    e->builtin = -1;
    return e;
}

/* Where a value is being parsed: callee is the call it is an argument of,
 * or NULL for any other place (after =, a condition, after return). */
static Expr *parse_expr(Parser *p, const char *callee);

/* call = IDENT "(" [ expr { "," expr } ] ")" ; the IDENT is consumed and
 * the current token is ( */
static Expr *parse_call_rest(Parser *p, const Token *name) {
    Expr *e = new_expr(E_CALL, name->pos);
    e->name = name->text;
    advance(p);
    Vec args = {0};
    if (peek(p)->kind == T_RPAREN) {
        advance(p);
    } else {
        vec_push(&args, parse_expr(p, name->text));
        for (;;) {
            if (peek(p)->kind == T_RPAREN) {
                advance(p);
                break;
            }
            if (peek(p)->kind != T_COMMA) SYNTAX1(peek(p), "syntax.call_after", "name", name->text);
            advance(p);
            vec_push(&args, parse_expr(p, name->text));
        }
    }
    e->args = (Expr **)args.items;
    e->nargs = args.len;
    return e;
}

/* expr = INT | STRING | "true" | "false" | IDENT | call */
static Expr *parse_expr(Parser *p, const char *callee) {
    Token *t = peek(p);
    Expr *e;
    switch (t->kind) {
    case T_INT:
        advance(p);
        e = new_expr(E_INT, t->pos);
        e->ival = int_value(t);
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
    case T_IDENT:
        advance(p);
        if (peek(p)->kind == T_LPAREN) return parse_call_rest(p, t);
        e = new_expr(E_NAME, t->pos);
        e->name = t->text;
        return e;
    case T_FLOAT:
        SYNTAX0(t, "syntax.value_float");
    case T_LPAREN:
        SYNTAX0(t, "syntax.value_paren");
    default:
        if (callee) SYNTAX1(t, "syntax.argument", "name", callee);
        SYNTAX0(t, "syntax.value");
    }
}

static Block *parse_block(Parser *p);

static Stmt *new_stmt(StmtKind kind, Pos pos) {
    Stmt *s = xalloc(sizeof *s);
    s->kind = kind;
    s->pos = pos;
    return s;
}

static void expect_semicolon(Parser *p) {
    if (peek(p)->kind != T_SEMI) SYNTAX0(peek(p), "syntax.semicolon");
    advance(p);
}

/* type = IDENT */
static Token *expect_type(Parser *p) {
    if (peek(p)->kind != T_IDENT) SYNTAX0(peek(p), "syntax.type");
    return advance(p);
}

/* let_stmt / var_stmt = ("let" | "var") IDENT ":" type "=" expr ";" */
static Stmt *parse_decl(Parser *p, StmtKind kind) {
    const char *kw = kind == S_LET ? "let" : "var";
    Stmt *s = new_stmt(kind, advance(p)->pos);
    if (peek(p)->kind != T_IDENT) NAME_SYNTAX1(peek(p), "syntax.decl_name", "kw", kw);
    Token *name = advance(p);
    s->name = name->text;
    s->name_pos = name->pos;
    if (peek(p)->kind != T_COLON)
        syntax(peek(p), "syntax.decl_colon", false, "kw", kw, "name", name->text, NULL, NULL);
    advance(p);
    Token *type = expect_type(p);
    s->type_name = type->text;
    s->type_pos = type->pos;
    if (peek(p)->kind != T_ASSIGN)
        syntax(peek(p), "syntax.decl_equals", false, "kw", kw, "name", name->text, "type", type->text);
    advance(p);
    s->expr = parse_expr(p, NULL);
    expect_semicolon(p);
    return s;
}

/* "if" expr block / "while" expr block: the condition and its block */
static void parse_cond_block(Parser *p, Stmt *s, const char *kw) {
    s->expr = parse_expr(p, NULL);
    if (peek(p)->kind != T_LBRACE) SYNTAX1(peek(p), "syntax.cond_block", "kw", kw);
    s->then = parse_block(p);
}

/* if_stmt = "if" expr block [ "else" ( block | if_stmt ) ] */
static Stmt *parse_if(Parser *p) {
    Stmt *s = new_stmt(S_IF, advance(p)->pos);
    parse_cond_block(p, s, "if");
    if (peek(p)->kind == T_ELSE) {
        advance(p);
        if (peek(p)->kind == T_IF) {
            Block *b = xalloc(sizeof *b);
            b->stmts = xalloc(sizeof(Stmt *));
            b->stmts[0] = parse_if(p);
            b->n = 1;
            s->els = b;
        } else if (peek(p)->kind == T_LBRACE) {
            s->els = parse_block(p);
        } else {
            SYNTAX0(peek(p), "syntax.else");
        }
    }
    return s;
}

static bool word_in(const char *word, const char *const *list) {
    for (; *list; list++) {
        if (strcmp(word, *list) == 0) return true;
    }
    return false;
}

/* Words from other languages' loops, switches and elifs: a statement
 * starting with one is an error whatever follows, reported at the word. */
static const char *foreign_statement_key(const char *name) {
    static const char *const loops[] = {"for", "loop", "do", "until", "repeat", "foreach", NULL};
    static const char *const switches[] = {"switch", "match", "case", "select", NULL};
    static const char *const elifs[] = {"elif", "elsif", "elseif", NULL};
    if (word_in(name, loops)) return "syntax.foreign_loop";
    if (word_in(name, switches)) return "syntax.foreign_switch";
    if (word_in(name, elifs)) return "syntax.foreign_elif";
    return NULL;
}

/* A statement starts with IDENT name and the next token is neither ( nor =.
 * Returns the entry, and whether it is reported at the name itself. */
static const char *after_name_key(const char *name, bool *at_name) {
    static const char *const consts[] = {"const", "final", "static", "val", NULL};
    static const char *const types[] = {"int", "long", "short", "float", "double", "string", "char", "auto",
                                        "mut", "integer", "number", "boolean", NULL};
    *at_name = true;
    if (word_in(name, consts)) return "syntax.foreign_const";
    if (word_in(name, types)) return "syntax.foreign_type";
    *at_name = false;
    for (int k = 0; k < NBUILTINS; k++) {
        if (strcmp(BUILTINS[k].name, name) == 0) return "syntax.after_builtin";
    }
    return "syntax.after_name";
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
        parse_cond_block(p, s, "while");
        return s;
    case T_RETURN:
        s = new_stmt(S_RETURN, advance(p)->pos);
        switch (peek(p)->kind) {
        case T_SEMI: break;
        case T_INT: case T_STRING: case T_TRUE: case T_FALSE: case T_IDENT: case T_FLOAT: case T_LPAREN:
            s->expr = parse_expr(p, NULL);
            break;
        default:
            SYNTAX0(peek(p), "syntax.return");
        }
        expect_semicolon(p);
        return s;
    case T_UNDERSCORE:
        s = new_stmt(S_DISCARD, advance(p)->pos);
        if (peek(p)->kind != T_ASSIGN) SYNTAX0(peek(p), "syntax.discard_equals");
        advance(p);
        s->expr = parse_expr(p, NULL);
        expect_semicolon(p);
        return s;
    case T_IDENT: {
        const char *foreign = foreign_statement_key(t->text);
        if (foreign) SYNTAX1(t, foreign, "name", t->text);
        if (peek2(p)->kind == T_ASSIGN) {
            s = new_stmt(S_ASSIGN, t->pos);
            advance(p);
            advance(p);
            s->name = t->text;
            s->name_pos = t->pos;
            s->expr = parse_expr(p, NULL);
        } else if (peek2(p)->kind == T_LPAREN) {
            s = new_stmt(S_CALL, t->pos);
            advance(p);
            s->expr = parse_call_rest(p, t);
        } else {
            advance(p);
            bool at_name;
            const char *key = after_name_key(t->text, &at_name);
            if (at_name) SYNTAX1(t, key, "name", t->text);
            SYNTAX1(peek(p), key, "name", t->text);
        }
        expect_semicolon(p);
        return s;
    }
    default:
        SYNTAX0(t, "syntax.statement");
    }
}

/* block = "{" { statement } "}" ; the current token is { */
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
        const char *line = strf("%d", p->braces[p->depth - 1]);
        if (t->kind == T_RBRACE) break;
        if (t->kind == T_EOF) SYNTAX1(t, "syntax.block_eof", "line", line);
        if (t->kind == T_FN) SYNTAX1(t, "syntax.block_fn", "line", line);
        vec_push(&stmts, parse_stmt(p));
    }
    advance(p);
    p->depth--;
    Block *b = xalloc(sizeof *b);
    b->stmts = (Stmt **)stmts.items;
    b->n = stmts.len;
    return b;
}

/* param = IDENT ":" type ; the current token is the IDENT */
static Param *parse_param(Parser *p) {
    Param *prm = xalloc(sizeof *prm);
    Token *pn = advance(p);
    prm->name = pn->text;
    prm->pos = pn->pos;
    if (peek(p)->kind != T_COLON) SYNTAX1(peek(p), "syntax.param_colon", "name", pn->text);
    advance(p);
    Token *pt = expect_type(p);
    prm->type_name = pt->text;
    prm->type_pos = pt->pos;
    return prm;
}

/* function = "fn" IDENT "(" [ param { "," param } ] ")" [ ":" type ] block */
static Func *parse_function(Parser *p) {
    advance(p); /* fn */
    Func *f = xalloc(sizeof *f);
    if (peek(p)->kind != T_IDENT) NAME_SYNTAX0(peek(p), "syntax.fn_name");
    Token *name = advance(p);
    f->name = name->text;
    f->pos = name->pos;
    if (peek(p)->kind != T_LPAREN) SYNTAX1(peek(p), "syntax.fn_paren", "name", name->text);
    advance(p);
    Vec params = {0};
    if (peek(p)->kind == T_RPAREN) {
        advance(p);
    } else {
        if (peek(p)->kind != T_IDENT) NAME_SYNTAX0(peek(p), "syntax.param_first");
        for (;;) {
            Param *prm = parse_param(p);
            vec_push(&params, prm);
            if (peek(p)->kind == T_RPAREN) {
                advance(p);
                break;
            }
            if (peek(p)->kind != T_COMMA) SYNTAX1(peek(p), "syntax.param_after", "name", prm->name);
            advance(p);
            if (peek(p)->kind != T_IDENT) NAME_SYNTAX0(peek(p), "syntax.param_next");
        }
    }
    f->nparams = params.len;
    f->params = xalloc(sizeof(Param) * (size_t)(params.len ? params.len : 1));
    for (int k = 0; k < params.len; k++) f->params[k] = *(Param *)params.items[k];
    if (peek(p)->kind == T_COLON) {
        advance(p);
        Token *rt = expect_type(p);
        f->ret_name = rt->text;
        f->ret_pos = rt->pos;
        if (peek(p)->kind != T_LBRACE) SYNTAX1(peek(p), "syntax.fn_body_after_type", "name", name->text);
    } else if (peek(p)->kind != T_LBRACE) {
        SYNTAX1(peek(p), "syntax.fn_body", "name", name->text);
    }
    f->body = parse_block(p);
    f->close = p->toks[p->i - 1].pos;
    return f;
}

Program *parse(Token *toks, int count) {
    Parser *p = xalloc(sizeof *p);
    p->toks = toks;
    p->count = count;
    Vec funcs = {0};
    while (peek(p)->kind != T_EOF) {
        Token *t = peek(p);
        static const char *const foreign[] = {"def", "func", "function", "fun", "proc", "sub", "int", "void", NULL};
        if (t->kind == T_IDENT && word_in(t->text, foreign)) SYNTAX1(t, "syntax.program_foreign", "name", t->text);
        if (t->kind != T_FN) SYNTAX0(t, "syntax.program");
        vec_push(&funcs, parse_function(p));
    }
    Program *prog = xalloc(sizeof *prog);
    prog->funcs = (Func **)funcs.items;
    prog->nfuncs = funcs.len;
    return prog;
}
