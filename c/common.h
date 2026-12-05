/* Shared declarations for the MotL v0.1 compiler (C implementation). */
#ifndef MOTLC_COMMON_H
#define MOTLC_COMMON_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* ---- positions ----------------------------------------------------------- */

typedef struct {
    int line;
    int col;  /* in code points, 1-based */
    int file; /* index into the file table (files.c) */
} Pos;

bool pos_before(Pos a, Pos b);
bool pos_same(Pos a, Pos b);

/* The files of this compilation. With a package, errors print PATH:LINE:COL. */
typedef struct {
    char *rel;  /* path relative to the package (src/main.motl), or the input path */
    char *disk; /* path to open, and for #line */
} FileInfo;

extern FileInfo *g_files;
extern int g_nfiles;
extern bool g_package; /* errors print a path */
int add_file(const char *rel, const char *disk);

/* ---- memory -------------------------------------------------------------- */

void *xalloc(size_t size);
char *xstrndup(const char *s, size_t n);
char *xstrdup(const char *s);
void arena_free_all(void);

typedef struct {
    void **items;
    int len;
    int cap;
} Vec;

void vec_push(Vec *v, void *item);

typedef struct {
    char *data;
    size_t len;
    size_t cap;
} Buf;

void buf_putc(Buf *b, char c);
void buf_puts(Buf *b, const char *s);
void buf_printf(Buf *b, const char *fmt, ...);
void buf_put(Buf *b, const char *s, size_t n);
char *buf_str(Buf *b); /* never NULL */

/* ---- NFC (nfc.c) --------------------------------------------------------- */

uint32_t *nfc(const uint32_t *in, size_t n, size_t *outn);
/* Index of the first code point NFC changes, or -1 if the text is NFC. */
long nfc_first_change(const uint32_t *in, size_t n);
/* For bad_string.not_nfc: the first code point at or after the first change
 * whose combining class isn't 0, else the one at the change; -1 if NFC. */
long nfc_report_index(const uint32_t *in, size_t n);

/* ---- source (section 2) -------------------------------------------------- */

typedef struct {
    uint32_t *cps; /* code points, followed by a 0 sentinel */
    Pos *pos;
    size_t len;
    Pos end;
} Source;

/* Reads file `file` and runs the file checks. Exits on error (status 2 if
 * it can't be read, unless missing_ok, then returns false). */
bool load_source(int file, Source *src, bool missing_ok);
void put_utf8(Buf *b, uint32_t cp);

/* ---- words (section 7.5) ------------------------------------------------- */

typedef struct {
    const char *word;
    int lexicon; /* index into LEXICON_NAMES; 0 is core */
} LexWord;

/* lexicon_table.c, generated from ../lexicon */
extern const char *const LEXICON_NAMES[];
extern const int NLEXICONS;
extern const LexWord LEXICON_WORDS[]; /* sorted by strcmp */
extern const int NLEXWORDS;

/* The lexicon a word is in, or -1. */
int lexicon_of(const char *word);
/* Use every lexicon (a single file), or only core (a package, before
 * use_lexicon adds the ones motl.toml lists). */
void words_single_file(void);
void use_lexicon(int lexicon);
/* A glossary word (section 12.3). */
void add_glossary_word(const char *word);
/* If `name` is made of words, return NULL. Otherwise return its first part
 * that isn't a word, and set *key to the unknown_word message key and
 * *lexicon to the lexicon to name (for unknown_word.lexicon). */
char *first_non_word(const char *name, const char **key, const char **lexicon);

/* ---- tokens (section 3) -------------------------------------------------- */

typedef enum {
    T_EOF,
    T_ERROR, /* a lexing error; reported when the parser reaches it */
    T_IDENT,
    T_INT,
    T_FLOAT,
    T_STRING,
    /* keywords, in SPEC order */
    T_FN, T_TAKES, T_RETURNS, T_FAILS, T_LET, T_VAR, T_SET, T_TO, T_IF, T_THEN, T_ELSE, T_WHILE, T_DO,
    T_FOR, T_IN, T_MATCH, T_WHEN, T_END, T_BREAK, T_CONTINUE, T_RETURN, T_FAIL, T_TRUE, T_FALSE,
    T_NONE, T_SOME, T_PUB, T_USE, T_STRUCT, T_ENUM, T_CONST, T_INOUT, T_SINK, T_TEST, T_CONVERT,
    T_TRUNCATE, T_BITCAST, T_AS, T_ARRAY, T_SLICE, T_OPTIONAL, T_OF, T_AT, T_FROM,
    T_ELSEIF, /* "else if", one token */
    /* punctuation */
    T_UNDERSCORE, T_ASSIGN, T_LPAREN, T_RPAREN, T_COMMA, T_COLON, T_SEMI, T_DOT
} TokKind;

