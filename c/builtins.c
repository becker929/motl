/* The built-in operations (SPEC.md section 6) and runtime functions
 * (section 9), with their signatures as MESSAGES.md shows them. */
#include "builtins.h"

#include <string.h>

Builtin BUILTINS[B_COUNT];

static Type *slice_u8;
static Type *array4_u8;

/* The runtime keeps the short C names of its functions (SPEC.md section 14.2). */
static const char *runtime_name(const char *name) {
    static const char *const map[][2] = {
        {"subtract", "sub"},
        {"multiply", "mul"},
        {"negate", "neg"},
        {"divide", "div"},
        {"divide_truncate", "div_trunc"},
        {"divide_floor", "div_floor"},
        {"remainder", "rem"},
        {"modulo", "mod"},
        {"wrap_subtract", "wrap_sub"},
        {"wrap_multiply", "wrap_mul"},
        {"bit_exclusive_or", "bit_xor"},
        {"shift_left", "shl"},
        {"shift_right", "shr"},
        {"fused_multiply_add", "fma"},
        {"equal", "eq"},
        {"not_equal", "ne"},
        {"less", "lt"},
        {"less_or_equal", "le"},
        {"greater", "gt"},
        {"greater_or_equal", "ge"},
        {"length", "len"},
        {"swap_elements", "swap_elems"},
        {"expect_equal", "expect_eq"},
        {"write_standard_output", "write_stdout"},
        {"connection_read", "conn_read"},
        {"connection_write", "conn_write"},
        {"connection_close", "conn_close"},
        {"connection_abort", "conn_abort"},
        {"clock_monotonic_nanoseconds", "clock_mono_ns"},
        {"sleep_milliseconds", "sleep_ms"},
    };
    for (size_t k = 0; k < sizeof map / sizeof map[0]; k++) {
        if (strcmp(map[k][0], name) == 0) return map[k][1];
    }
    return name;
}

static Builtin *def(BuiltinId id, const char *name, BKind bk, int nparams) {
    Builtin *b = &BUILTINS[id];
    b->id = id;
    b->name = name;
    b->cname = runtime_name(name);
    b->bk = bk;
    b->nparams = nparams;
    b->result = &T_VOID;
    b->fails = NULL;
    return b;
}

static void shared(BuiltinId id, const char *name, int n, Group g, int res, const char *phrase) {
    Builtin *b = def(id, name, BK_SHARED, n);
    b->group = g;
    b->res = res;
    b->sig = phrase;
    /* SPEC.md section 6: the labels */
    static const char *const one[] = {"value"}, *const two[] = {"left", "right"};
    static const char *const three[] = {"first", "second", "third"}, *const expect[] = {"got", "expected"};
    const char *const *names = n == 1 ? one : n == 3 ? three : id == B_EXPECT_EQ ? expect : two;
    for (int k = 0; k < n; k++) b->pnames[k] = names[k];
}

static void labels(BuiltinId id, const char *l0, const char *l1, const char *l2) {
    BUILTINS[id].pnames[0] = l0;
    BUILTINS[id].pnames[1] = l1;
    BUILTINS[id].pnames[2] = l2;
}

static void fixed(BuiltinId id, const char *name, const char *sig, Type *result, int n, Type *p0, Type *p1, Type *p2) {
    Builtin *b = def(id, name, BK_FIXED, n);
    b->params[0] = p0;
    b->params[1] = p1;
    b->params[2] = p2;
    b->result = result;
    b->sig = sig;
}

/* A runtime function: its signature text is built from the parameters. */
static Builtin *rt(BuiltinId id, const char *name, Type *result, Item *fails) {
    Builtin *b = def(id, name, BK_FIXED, 0);
    b->result = result;
    b->fails = fails;
    b->runtime = true;
    return b;
}

static void param(Builtin *b, Mode m, const char *name, Type *t) {
    int k = b->nparams++;
    b->modes[k] = m;
    b->pnames[k] = name;
    b->params[k] = t;
}

static void runtime_sig(Builtin *b) {
    Buf s = {0};
    buf_printf(&s, "`%s", b->name);
    for (int k = 0; k < b->nparams; k++) {
        buf_printf(&s, "%s%s%s: %s", k ? ", " : " takes ", b->modes[k] == MODE_INOUT ? "inout " : b->modes[k] == MODE_SINK ? "sink " : "",
                   b->pnames[k], type_text(b->params[k], NULL));
    }
    if (b->result->k != TK_VOID) buf_printf(&s, " returns %s", type_text(b->result, NULL));
    if (b->fails) buf_printf(&s, " fails %s", b->fails->name);
    buf_putc(&s, '`');
    b->sig = buf_str(&s);
}

