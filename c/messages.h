/* Error messages: MESSAGES.md. An error is two lines,
 *   error: CODE at LINE:COL: MESSAGE
 *     help: HELP
 * where MESSAGE and HELP come from a template keyed like "bad_number.hex". */
#ifndef MOTLC_MESSAGES_H
#define MOTLC_MESSAGES_H

#include "common.h"

typedef struct {
    const char *key;
    const char *msg;
    const char *help;
} Template;

extern const Template TEMPLATES[];
extern const char *const KEYWORD_NAME_HELP;

typedef struct {
    const char *code;
    Pos pos;
    char *msg;
    char *help;
} Diag;

/* Render template `key`. The variadic part is name/value string pairs for
 * the ${name} placeholders, ended by NULL. */
Diag diag(const char *code, Pos pos, const char *key, ...);

#include <stdarg.h>
Diag diag_va(const char *code, Pos pos, const char *key, va_list ap);

/* Render a template string directly (same variadic pairs). */
char *fill(const char *tmpl, ...);

/* Print a diagnostic and exit with status 1. */
_Noreturn void report(Diag d);

/* diag + report. */
_Noreturn void fail(const char *code, Pos pos, const char *key, ...);

/* Value formatting, section 3 of MESSAGES.md. */
char *strf(const char *fmt, ...);
char *u_plus(uint32_t cp);    /* U+00E9 */
char *hex_lower(uint32_t cp); /* e9 */
char *ticked(const char *s);  /* `s` */
char *count_args(int n);      /* no arguments / 1 argument / 2 arguments */

#endif