#define IS_KEYWORD(k) ((k) >= T_FN && (k) <= T_ELSEIF)

/* SPEC.md section 3, spacing: no space between A and B. */
bool no_space_between(TokKind a, TokKind b);

struct Diag;

typedef struct {
    TokKind kind;
    Pos pos;
    char *text;     /* source text (identifiers, keywords, numbers, punctuation) */
    char *bytes;    /* T_STRING: decoded value as UTF-8 */
    size_t nbytes;
    struct Diag *err; /* T_ERROR */
    bool first;       /* the first token on its line */
} Token;

Token *lex(const Source *src, int file, int *count);

/* ---- syntax tree (section 4) --------------------------------------------- */

typedef struct Type Type;
typedef struct Item Item;
typedef struct Module Module;
typedef struct Local Local;
typedef struct Block Block;
typedef struct Expr Expr;

typedef enum { TX_NAME, TX_ARRAY, TX_SLICE, TX_OPT } TypeExprKind;

typedef struct TypeExpr {
    TypeExprKind kind;
    Pos pos;            /* first token */
    char *name;         /* TX_NAME: first identifier */
    Pos name_pos;
    char *name2;        /* TX_NAME: module.name2, or NULL */
    Pos name2_pos;
    char *size_text;    /* TX_ARRAY */
    Pos size_pos;
    uint64_t size;
    struct TypeExpr *elem;
    char *text;         /* as written, canonical spacing */
} TypeExpr;

typedef enum { MODE_LET, MODE_INOUT, MODE_SINK } Mode;

typedef enum { SEG_FIELD, SEG_INDEX, SEG_SLICE } SegKind;

typedef struct {
    SegKind kind;
    Pos pos;      /* SEG_FIELD: the name; SEG_INDEX/SEG_SLICE: the [ */
    char *name;   /* SEG_FIELD */
    Expr *index;  /* SEG_INDEX: index; SEG_SLICE: lo */
    Expr *hi;     /* SEG_SLICE */
    Pos dotdot;   /* SEG_SLICE */
} Seg;

typedef struct {
    Mode mode;
    Pos pos;     /* the mode keyword, or the expression */
    Expr *expr;
    char *label;
    Pos label_pos;
} Arg;

typedef struct {
    char *name;
    Pos pos;
    Expr *value;
    Mode mode;   /* written with inout or sink: mode_mismatch.field */
    Pos mode_pos;
} FieldInit;

typedef enum {
    E_INT, E_FLOAT, E_STR, E_BOOL, E_NONE, E_SOME, E_CONV, E_ARRAY, E_PATH, E_CALL, E_STRUCT
} ExprKind;

typedef enum { CONV_AS, CONV_TRUNCATE, CONV_BITCAST } ConvKind;

/* What a path's first name resolved to. */
typedef enum { R_NONE, R_LOCAL, R_CONST, R_MODULE, R_ENUM } RootKind;

/* Built-in operations and runtime functions. */
typedef enum {
    B_NONE = 0,
    B_ADD, B_SUB, B_MUL, B_NEG, B_DIV, B_DIV_TRUNC, B_DIV_FLOOR, B_REM, B_MOD, B_WRAP_ADD,
    B_WRAP_SUB, B_WRAP_MUL, B_BIT_AND, B_BIT_OR, B_BIT_XOR, B_BIT_NOT, B_SHL, B_SHR, B_FMA,
    B_EQ, B_NE, B_LT, B_LE, B_GT, B_GE, B_AND, B_OR, B_NOT, B_LEN, B_FILL, B_BYTES_OF,
    B_IS_SOME, B_SWAP_ELEMS, B_COPY_BYTES, B_PRINT, B_PRINT_I64, B_PRINT_U64, B_PRINT_BOOL,
    B_PRINT_BYTES, B_EXIT, B_EXPECT, B_EXPECT_EQ,
    B_WRITE_STDOUT, B_FILE_OPEN_READ, B_FILE_CREATE, B_FILE_READ, B_FILE_WRITE, B_FILE_CLOSE,
    B_TCP_LISTEN, B_TCP_ACCEPT, B_CONN_READ, B_CONN_WRITE, B_CONN_CLOSE, B_LISTENER_CLOSE,
    B_CLOCK_MONO_NS, B_SLEEP_MS, B_FORMAT_U64,
    B_COUNT
} BuiltinId;

