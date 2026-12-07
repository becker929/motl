/* Types: SPEC.md section 5. */
#include "messages.h"

#include <string.h>

Type T_I8 = {TK_I8, 0, NULL, NULL}, T_I16 = {TK_I16, 0, NULL, NULL}, T_I32 = {TK_I32, 0, NULL, NULL},
     T_I64 = {TK_I64, 0, NULL, NULL}, T_U8 = {TK_U8, 0, NULL, NULL}, T_U16 = {TK_U16, 0, NULL, NULL},
     T_U32 = {TK_U32, 0, NULL, NULL}, T_U64 = {TK_U64, 0, NULL, NULL}, T_F32 = {TK_F32, 0, NULL, NULL},
     T_F64 = {TK_F64, 0, NULL, NULL}, T_BOOL = {TK_BOOL, 0, NULL, NULL}, T_VOID = {TK_VOID, 0, NULL, NULL},
     T_FILE = {TK_FILE, 0, NULL, NULL}, T_LISTENER = {TK_LISTENER, 0, NULL, NULL},
     T_CONN = {TK_CONN, 0, NULL, NULL}, T_STR = {TK_STR, 0, NULL, NULL}, T_INTLIT = {TK_INTLIT, 0, NULL, NULL},
     T_FLOATLIT = {TK_FLOATLIT, 0, NULL, NULL}, T_NONEVAL = {TK_NONEVAL, 0, NULL, NULL},
     T_FILLVAL = {TK_FILLVAL, 0, NULL, NULL}, T_ANY = {TK_ANY, 0, NULL, NULL};

Item *ERR_ENUMS[4];

Type *prim_type(TKind k) {
    switch (k) {
    case TK_I8: return &T_I8;
    case TK_I16: return &T_I16;
    case TK_I32: return &T_I32;
    case TK_I64: return &T_I64;
    case TK_U8: return &T_U8;
    case TK_U16: return &T_U16;
    case TK_U32: return &T_U32;
    case TK_U64: return &T_U64;
    case TK_F32: return &T_F32;
    case TK_F64: return &T_F64;
    case TK_BOOL: return &T_BOOL;
    case TK_VOID: return &T_VOID;
    case TK_FILE: return &T_FILE;
    case TK_LISTENER: return &T_LISTENER;
    case TK_CONN: return &T_CONN;
    case TK_STR: return &T_STR;
    case TK_INTLIT: return &T_INTLIT;
    case TK_FLOATLIT: return &T_FLOATLIT;
    default: return &T_ANY;
    }
}

static Type *mk(TKind k, Type *elem, uint64_t n) {
    Type *t = xalloc(sizeof *t);
    t->k = k;
    t->elem = elem;
    t->n = n;
    return t;
}

Type *mk_array(Type *elem, uint64_t n) { return mk(TK_ARRAY, elem, n); }
Type *mk_slice(Type *elem) { return mk(TK_SLICE, elem, 0); }
Type *mk_opt(Type *elem) { return mk(TK_OPT, elem, 0); }

Type *mk_named(Item *decl) {
    Type *t = mk(decl->kind == IT_STRUCT ? TK_STRUCT : TK_ENUM, NULL, 0);
    t->decl = decl;
    return t;
}

bool type_eq(const Type *a, const Type *b) {
    if (a->k != b->k) return false;
    switch (a->k) {
    case TK_ARRAY: return a->n == b->n && type_eq(a->elem, b->elem);
    case TK_SLICE:
    case TK_OPT: return type_eq(a->elem, b->elem);
    case TK_STRUCT:
    case TK_ENUM: return a->decl == b->decl;
    default: return true;
    }
}

bool is_sint(const Type *t) { return t->k >= TK_I8 && t->k <= TK_I64; }
bool is_uint(const Type *t) { return t->k >= TK_U8 && t->k <= TK_U64; }
bool is_int(const Type *t) { return is_sint(t) || is_uint(t); }
bool is_float(const Type *t) { return t->k == TK_F32 || t->k == TK_F64; }
bool is_num(const Type *t) { return is_int(t) || is_float(t); }
bool is_handle(const Type *t) { return t->k == TK_FILE || t->k == TK_LISTENER || t->k == TK_CONN; }

