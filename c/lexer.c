/* The lexer: SPEC.md section 3. Each pattern is a function that returns the
 * length of its match at index i (0 for no match); they are tried in the
 * order the spec lists them. The regexes are simple enough that matching the
 * longest run and then testing the lookahead is equivalent to the
 * backtracking regex. */
#include "messages.h"

#include <setjmp.h>
#include <string.h>

typedef struct {
    const uint32_t *c; /* code points, 0-terminated (a 0 never matches anything) */
    size_t len;
} Text;

static bool is_digit(uint32_t c) { return c >= '0' && c <= '9'; }
static bool is_lower(uint32_t c) { return c >= 'a' && c <= 'z'; }
static bool is_hex(uint32_t c) { return is_digit(c) || (c >= 'a' && c <= 'f'); }
/* [A-Za-z0-9_], the class every lookahead uses */
static bool is_word(uint32_t c) { return is_lower(c) || (c >= 'A' && c <= 'Z') || is_digit(c) || c == '_'; }

static uint32_t at(const Text *t, size_t i) { return i < t->len ? t->c[i] : 0; }

/* space    [ \n]+ */
static size_t match_space(const Text *t, size_t i) {
    size_t j = i;
    while (at(t, j) == ' ' || at(t, j) == '\n') j++;
    return j - i;
}

/* comment  //[\x20-\x7e]* */
static size_t match_comment(const Text *t, size_t i) {
    if (at(t, i) != '/' || at(t, i + 1) != '/') return 0;
    size_t j = i + 2;
    while (at(t, j) >= 0x20 && at(t, j) <= 0x7e) j++;
    return j - i;
}

/* (?:0|[1-9][0-9]*) ; returns the index after it, or i when it fails */
static size_t decimal_part(const Text *t, size_t i) {
    if (at(t, i) == '0') return i + 1;
    if (at(t, i) >= '1' && at(t, i) <= '9') {
        size_t j = i + 1;
        while (is_digit(at(t, j))) j++;
        return j;
    }
    return i;
}

/* float    (?:0|[1-9][0-9]*)\.[0-9]+(?![A-Za-z0-9_.]) */
static size_t match_float(const Text *t, size_t i) {
    size_t j = decimal_part(t, i);
    if (j == i || at(t, j) != '.' || !is_digit(at(t, j + 1))) return 0;
    j++;
    while (is_digit(at(t, j))) j++;
    if (is_word(at(t, j)) || at(t, j) == '.') return 0;
    return j - i;
}

/* (?![A-Za-z0-9_])(?!\.(?!\.)) */
static bool int_end_ok(const Text *t, size_t j) {
    if (is_word(at(t, j))) return false;
    if (at(t, j) == '.' && at(t, j + 1) != '.') return false;
    return true;
}

/* 0x[0-9a-f]+ style alternative; returns the index after it, or i */
static size_t radix_part(const Text *t, size_t i, uint32_t letter, uint32_t max_digit) {
    if (at(t, i) != '0' || at(t, i + 1) != letter) return i;
    size_t j = i + 2;
    for (;;) {
        uint32_t c = at(t, j);
        bool ok = max_digit == 'f' ? is_hex(c) : (c >= '0' && c <= max_digit);
        if (!ok) break;
        j++;
    }
    return j == i + 2 ? i : j;
}

/* int  (?:0x[0-9a-f]+|0o[0-7]+|0b[01]+|0|[1-9][0-9]*)(?![A-Za-z0-9_])(?!\.(?!\.)) */
static size_t match_int(const Text *t, size_t i) {
    size_t ends[4];
    ends[0] = radix_part(t, i, 'x', 'f');
    ends[1] = radix_part(t, i, 'o', '7');
    ends[2] = radix_part(t, i, 'b', '1');
    ends[3] = decimal_part(t, i);
    for (int k = 0; k < 4; k++) {
        if (ends[k] != i && int_end_ok(t, ends[k])) return ends[k] - i;
    }
    return 0;
}