struct Expr {
    ExprKind kind;
    Pos pos;
    /* E_INT, E_FLOAT: source text; neg(literal) is folded by the checker */
    char *text;
    uint64_t ival;       /* E_INT magnitude */
    bool negative;       /* a folded neg(literal) */
    bool bval;           /* E_BOOL */
    char *bytes;         /* E_STR */
    size_t nbytes;
    Expr *inner;         /* E_SOME, E_CONV value */
    ConvKind conv;       /* E_CONV */
    TypeExpr *conv_type; /* E_CONV */
    Expr **elems;        /* E_ARRAY */
    int nelems;
    /* E_PATH, and the callee of E_CALL / the name of E_STRUCT */
    char *name;          /* first name */
    Seg *segs;
    int nsegs;
    Pos paren;           /* E_CALL: the ( */
    Arg *args;           /* E_CALL */
    int nargs;
    FieldInit *fields;   /* E_STRUCT */
    int nfields;
    Pos close;           /* E_CALL, E_STRUCT, E_ARRAY: the ) */
    /* filled in by the checker */
    Type *type;
    bool is_lit;         /* an integer or float literal (perhaps neg) */
    RootKind root;
    Local *local;        /* R_LOCAL */
    Item *item;          /* R_CONST; E_CALL user function; E_STRUCT struct; enum value enum */
    int nprefix;         /* segments used by the module/enum prefix of a path */
    int variant;         /* enum value: the ordinal */
    BuiltinId builtin;   /* E_CALL */
    Expr *lit_of;        /* neg(literal) as a literal: the literal */
    Type *op_type;       /* E_CALL of a built-in: the shared operand type */
    Type **seg_types;    /* E_PATH: the type after each segment */
};

typedef struct {
    Pos pos;          /* the else */
    bool has_binding; /* else as NAME */
    char *binding;
    Pos binding_pos;
    Block *block;
    Local *local;
} ElseClause;

typedef struct {
    Expr **values;
    int nvalues;
    Pos pos;      /* when */
    Block *block;
} Arm;

typedef enum {
    S_LET, S_VAR, S_ASSIGN, S_DISCARD, S_IF, S_WHILE, S_FOR, S_MATCH, S_RETURN, S_FAIL, S_BREAK,
    S_CONTINUE, S_CALL
} StmtKind;

typedef struct Stmt {
    StmtKind kind;
    Pos pos;           /* first token */
    char *name;        /* S_LET, S_VAR, S_FOR */
    Pos name_pos;
    TypeExpr *type;    /* S_LET, S_VAR */
    Expr *target;      /* S_ASSIGN: a path */
    Pos eq_pos;        /* S_ASSIGN: the = */
    Expr *expr;        /* value, condition, call, return/fail value, match value, for lo */
    Expr *hi;          /* S_FOR */
    Block *then;       /* S_IF, S_WHILE, S_FOR body */
    Block *els;        /* S_IF */
    struct Stmt *elif; /* S_IF: else if */
    ElseClause *ec;    /* S_LET, S_VAR, S_CALL */
    Arm *arms;         /* S_MATCH */
    int narms;
    Block *else_arm;   /* S_MATCH */
    Pos else_pos;
    Pos close;         /* S_MATCH: the end */
    /* checker */
    Local *local;      /* S_LET, S_VAR, S_FOR */
    bool ends;
    bool is_exit;      /* S_CALL of exit */
    bool enum_match;
} Stmt;

struct Block {
    Stmt **stmts;
    int n;
    Pos open, close;
    bool ends;
};

typedef struct {
    Mode mode;
    Pos mode_pos;
    char *name;
    Pos pos;
    TypeExpr *type;
    Type *ty;
    Local *local;
} Param;

typedef struct {
    char *name;
    Pos pos;
    TypeExpr *type;
    Type *ty;
} Field;

typedef enum { IT_FN, IT_STRUCT, IT_ENUM, IT_CONST, IT_TEST } ItemKind;

