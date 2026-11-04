/* Shared declarations for the MotL slice 1 compiler (C implementation). */
#ifndef MOTLC_COMMON_H
#define MOTLC_COMMON_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* ---- positions and errors ---------------------------------------------- */

typedef struct {
    int line;
    int col; /* in code points, 1-based */
} Pos;

/* ---- memory ------------------------------------------------------------ */

/* Every allocation lives until the compiler exits; arena_free_all releases
 * them on the success path. */
void *xalloc(size_t size);
char *xstrndup(const char *s, size_t n);
void arena_free_all(void);

/* Growable array of pointers. */
typedef struct {
    void **items;
    int len;
    int cap;
} Vec;

void vec_push(Vec *v, void *item);

/* Growable byte buffer. */
typedef struct {
    char *data;
    size_t len;
    size_t cap;
} Buf;

void buf_putc(Buf *b, char c);
void buf_puts(Buf *b, const char *s);
void buf_printf(Buf *b, const char *fmt, ...);

/* ---- source (section 2) ------------------------------------------------ */

typedef struct {
    uint32_t *cps; /* code points, followed by a 0 sentinel */
    Pos *pos;      /* pos[i] is the position of cps[i] */
    size_t len;
    Pos end;       /* the end position of the file */
} Source;

/* Reads the file and runs the file checks. Exits on error. */
void load_source(const char *path, Source *src);

/* ---- tokens (section 3) ------------------------------------------------ */

typedef enum {
    T_EOF,
    T_IDENT,
    T_INT,
    T_FLOAT,
    T_STRING,
    /* keywords */
    T_FN, T_LET, T_VAR, T_IF, T_ELSE, T_WHILE, T_RETURN, T_TRUE, T_FALSE,
    /* punctuation */
    T_DOTDOT, T_UNDERSCORE, T_ASSIGN, T_LPAREN, T_RPAREN, T_LBRACKET,
    T_RBRACKET, T_LBRACE, T_RBRACE, T_COMMA, T_COLON, T_SEMI, T_DOT,
    T_QUESTION
} TokKind;

typedef struct {
    TokKind kind;
    Pos pos;
    char *text;  /* T_IDENT: the name; T_INT: the literal as written */
    char *bytes; /* T_STRING: decoded value as UTF-8 */
    size_t nbytes;
} Token;

/* Lexes the whole source; the result ends with one T_EOF token. */
Token *lex(const Source *src, int *count);

/* ---- syntax tree (section 4) ------------------------------------------- */

typedef enum { TY_I64, TY_BOOL, TY_STR, TY_VOID, TY_ANY } Type;

typedef struct Func Func;
typedef struct Local Local;

typedef enum { E_INT, E_BOOL, E_STR, E_NAME, E_CALL } ExprKind;

typedef struct Expr {
    ExprKind kind;
    Pos pos;
    int64_t ival;          /* E_INT */
    bool bval;             /* E_BOOL */
    char *bytes;           /* E_STR, decoded UTF-8 */
    size_t nbytes;
    char *name;            /* E_NAME, E_CALL */
    struct Expr **args;    /* E_CALL */
    int nargs;
    /* filled in by the checker */
    Type type;
    Local *local;          /* E_NAME */
    int builtin;           /* E_CALL: index into the builtin table, or -1 */
    Func *func;            /* E_CALL to a user function */
} Expr;

typedef struct Block Block;

typedef enum { S_LET, S_VAR, S_ASSIGN, S_DISCARD, S_IF, S_WHILE, S_RETURN, S_CALL } StmtKind;

typedef struct Stmt {
    StmtKind kind;
    Pos pos;          /* first token */
    char *name;       /* S_LET, S_VAR, S_ASSIGN */
    Pos name_pos;
    char *type_name;  /* S_LET, S_VAR */
    Pos type_pos;
    Expr *expr;       /* initializer, value, condition, return value, call */
    Block *then;      /* S_IF, S_WHILE body */
    Block *els;       /* S_IF else branch; `else if` is a block holding one if */
    Local *local;     /* filled in by the checker */
} Stmt;

struct Block {
    Stmt **stmts;
    int n;
};

typedef struct {
    char *name;
    Pos pos;
    char *type_name;
    Pos type_pos;
    Local *local;
} Param;

struct Func {
    char *name;
    Pos pos;
    Param *params;
    int nparams;
    char *ret_name;   /* NULL when the function returns nothing */
    Pos ret_pos;
    Block *body;
    Pos close;        /* the closing } */
    /* filled in by the checker */
    Type *param_types;
    Type ret;
    int index;
    bool called;
};

typedef struct {
    Func **funcs;
    int nfuncs;
} Program;

Program *parse(Token *toks, int count);

/* ---- checking (sections 5 to 8) ---------------------------------------- */

typedef enum { L_PARAM, L_LET, L_VAR } LocalKind;

struct Local {
    char *name;
    Pos pos;
    LocalKind kind;
    Type type;
    char *type_name; /* as written */
    bool read;
    bool assigned;
    bool ended;      /* its block has ended */
};

typedef enum { OP_RUNTIME, OP_INFIX, OP_NOT, OP_PRINT } OpForm;

typedef struct {
    const char *name;
    int nparams;
    Type params[2];
    Type result;
    OpForm form;
    const char *c; /* runtime function name, or the C operator */
} Builtin;

extern const Builtin BUILTINS[];
extern const int NBUILTINS;

void check(Program *prog, Pos end);

/* ---- emitting (section 9) ---------------------------------------------- */

void emit(const Program *prog, Buf *out);

#endif