/* ident  (?=[A-Za-z0-9_]{2,31}(?![A-Za-z0-9_]))[a-z][a-z0-9]*(?:_[a-z0-9]+)*(?![A-Za-z0-9_])
 * The lookahead says the whole run of [A-Za-z0-9_] is 2 to 31 long; the body
 * must then cover that whole run, in lowercase. */
static size_t match_ident(const Text *t, size_t i) {
    size_t j = i;
    while (is_word(at(t, j))) j++;
    size_t run = j - i;
    if (run < 2 || run > 31 || !is_lower(at(t, i))) return 0;
    for (size_t k = i; k < j; k++) {
        if (at(t, k) >= 'A' && at(t, k) <= 'Z') return 0;
        if (at(t, k) == '_' && (k + 1 == j || at(t, k + 1) == '_')) return 0;
    }
    return run;
}

/* UHEX: the hex digits of \u{...}. Equivalent to the spec's alternation: no
 * leading zero (except "0" itself), at most U+10FFFF, not a surrogate, and
 * not tab, newline or printable ASCII (those have their own spelling). */
static bool uhex_ok(const Text *t, size_t from, size_t to, uint32_t *value) {
    size_t n = to - from;
    if (n == 0 || n > 6) return false;
    if (n > 1 && at(t, from) == '0') return false;
    uint32_t v = 0;
    for (size_t k = from; k < to; k++) {
        uint32_t c = at(t, k);
        v = v * 16 + (is_digit(c) ? c - '0' : c - 'a' + 10);
    }
    if (v > 0x10ffff || (v >= 0xd800 && v <= 0xdfff)) return false;
    if (v == 0x09 || v == 0x0a || (v >= 0x20 && v <= 0x7e)) return false;
    *value = v;
    return true;
}

void put_utf8(Buf *b, uint32_t cp) {
    if (cp < 0x80) {
        buf_putc(b, (char)cp);
    } else if (cp < 0x800) {
        buf_putc(b, (char)(0xc0 | (cp >> 6)));
        buf_putc(b, (char)(0x80 | (cp & 0x3f)));
    } else if (cp < 0x10000) {
        buf_putc(b, (char)(0xe0 | (cp >> 12)));
        buf_putc(b, (char)(0x80 | ((cp >> 6) & 0x3f)));
        buf_putc(b, (char)(0x80 | (cp & 0x3f)));
    } else {
        buf_putc(b, (char)(0xf0 | (cp >> 18)));
        buf_putc(b, (char)(0x80 | ((cp >> 12) & 0x3f)));
        buf_putc(b, (char)(0x80 | ((cp >> 6) & 0x3f)));
        buf_putc(b, (char)(0x80 | (cp & 0x3f)));
    }
}

typedef struct {
    uint32_t *c;
    size_t n, cap;
} Cps;

static void cps_push(Cps *v, uint32_t c) {
    if (v->n == v->cap) {
        size_t cap = v->cap ? v->cap * 2 : 64;
        uint32_t *nc = xalloc(sizeof(uint32_t) * cap);
        if (v->n) memcpy(nc, v->c, sizeof(uint32_t) * v->n);
        v->c = nc;
        v->cap = cap;
    }
    v->c[v->n++] = c;
}

/* string  "(?:[\x20\x21\x23-\x5b\x5d-\x7e]|\\[nt\\"]|\\u\{UHEX\})*"
 * Decodes into *value (UTF-8) and *cps (code points). */