struct Item {
    ItemKind kind;
    bool pub;
    char *name;   /* NULL for a test */
    Pos pos;      /* the name (the string, for a test) */
    Module *mod;  /* NULL for the built-in error enums */
    /* functions and tests */
    Param *params;
    int nparams;
    TypeExpr *ret;
    TypeExpr *fails;
    Block *body;
    Type *rtype;  /* NULL: no result */
    Type *etype;  /* NULL: can't fail */
    /* structs */
    Field *fields;
    int nfields;
    /* enums */
    char **variants;
    Pos *vpos;
    int nvariants;
    /* constants */
    TypeExpr *ctype;
    Expr *value;
    Type *cty;
    /* tests */
    char *desc;
    size_t desc_len;
    int test_index;
    /* emitter */
    char *cname;
    bool used;
    bool sig_ok;
};

typedef struct {
    Pos pos;         /* the use */
    char **parts;
    Pos *part_pos;
    int nparts;
    char *path;      /* dotted */
    Module *target;
    bool mentioned;
} Use;

struct Module {
    char *path;      /* dotted module path: main, net.http */
    char *last;      /* its last part */
    char *cprefix;   /* m_ or m_net__http__ */
    int file;
    Source src;
    Use **uses;
    int nuses;
    Item **items;    /* in source order, tests included */
    int nitems;
    Pos end;
};

/* Parse one module's tokens. */
void parse_module(Module *m, Token *toks, int count);

/* ---- types (types.c) ----------------------------------------------------- */

typedef enum {
    TK_I8, TK_I16, TK_I32, TK_I64, TK_U8, TK_U16, TK_U32, TK_U64, TK_F32, TK_F64, TK_BOOL,
    TK_VOID, TK_ARRAY, TK_SLICE, TK_OPT, TK_STRUCT, TK_ENUM, TK_FILE, TK_LISTENER, TK_CONN,
    TK_STR, TK_INTLIT, TK_FLOATLIT, TK_NONEVAL, TK_FILLVAL, TK_ANY
} TKind;

struct Type {
    TKind k;
    uint64_t n;   /* TK_ARRAY length */
    Type *elem;   /* TK_ARRAY, TK_SLICE, TK_OPT */
    Item *decl;   /* TK_STRUCT, TK_ENUM */
};

extern Type T_I8, T_I16, T_I32, T_I64, T_U8, T_U16, T_U32, T_U64, T_F32, T_F64, T_BOOL, T_VOID,
    T_FILE, T_LISTENER, T_CONN, T_STR, T_INTLIT, T_FLOATLIT, T_NONEVAL, T_FILLVAL, T_ANY;
extern Item *ERR_ENUMS[4]; /* io_error, file_error, net_error, format_error */

Type *prim_type(TKind k);
Type *mk_array(Type *elem, uint64_t n);
Type *mk_slice(Type *elem);
Type *mk_opt(Type *elem);
Type *mk_named(Item *decl);
bool type_eq(const Type *a, const Type *b);
bool is_int(const Type *t);
bool is_sint(const Type *t);
bool is_uint(const Type *t);
bool is_float(const Type *t);
bool is_num(const Type *t);
bool is_handle(const Type *t);
int int_bits(const Type *t);
bool widens(const Type *from, const Type *to);
const char *prim_name(TKind k); /* i64 */
/* As MotL writes it, from module `view` (another module's types by use name). */
char *type_text(const Type *t, const Module *view);
/* For messages: `i64`, a string, a whole number, a float. */
char *show_type(const Type *t, const Module *view);
Item *builtin_enum(const char *name);
void init_types(void);

/* ---- checking ------------------------------------------------------------ */

typedef enum { L_PARAM, L_LET, L_VAR, L_FOR, L_BINDING } LocalKind;

struct Local {
    char *name;
    Pos pos;
    LocalKind kind;
    Mode mode;        /* L_PARAM */
    Type *type;
    char *type_text;  /* as written */
    bool read;
    bool assigned;
    bool changed;
    bool ended;       /* its block has ended */
    int depth;        /* loop depth of its declaration (handle walk) */
};

typedef struct {
    Module **mods;   /* in module order */
    int nmods;
    Module *main;    /* the module main, or NULL */
    bool single;     /* motlc FILE */
    bool program;    /* needs main */
    bool test_mode;
    Item **tests;    /* in check order */
    int ntests;
    Pos main_missing_pos;
} Program;

void check_program(Program *p);
void handle_walk(Item *fn);

/* ---- emitting ------------------------------------------------------------ */

void emit_program(Program *p, Buf *out);

#endif
