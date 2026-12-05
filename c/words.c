/* Names made of words (SPEC.md section 7.5). */
#include "common.h"

#include <stdlib.h>
#include <string.h>

static bool single_file;
static bool used[64];
static Vec glossary; /* char * */

static int cmp_word(const void *key, const void *entry) {
    return strcmp((const char *)key, ((const LexWord *)entry)->word);
}

int lexicon_of(const char *word) {
    const LexWord *w = bsearch(word, LEXICON_WORDS, (size_t)NLEXWORDS, sizeof(LexWord), cmp_word);
    return w ? w->lexicon : -1;
}

void words_single_file(void) { single_file = true; }

void use_lexicon(int lexicon) { used[lexicon] = true; }

void add_glossary_word(const char *word) { vec_push(&glossary, xstrdup(word)); }

static bool in_glossary(const char *word) {
    for (int k = 0; k < glossary.len; k++) {
        if (strcmp(glossary.items[k], word) == 0) return true;
    }
    return false;
}

static bool all_digits(const char *s) {
    for (; *s; s++) {
        if (*s < '0' || *s > '9') return false;
    }
    return true;
}

static bool one_letter_repeated(const char *s) {
    size_t n = strlen(s);
    if (n < 2 || !(s[0] >= 'a' && s[0] <= 'z')) return false;
    for (size_t k = 1; k < n; k++) {
        if (s[k] != s[0]) return false;
    }
    return true;
}

char *first_non_word(const char *name, const char **key, const char **lexicon) {
    const char *s = name;
    while (*s) {
        const char *e = strchr(s, '_');
        size_t n = e ? (size_t)(e - s) : strlen(s);
        char *part = xstrndup(s, n);
        s += n;
        if (*s == '_') s++;
        if (all_digits(part)) continue;
        int lex = lexicon_of(part);
        if (lex >= 0 && (lex == 0 || single_file || used[lex])) continue;
        if (lex < 0 && !single_file && in_glossary(part)) continue;
        *lexicon = NULL;
        if (lex >= 0) {
            *key = "unknown_word.lexicon";
            *lexicon = LEXICON_NAMES[lex];
        } else if (one_letter_repeated(part)) {
            *key = "unknown_word.repeated";
        } else {
            *key = single_file ? "unknown_word.file" : "unknown_word.package";
        }
        return part;
    }
    return NULL;
}