static size_t match_string(const Text *t, size_t i, Buf *value, Cps *cps) {
    if (at(t, i) != '"') return 0;
    size_t j = i + 1;
    for (;;) {
        uint32_t c = at(t, j);
        if (c == '"') return j + 1 - i;
        if (c >= 0x20 && c <= 0x7e && c != '\\') {
            buf_putc(value, (char)c);
            cps_push(cps, c);
            j++;
        } else if (c == '\\') {
            uint32_t e = at(t, j + 1);
            uint32_t d = e == 'n' ? '\n' : e == 't' ? '\t' : e;
            if (e == 'n' || e == 't' || e == '\\' || e == '"') {
                buf_putc(value, (char)d);
                cps_push(cps, d);
            }
            else if (e == 'u' && at(t, j + 2) == '{') {
                size_t k = j + 3;
                while (is_hex(at(t, k))) k++;
                uint32_t cp;
                if (at(t, k) != '}' || !uhex_ok(t, j + 3, k, &cp)) return 0;
                put_utf8(value, cp);
                cps_push(cps, cp);
                j = k + 1;
                continue;
            } else {
                return 0;
            }
            j += 2;
        } else {
            return 0;
        }
    }
}

/* punct  \.\.|_(?![A-Za-z0-9_])|=(?!=)|[()\[\]{},:;.?] */
/* punct  _(?![A-Za-z0-9_])|=(?!=)|\.(?!\.)|[(),:;] */
static size_t match_punct(const Text *t, size_t i, TokKind *kind) {
    uint32_t c = at(t, i);
    if (c == '_') {
        if (is_word(at(t, i + 1))) return 0;
        *kind = T_UNDERSCORE;
        return 1;
    }
    if (c == '=') {
        if (at(t, i + 1) == '=') return 0;
        *kind = T_ASSIGN;
        return 1;
    }
    if (c == '.') {
        if (at(t, i + 1) == '.') return 0;
        *kind = T_DOT;
        return 1;
    }
    switch (c) {
    case '(': *kind = T_LPAREN; return 1;
    case ')': *kind = T_RPAREN; return 1;
    case ',': *kind = T_COMMA; return 1;
    case ':': *kind = T_COLON; return 1;
    case ';': *kind = T_SEMI; return 1;
    default: return 0;
    }
}

/* elseif  else if(?![A-Za-z0-9_]) */
static size_t match_elseif(const Text *t, size_t i) {
    static const char word[] = "else if";
    for (size_t k = 0; k < 7; k++) {
        if (at(t, i + k) != (uint32_t)word[k]) return 0;
    }
    return is_word(at(t, i + 7)) ? 0 : 7;
}

static const struct {
    const char *word;
    TokKind kind;
} KEYWORDS[] = {
    {"function", T_FN}, {"takes", T_TAKES}, {"returns", T_RETURNS}, {"fails", T_FAILS}, {"let", T_LET},
    {"mutable", T_VAR}, {"set", T_SET}, {"to", T_TO}, {"if", T_IF}, {"then", T_THEN}, {"else", T_ELSE},
    {"while", T_WHILE}, {"do", T_DO}, {"for", T_FOR}, {"in", T_IN}, {"match", T_MATCH}, {"when", T_WHEN},
    {"end", T_END}, {"break", T_BREAK}, {"continue", T_CONTINUE}, {"return", T_RETURN}, {"fail", T_FAIL},
    {"true", T_TRUE}, {"false", T_FALSE}, {"none", T_NONE}, {"some", T_SOME}, {"public", T_PUB},
    {"use", T_USE}, {"struct", T_STRUCT}, {"choice", T_ENUM}, {"constant", T_CONST}, {"inout", T_INOUT},
    {"sink", T_SINK}, {"test", T_TEST}, {"convert", T_CONVERT}, {"truncate", T_TRUNCATE},
    {"bitcast", T_BITCAST}, {"as", T_AS}, {"array", T_ARRAY}, {"slice", T_SLICE}, {"optional", T_OPTIONAL},
    {"of", T_OF}, {"at", T_AT}, {"from", T_FROM},
};

static char *ascii_text(const Text *t, size_t i, size_t n) {
    char *s = xalloc(n + 1);
    for (size_t k = 0; k < n; k++) s[k] = (char)at(t, i + k);
    return s;
}

/* ---- errors when no pattern matches ------------------------------------ */