int int_bits(const Type *t) {
    switch (t->k) {
    case TK_I8: case TK_U8: return 8;
    case TK_I16: case TK_U16: return 16;
    case TK_I32: case TK_U32: case TK_F32: return 32;
    case TK_I64: case TK_U64: case TK_F64: return 64;
    default: return 0;
    }
}

/* Lossless widening, SPEC.md section 5.1 (or the same type). */
bool widens(const Type *from, const Type *to) {
    if (type_eq(from, to)) return true;
    if (is_sint(from) && is_sint(to)) return int_bits(from) < int_bits(to);
    if (is_uint(from) && is_uint(to)) return int_bits(from) < int_bits(to);
    if (is_uint(from) && is_sint(to)) return int_bits(from) < int_bits(to);
    return from->k == TK_F32 && to->k == TK_F64;
}

const char *prim_name(TKind k) {
    static const char *const names[] = {"i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64",
                                        "bool", "void"};
    if (k <= TK_VOID) return names[k];
    switch (k) {
    case TK_FILE: return "file";
    case TK_LISTENER: return "listener";
    case TK_CONN: return "connection";
    default: return "?";
    }
}

char *type_text(const Type *t, const Module *view) {
    switch (t->k) {
    case TK_ARRAY: return strf("array %llu of %s", (unsigned long long)t->n, type_text(t->elem, view));
    case TK_SLICE: return strf("slice of %s", type_text(t->elem, view));
    case TK_OPT: return strf("optional %s", type_text(t->elem, view));
    case TK_STRUCT:
    case TK_ENUM:
        if (t->decl->mod && view && t->decl->mod != view) return strf("%s.%s", t->decl->mod->last, t->decl->name);
        return t->decl->name;
    case TK_STR: return "string";
    case TK_INTLIT: return "i64";
    case TK_FLOATLIT: return "f64";
    case TK_NONEVAL: return "none";
    case TK_FILLVAL: return "array";
    case TK_ANY: return "?";
    default: return (char *)prim_name(t->k);
    }
}

char *show_type(const Type *t, const Module *view) {
    if (t->k == TK_STR) return "a string";
    if (t->k == TK_INTLIT) return "a whole number";
    if (t->k == TK_FLOATLIT) return "a float";
    if (t->k == TK_NONEVAL) return "`none`";
    if (t->k == TK_FILLVAL) return "an array";
    return ticked(type_text(t, view));
}

static Item *make_enum(const char *name, const char *const *vars) {
    Item *e = xalloc(sizeof *e);
    e->kind = IT_ENUM;
    e->pub = true;
    e->name = (char *)name;
    int n = 0;
    while (vars[n]) n++;
    e->nvariants = n;
    e->variants = xalloc(sizeof(char *) * (size_t)n);
    e->vpos = xalloc(sizeof(Pos) * (size_t)n);
    for (int k = 0; k < n; k++) e->variants[k] = (char *)vars[k];
    e->sig_ok = true;
    return e;
}

void init_types(void) {
    static const char *const io[] = {"broken_pipe", "no_space", "io", "unexpected", NULL};
    static const char *const file[] = {"not_found", "permission_denied", "already_exists", "is_directory",
                                       "not_directory", "no_space", "too_many_open", "bad_path", "is_link",
                                       "not_regular", "io", "unexpected", NULL};
    static const char *const net[] = {"address_in_use", "address_unavailable", "permission_denied",
                                      "connection_reset", "timed_out", "too_many_open", "unexpected", NULL};
    static const char *const fmt[] = {"no_room", NULL};
    ERR_ENUMS[0] = make_enum("io_error", io);
    ERR_ENUMS[1] = make_enum("file_error", file);
    ERR_ENUMS[2] = make_enum("net_error", net);
    ERR_ENUMS[3] = make_enum("format_error", fmt);
}

Item *builtin_enum(const char *name) {
    for (int k = 0; k < 4; k++) {
        if (strcmp(ERR_ENUMS[k]->name, name) == 0) return ERR_ENUMS[k];
    }
    return NULL;
}
