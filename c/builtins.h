/* Built-in operations and runtime functions. */
#ifndef MOTLC_BUILTINS_H
#define MOTLC_BUILTINS_H

#include "messages.h"

typedef enum { BK_SHARED, BK_FIXED, BK_SPECIAL } BKind;
/* The type groups of SPEC.md section 6, for operations over several types. */
typedef enum { G_NUM, G_INT, G_UINT, G_NEG, G_FLOAT, G_EQ, G_INTBOOL } Group;
typedef enum { RES_SAME, RES_BOOL, RES_VOID } ResKind;

typedef struct {
    BuiltinId id;
    const char *name;
    const char *cname; /* the name in the runtime's C functions: motl_CNAME... */
    BKind bk;
    int nparams;
    Group group;     /* BK_SHARED */
    int res;         /* BK_SHARED: ResKind */
    Type *params[4]; /* BK_FIXED (NULL: checked specially) */
    Mode modes[4];
    const char *pnames[4];
    Type *result;
    Item *fails;
    bool runtime;    /* a runtime function of section 9 */
    const char *sig; /* ${signature} */
} Builtin;

extern Builtin BUILTINS[B_COUNT];

void init_builtins(void);
const Builtin *find_builtin(const char *name);
bool is_builtin_name(const char *name);
const char *group_name(Group g);
bool group_accepts(Group g, const Type *t);

#endif