static bool is_upper(uint32_t c) { return c >= 'A' && c <= 'Z'; }
static bool is_alnum(uint32_t c) { return is_lower(c) || is_upper(c) || is_digit(c); }

/* The longest run at i of [0-9A-Za-z_] (plus '.' when dots is set). */
static char *run_at(const Text *t, size_t i, bool dots) {
    size_t j = i;
    while (is_alnum(at(t, j)) || at(t, j) == '_' || (dots && at(t, j) == '.')) j++;
    return ascii_text(t, i, j - i);
}

static char *lowercase(const char *s) {
    char *r = xstrndup(s, strlen(s));
    for (char *p = r; *p; p++) {
        if (*p >= 'A' && *p <= 'Z') *p = (char)(*p - 'A' + 'a');
    }
    return r;
}

/* Does s, as a whole, match the int pattern? */
static bool whole_int(const char *s) {
    size_t n = strlen(s);
    uint32_t *cps = xalloc(sizeof(uint32_t) * (n + 1));
    for (size_t k = 0; k < n; k++) cps[k] = (unsigned char)s[k];
    Text t = {cps, n};
    return match_int(&t, 0) == n;
}

static _Noreturn void bad_number(const Text *t, size_t i, Pos pos) {
    char *run = run_at(t, i, true);
    char *lower = lowercase(run);
    if (run[0] == '0' && run[1] >= '0' && run[1] <= '9') {
        const char *stripped = run;
        while (*stripped == '0') stripped++;
        if (!*stripped) stripped = "0";
        fail("bad_number", pos, "bad_number.leading_zero", "run", run, "stripped", stripped, NULL);
    }
    if (run[0] == '0' && (run[1] == 'X' || run[1] == 'O' || run[1] == 'B'))
        fail("bad_number", pos, "bad_number.uppercase_prefix", "lower", lower, NULL);
    if (run[0] == '0' && run[1] == 'x') {
        if (whole_int(lower)) fail("bad_number", pos, "bad_number.uppercase_hex", "run", run, "lower", lower, NULL);
        fail("bad_number", pos, "bad_number.hex", "run", run, NULL);
    }
    if (run[0] == '0' && run[1] == 'o') fail("bad_number", pos, "bad_number.octal", "run", run, NULL);
    if (run[0] == '0' && run[1] == 'b') fail("bad_number", pos, "bad_number.binary", "run", run, NULL);
    char *dot = strchr(run, '.');
    if (dot) fail("bad_number", pos, "bad_number.decimal_point", "run", run, "before", xstrndup(run, (size_t)(dot - run)), NULL);
    fail("bad_number", pos, "bad_number.letters", "run", run, NULL);
}

static _Noreturn void bad_identifier(const Text *t, size_t i, Pos pos) {
    char *run = run_at(t, i, false);
    size_t len = strlen(run);
    const char *trimmed = run;
    while (*trimmed == '_') trimmed++;
    size_t tlen = strlen(trimmed);
    while (tlen && trimmed[tlen - 1] == '_') tlen--;
    char *trim = xstrndup(trimmed, tlen);
    Buf collapsed = {0};
    buf_puts(&collapsed, "");
    for (size_t k = 0; k < tlen; k++) {
        if (trim[k] == '_' && k && trim[k - 1] == '_') continue;
        buf_putc(&collapsed, trim[k]);
    }
    bool upper = false, alnum = false;
    for (size_t k = 0; k < len; k++) {
        if (run[k] >= 'A' && run[k] <= 'Z') upper = true;
        if (run[k] != '_') alnum = true;
    }
    if (upper) fail("bad_identifier", pos, "bad_identifier.uppercase", "run", run, "lower", lowercase(run), NULL);
    if (run[0] == '_' && alnum) fail("bad_identifier", pos, "bad_identifier.leading_underscore", "run", run, "trimmed", trim, NULL);
    if (!alnum && len >= 2) fail("bad_identifier", pos, "bad_identifier.underscores", "run", run, NULL);
    if (len == 1) fail("bad_identifier", pos, "bad_identifier.too_short", "run", run, NULL);
    if (len > 31) fail("bad_identifier", pos, "bad_identifier.too_long", "len", strf("%zu", len), NULL);
    if (strstr(run, "__")) fail("bad_identifier", pos, "bad_identifier.double_underscore", "run", run, "collapsed", collapsed.data, NULL);
    fail("bad_identifier", pos, "bad_identifier.trailing_underscore", "run", run, "trimmed", trim, NULL);
}