void init_builtins(void) {
    slice_u8 = mk_slice(&T_U8);
    array4_u8 = mk_array(&T_U8, 4);
    shared(B_ADD, "add", 2, G_NUM, RES_SAME, "`add(..., ...)`, where both are the same number type");
    shared(B_SUB, "subtract", 2, G_NUM, RES_SAME, "`subtract(..., ...)`, where both are the same number type");
    shared(B_MUL, "multiply", 2, G_NUM, RES_SAME, "`multiply(..., ...)`, where both are the same number type");
    shared(B_NEG, "negate", 1, G_NEG, RES_SAME, "`negate(...)`, where it is a signed integer or a float");
    shared(B_DIV, "divide", 2, G_FLOAT, RES_SAME, "`divide(..., ...)`, where both are the same float type");
    shared(B_DIV_TRUNC, "divide_truncate", 2, G_INT, RES_SAME, "`divide_truncate(..., ...)`, where both are the same integer type");
    shared(B_DIV_FLOOR, "divide_floor", 2, G_INT, RES_SAME, "`divide_floor(..., ...)`, where both are the same integer type");
    shared(B_REM, "remainder", 2, G_INT, RES_SAME, "`remainder(..., ...)`, where both are the same integer type");
    shared(B_MOD, "modulo", 2, G_INT, RES_SAME, "`modulo(..., ...)`, where both are the same integer type");
    shared(B_WRAP_ADD, "wrap_add", 2, G_INT, RES_SAME, "`wrap_add(..., ...)`, where both are the same integer type");
    shared(B_WRAP_SUB, "wrap_subtract", 2, G_INT, RES_SAME, "`wrap_subtract(..., ...)`, where both are the same integer type");
    shared(B_WRAP_MUL, "wrap_multiply", 2, G_INT, RES_SAME, "`wrap_multiply(..., ...)`, where both are the same integer type");
    shared(B_BIT_AND, "bit_and", 2, G_UINT, RES_SAME, "`bit_and(..., ...)`, where both are the same unsigned type");
    shared(B_BIT_OR, "bit_or", 2, G_UINT, RES_SAME, "`bit_or(..., ...)`, where both are the same unsigned type");
    shared(B_BIT_XOR, "bit_exclusive_or", 2, G_UINT, RES_SAME, "`bit_exclusive_or(..., ...)`, where both are the same unsigned type");
    shared(B_BIT_NOT, "bit_not", 1, G_UINT, RES_SAME, "`bit_not(...)`, where it is an unsigned type");
    shared(B_SHL, "shift_left", 2, G_UINT, RES_SAME, "`shift_left(..., ...)`, where both are the same unsigned type");
    shared(B_SHR, "shift_right", 2, G_UINT, RES_SAME, "`shift_right(..., ...)`, where both are the same unsigned type");
    shared(B_FMA, "fused_multiply_add", 3, G_FLOAT, RES_SAME, "`fused_multiply_add(..., ..., ...)`, where all three are the same float type");
    shared(B_EQ, "equal", 2, G_EQ, RES_BOOL, "`equal(..., ...)`, where both are the same number type, `bool`, or choice");
    shared(B_NE, "not_equal", 2, G_EQ, RES_BOOL, "`not_equal(..., ...)`, where both are the same number type, `bool`, or choice");
    shared(B_LT, "less", 2, G_NUM, RES_BOOL, "`less(..., ...)`, where both are the same number type");
    shared(B_LE, "less_or_equal", 2, G_NUM, RES_BOOL, "`less_or_equal(..., ...)`, where both are the same number type");
    shared(B_GT, "greater", 2, G_NUM, RES_BOOL, "`greater(..., ...)`, where both are the same number type");
    shared(B_GE, "greater_or_equal", 2, G_NUM, RES_BOOL, "`greater_or_equal(..., ...)`, where both are the same number type");
    shared(B_EXPECT_EQ, "expect_equal", 2, G_INTBOOL, RES_VOID,
           "`expect_equal(got: ..., expected: ...)`, where both are the same integer type or `bool`");

    fixed(B_AND, "and", "`and(bool, bool)`, which returns `bool`", &T_BOOL, 2, &T_BOOL, &T_BOOL, NULL);
    fixed(B_OR, "or", "`or(bool, bool)`, which returns `bool`", &T_BOOL, 2, &T_BOOL, &T_BOOL, NULL);
    fixed(B_NOT, "not", "`not(bool)`, which returns `bool`", &T_BOOL, 1, &T_BOOL, NULL, NULL);
    fixed(B_PRINT, "print", "`print takes text: string`", &T_VOID, 1, &T_STR, NULL, NULL);
    fixed(B_PRINT_I64, "print_i64", "`print_i64 takes value: i64`", &T_VOID, 1, &T_I64, NULL, NULL);
    fixed(B_PRINT_U64, "print_u64", "`print_u64 takes value: u64`", &T_VOID, 1, &T_U64, NULL, NULL);
    fixed(B_PRINT_BOOL, "print_bool", "`print_bool takes value: bool`", &T_VOID, 1, &T_BOOL, NULL, NULL);
    fixed(B_PRINT_BYTES, "print_bytes", "`print_bytes takes bytes: slice of u8`", &T_VOID, 1, slice_u8, NULL, NULL);
    fixed(B_EXIT, "exit", "`exit takes code: i64`", &T_VOID, 1, &T_I64, NULL, NULL);
    fixed(B_EXPECT, "expect", "`expect takes condition: bool`", &T_VOID, 1, &T_BOOL, NULL, NULL);
    fixed(B_LEN, "length", "`length takes values: array returns u64`", &T_U64, 1, NULL, NULL, NULL);
    fixed(B_IS_SOME, "is_some", "`is_some takes value: optional returns bool`", &T_BOOL, 1, NULL, NULL, NULL);
    fixed(B_SWAP_ELEMS, "swap_elements", "`swap_elements takes inout values: array, first: u64, second: u64`", &T_VOID, 3, NULL, &T_U64, &T_U64);
    BUILTINS[B_SWAP_ELEMS].modes[0] = MODE_INOUT;
    fixed(B_BYTES_OF, "bytes_of", "`bytes_of takes text: string`", NULL, 1, NULL, NULL, NULL);
    fixed(B_FILL, "fill", "`fill takes value`", NULL, 1, NULL, NULL, NULL);
    BUILTINS[B_LEN].bk = BUILTINS[B_IS_SOME].bk = BUILTINS[B_SWAP_ELEMS].bk = BK_SPECIAL;
    BUILTINS[B_BYTES_OF].bk = BUILTINS[B_FILL].bk = BUILTINS[B_PRINT].bk = BK_SPECIAL;

    Item *io = ERR_ENUMS[0], *fe = ERR_ENUMS[1], *ne = ERR_ENUMS[2], *fm = ERR_ENUMS[3];
    Builtin *b;
    b = rt(B_COPY_BYTES, "copy_bytes", &T_U64, fm);
    param(b, MODE_INOUT, "destination", slice_u8);
    param(b, MODE_LET, "position", &T_U64);
    param(b, MODE_LET, "source", slice_u8);
    b = rt(B_WRITE_STDOUT, "write_standard_output", &T_U64, io);
    param(b, MODE_LET, "bytes", slice_u8);
    b = rt(B_FILE_OPEN_READ, "file_open_read", &T_FILE, fe);
    param(b, MODE_LET, "path", slice_u8);
    b = rt(B_FILE_CREATE, "file_create", &T_FILE, fe);
    param(b, MODE_LET, "path", slice_u8);
    b = rt(B_FILE_OPEN_UNDER, "file_open_under", &T_FILE, fe);
    param(b, MODE_LET, "root", slice_u8);
    param(b, MODE_LET, "path", slice_u8);
    b = rt(B_FILE_SIZE, "file_size", &T_U64, fe);
    param(b, MODE_INOUT, "handle", &T_FILE);
    b = rt(B_FILE_READ, "file_read", &T_U64, fe);
    param(b, MODE_INOUT, "handle", &T_FILE);
    param(b, MODE_INOUT, "buffer", slice_u8);
    b = rt(B_FILE_WRITE, "file_write", &T_U64, fe);
    param(b, MODE_INOUT, "handle", &T_FILE);
    param(b, MODE_LET, "bytes", slice_u8);
    b = rt(B_FILE_CLOSE, "file_close", &T_VOID, fe);
    param(b, MODE_SINK, "handle", &T_FILE);
    b = rt(B_TCP_LISTEN, "tcp_listen", &T_LISTENER, ne);
    param(b, MODE_LET, "address", array4_u8);
    param(b, MODE_LET, "port", &T_U16);
    param(b, MODE_LET, "backlog", &T_U32);
    b = rt(B_TCP_ACCEPT, "tcp_accept", &T_CONN, ne);
    param(b, MODE_INOUT, "server", &T_LISTENER);
    b = rt(B_CONN_READ, "connection_read", &T_U64, ne);
    param(b, MODE_INOUT, "peer", &T_CONN);
    param(b, MODE_INOUT, "buffer", slice_u8);
    param(b, MODE_LET, "timeout_milliseconds", &T_U32);
    b = rt(B_CONN_WRITE, "connection_write", &T_U64, ne);
    param(b, MODE_INOUT, "peer", &T_CONN);
    param(b, MODE_LET, "bytes", slice_u8);
    param(b, MODE_LET, "timeout_milliseconds", &T_U32);
    b = rt(B_CONN_CLOSE, "connection_close", &T_VOID, ne);
    param(b, MODE_SINK, "peer", &T_CONN);
    param(b, MODE_LET, "linger_milliseconds", &T_U32);
    b = rt(B_CONN_ABORT, "connection_abort", &T_VOID, NULL);
    param(b, MODE_SINK, "peer", &T_CONN);
    b = rt(B_LISTENER_CLOSE, "listener_close", &T_VOID, ne);
    param(b, MODE_SINK, "server", &T_LISTENER);
    rt(B_CLOCK_MONO_NS, "clock_monotonic_nanoseconds", &T_U64, NULL);
    b = rt(B_SLEEP_MS, "sleep_milliseconds", &T_VOID, NULL);
    param(b, MODE_LET, "milliseconds", &T_U32);
    b = rt(B_FORMAT_U64, "format_u64", &T_U64, fm);
    param(b, MODE_INOUT, "buffer", slice_u8);
    param(b, MODE_LET, "position", &T_U64);
    param(b, MODE_LET, "value", &T_U64);
    for (int k = 1; k < B_COUNT; k++) {
        if (BUILTINS[k].runtime) runtime_sig(&BUILTINS[k]);
    }
    BUILTINS[B_COPY_BYTES].runtime = false; /* a built-in operation, not the OS */
    labels(B_AND, "left", "right", NULL);
    labels(B_OR, "left", "right", NULL);
    labels(B_NOT, "value", NULL, NULL);
    labels(B_PRINT, "text", NULL, NULL);
    labels(B_PRINT_I64, "value", NULL, NULL);
    labels(B_PRINT_U64, "value", NULL, NULL);
    labels(B_PRINT_BOOL, "value", NULL, NULL);
    labels(B_PRINT_BYTES, "bytes", NULL, NULL);
    labels(B_EXIT, "code", NULL, NULL);
    labels(B_EXPECT, "condition", NULL, NULL);
    labels(B_LEN, "values", NULL, NULL);
    labels(B_IS_SOME, "value", NULL, NULL);
    labels(B_SWAP_ELEMS, "values", "first", "second");
    labels(B_BYTES_OF, "text", NULL, NULL);
    labels(B_FILL, "value", NULL, NULL);
}

const Builtin *find_builtin(const char *name) {
    for (int k = 1; k < B_COUNT; k++) {
        if (BUILTINS[k].name && strcmp(BUILTINS[k].name, name) == 0) return &BUILTINS[k];
    }
    return NULL;
}

bool is_builtin_name(const char *name) { return find_builtin(name) != NULL; }

const char *group_name(Group g) {
    switch (g) {
    case G_NUM: return "a number";
    case G_INT: return "an integer";
    case G_UINT: return "an unsigned integer";
    case G_NEG: return "a signed integer or float";
    case G_FLOAT: return "a float";
    case G_EQ: return "a number, bool or choice";
    case G_INTBOOL: return "an integer or bool";
    }
    return "?";
}

bool group_accepts(Group g, const Type *t) {
    switch (g) {
    case G_NUM: return is_num(t);
    case G_INT: return is_int(t);
    case G_UINT: return is_uint(t);
    case G_NEG: return is_sint(t) || is_float(t);
    case G_FLOAT: return is_float(t);
    case G_EQ: return is_num(t) || t->k == TK_BOOL || t->k == TK_ENUM;
    case G_INTBOOL: return is_int(t) || t->k == TK_BOOL;
    }
    return false;
}