static char *utf8_of(uint32_t cp) {
    Buf b = {0};
    put_utf8(&b, cp);
    return b.data;
}

/* The string at i did not match: scan it for the first problem. */
static _Noreturn void bad_string(const Text *t, size_t i, Pos pos) {
    for (size_t j = i + 1;; j++) {
        uint32_t c = at(t, j);
        if (j >= t->len || c == '\n') fail("bad_string", pos, "bad_string.unclosed", NULL);
        if (c == '"') break;
        if (c >= 0x80) fail("bad_string", pos, "bad_string.non_ascii", "c", utf8_of(c), "hex", hex_lower(c), NULL);
        if (c == '\t') fail("bad_string", pos, "bad_string.tab", NULL);
        if (c < 0x20 || c == 0x7f) fail("bad_string", pos, "bad_string.control", "U", u_plus(c), "hex", hex_lower(c), NULL);
        if (c != '\\') continue;
        uint32_t e = at(t, j + 1);
        if (j + 1 >= t->len || e == '\n') fail("bad_string", pos, "bad_string.unclosed", NULL);
        if (e == 'n' || e == 't' || e == '\\' || e == '"') {
            j++;
            continue;
        }
        if (e < 0x20 || e > 0x7e) continue; /* the next character reports itself */
        if (e != 'u') fail("bad_string", pos, "bad_string.unknown_escape", "c", utf8_of(e), NULL);
        if (at(t, j + 2) != '{') fail("bad_string", pos, "bad_string.escape_no_brace", NULL);
        size_t k = j + 3;
        while (is_hex(at(t, k)) || (at(t, k) >= 'A' && at(t, k) <= 'F')) k++;
        if (k == j + 3 || at(t, k) != '}') fail("bad_string", pos, "bad_string.escape_no_digits", NULL);
        char *digits = ascii_text(t, j + 3, k - (j + 3));
        char *lower = lowercase(digits);
        if (strcmp(digits, lower) != 0)
            fail("bad_string", pos, "bad_string.escape_uppercase", "digits", digits, "lower", lower, NULL);
        const char *hex = digits;
        while (hex[0] == '0' && hex[1]) hex++;
        if (digits[0] == '0' && digits[1])
            fail("bad_string", pos, "bad_string.escape_leading_zero", "digits", digits, "hex", hex, NULL);
        if (strlen(hex) > 6) fail("bad_string", pos, "bad_string.escape_too_big", "hex", hex, NULL);
        uint32_t v = 0;
        for (const char *p = hex; *p; p++) v = v * 16 + (uint32_t)(*p <= '9' ? *p - '0' : *p - 'a' + 10);
        if (v == 0x22) fail("bad_string", pos, "bad_string.escape_quote", NULL);
        if (v == 0x5c) fail("bad_string", pos, "bad_string.escape_backslash", NULL);
        if (v >= 0x20 && v <= 0x7e) fail("bad_string", pos, "bad_string.escape_printable", "hex", hex, "c", utf8_of(v), NULL);
        if (v == 0x9) fail("bad_string", pos, "bad_string.escape_tab", NULL);
        if (v == 0xa) fail("bad_string", pos, "bad_string.escape_newline", NULL);
        if (v >= 0xd800 && v <= 0xdfff) fail("bad_string", pos, "bad_string.escape_surrogate", "hex", hex, NULL);
        if (v > 0x10ffff) fail("bad_string", pos, "bad_string.escape_too_big", "hex", hex, NULL);
        j = k;
    }
    /* Not reached: a string with no problem matches the string pattern. */
    fail("bad_string", pos, "bad_string.unclosed", NULL);
}

/* The table "When no pattern matches", with MESSAGES.md's entries. */
static _Noreturn void no_match(const Text *t, size_t i, Pos pos) {
    uint32_t c = at(t, i);
    if (c == '\t') fail("bad_whitespace", pos, "bad_whitespace.tab", NULL);
    if (c == '\r') fail("bad_whitespace", pos, "bad_whitespace.carriage_return", NULL);
    if (c >= 0x80) fail("illegal_character", pos, "illegal_character.non_ascii", "U", u_plus(c), "hex", hex_lower(c), NULL);
    if (c < 0x20 || c == 0x7f) fail("illegal_character", pos, "illegal_character.control", "U", u_plus(c), NULL);
    char ch[2] = {(char)c, '\0'};
    switch (c) {
    case '+': fail("ascii_operator", pos, "ascii_operator.plus", NULL);
    case '-': fail("ascii_operator", pos, "ascii_operator.minus", NULL);
    case '*': fail("ascii_operator", pos, "ascii_operator.star", NULL);
    case '/': fail("ascii_operator", pos, "ascii_operator.slash", NULL);
    case '%': fail("ascii_operator", pos, "ascii_operator.percent", NULL);
    case '<': fail("ascii_operator", pos, "ascii_operator.less", NULL);
    case '>': fail("ascii_operator", pos, "ascii_operator.greater", NULL);
    case '!': fail("ascii_operator", pos, "ascii_operator.bang", NULL);
    case '&': fail("ascii_operator", pos, "ascii_operator.ampersand", NULL);
    case '|': fail("ascii_operator", pos, "ascii_operator.bar", NULL);
    case '^': case '~': fail("ascii_operator", pos, "ascii_operator.bits", "ch", ch, NULL);
    case '\'': fail("ascii_operator", pos, "ascii_operator.quote", NULL);
    case '#': fail("ascii_operator", pos, "ascii_operator.hash", NULL);
    case '@': case '$': case '\\': case '`': fail("ascii_operator", pos, "ascii_operator.other", "ch", ch, NULL);
    case '[': case ']': fail("ascii_operator", pos, "ascii_operator.bracket", "ch", ch, NULL);
    case '{': case '}': fail("ascii_operator", pos, "ascii_operator.brace", "ch", ch, NULL);
    case '?': fail("ascii_operator", pos, "ascii_operator.question", NULL);
    case '.':
        if (at(t, i + 1) == '.') fail("ascii_operator", pos, "ascii_operator.dot_dot", NULL);
        break;
    case '=':
        if (at(t, i + 1) == '=') fail("ascii_operator", pos, "ascii_operator.equal_equal", NULL);
        break;
    default:
        break;
    }
    if (is_digit(c)) bad_number(t, i, pos);
    if (is_alnum(c) || c == '_') bad_identifier(t, i, pos);
    if (c == '"') bad_string(t, i, pos);
    /* Every printable character is covered above. */
    fail("illegal_character", pos, "illegal_character.control", "U", u_plus(c), NULL);
}

bool no_space_between(TokKind a, TokKind b) {
    if (b == T_COMMA || b == T_SEMI || b == T_COLON || b == T_RPAREN || b == T_DOT) return true;
    if (a == T_LPAREN || a == T_DOT) return true;
    return b == T_LPAREN && (a == T_IDENT || a == T_ARRAY);
}

/* ${found} for a token, MESSAGES.md section 3 */
static const char *token_found(const Token *t) {
    if (t->kind == T_STRING) return "a string";
    return ticked(t->text);
}

Token *lex(const Source *src, int file, int *count) {
    (void)file;
    Text t = {src->cps, src->len};
    Vec *toks = xalloc(sizeof(Vec)); /* not a local: setjmp */
    size_t i = 0;
    Token *volatile prev = NULL; /* only read before a jump */
    volatile int prev_end = 0;   /* the column just after prev */
    jmp_buf jb;
    if (setjmp(jb)) {
        /* A lexing error: it becomes a token, so a syntax error at an
         * earlier position is still found first. */
        g_catch = NULL;
        Token *tok = xalloc(sizeof *tok);
        tok->kind = T_ERROR;
        tok->err = xalloc(sizeof(Diag));
        *tok->err = g_caught;
        tok->pos = g_caught.pos;
        tok->text = "";
        vec_push(toks, tok);
        goto done;
    }
    g_catch = &jb;
    while (i < t.len) {
        Pos pos = src->pos[i];
        size_t n;
        if ((n = match_space(&t, i))) {
            i += n;
            continue;
        }
        if ((n = match_comment(&t, i))) {
            /* a comment after a token on its line: exactly one space before it */
            if (prev && prev->pos.line == pos.line && pos.col - prev_end != 1)
                fail("bad_layout", pos, "bad_layout.one_space", "found", "`//`", NULL);
            i += n;
            continue;
        }
        Token *tok = xalloc(sizeof *tok);
        tok->pos = pos;
        Buf value = {0};
        Cps cps = {0};
        TokKind punct;
        if ((n = match_float(&t, i))) {
            tok->kind = T_FLOAT;
            tok->text = ascii_text(&t, i, n);
        } else if ((n = match_int(&t, i))) {
            tok->kind = T_INT;
            tok->text = ascii_text(&t, i, n);
        } else if ((n = match_elseif(&t, i))) {
            tok->kind = T_ELSEIF;
            tok->text = "else if";
        } else if ((n = match_ident(&t, i))) {
            tok->kind = T_IDENT;
            tok->text = ascii_text(&t, i, n);
            for (size_t k = 0; k < sizeof KEYWORDS / sizeof KEYWORDS[0]; k++) {
                if (strcmp(tok->text, KEYWORDS[k].word) == 0) tok->kind = KEYWORDS[k].kind;
            }
        } else if ((n = match_string(&t, i, &value, &cps))) {
            long bad = nfc_report_index(cps.c, cps.n);
            if (bad >= 0) fail("bad_string", pos, "bad_string.not_nfc", "U", u_plus(cps.c[bad]), NULL);
            tok->kind = T_STRING;
            tok->bytes = buf_str(&value);
            tok->nbytes = value.len;
            tok->text = ascii_text(&t, i, n); /* as written: ASCII, since non-ASCII is escaped */
        } else if ((n = match_punct(&t, i, &punct))) {
            tok->kind = punct;
            tok->text = ascii_text(&t, i, n);
        } else {
            no_match(&t, i, pos);
        }
        /* SPEC.md section 3, spacing */
        if (prev && prev->pos.line == pos.line) {
            int gap = pos.col - prev_end;
            bool none = no_space_between(prev->kind, tok->kind);
            if (none && gap != 0) fail("bad_layout", pos, "bad_layout.no_space", "found", token_found(tok), NULL);
            if (!none && gap != 1) fail("bad_layout", pos, "bad_layout.one_space", "found", token_found(tok), NULL);
        }
        tok->first = !prev || prev->pos.line != pos.line;
        vec_push(toks, tok);
        prev = tok;
        prev_end = pos.col + (int)n;
        i += n;
    }
    g_catch = NULL;
    Token *eof;
done:
    eof = xalloc(sizeof *eof);
    eof->kind = T_EOF;
    eof->pos = src->end;
    eof->text = "";
    vec_push(toks, eof);

    Token *out = xalloc(sizeof(Token) * (size_t)toks->len);
    for (int k = 0; k < toks->len; k++) out[k] = *(Token *)toks->items[k];
    *count = toks->len;
    return out;
}
