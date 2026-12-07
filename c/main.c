/* The compiler interface (SPEC.md section 1) and packages (section 12).
 *
 *   motlc INPUT.motl -o OUTPUT.c
 *   motlc build PACKAGE_DIR -o OUTPUT.c
 *   motlc test INPUT.motl|PACKAGE_DIR -o OUTPUT.c */
#include "builtins.h"

#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <sys/stat.h>

static _Noreturn void usage(void) {
    fputs("usage: motlc INPUT.motl -o OUTPUT.c\n"
          "       motlc build PACKAGE_DIR -o OUTPUT.c\n"
          "       motlc test INPUT.motl|PACKAGE_DIR -o OUTPUT.c\n",
          stderr);
    exit(2);
}

static bool is_dir(const char *path) {
    struct stat st;
    return stat(path, &st) == 0 && S_ISDIR(st.st_mode);
}

static char *join(const char *dir, const char *rel) {
    size_t n = strlen(dir);
    if (n && dir[n - 1] == '/') return strf("%s%s", dir, rel);
    return strf("%s/%s", dir, rel);
}

/* ---- motl.toml (section 12.1) -------------------------------------------- */

static bool ident_ok(const char *s, size_t n) {
    if (n < 2 || n > 31 || !(s[0] >= 'a' && s[0] <= 'z')) return false;
    for (size_t k = 0; k < n; k++) {
        char c = s[k];
        bool lower = c >= 'a' && c <= 'z', digit = c >= '0' && c <= '9';
        if (c == '_') {
            if (k + 1 == n || s[k + 1] == '_') return false;
        } else if (!lower && !digit) {
            return false;
        }
    }
    return true;
}

static bool is_keyword_word(const char *s) {
    static const char *const kws[] = {"function", "takes", "returns", "fails", "let", "mutable", "set", "to", "if",
                                      "then", "else", "while", "do", "for", "in", "match", "when", "end", "break",
                                      "continue", "return", "fail", "true", "false", "none", "some", "public", "use",
                                      "struct", "choice", "constant", "inout", "sink", "test", "convert", "truncate",
                                      "bitcast", "as", "array", "slice", "optional", "of", "at", "from", NULL};
    for (int k = 0; kws[k]; k++) {
        if (strcmp(kws[k], s) == 0) return true;
    }
    return false;
}

/* The lexicons value: [] or ["a", "b"] (section 12.1). */
static void read_lexicons(const char *value, Pos vp) {
    size_t n = strlen(value);
    bool ok = n >= 2 && value[0] == '[' && value[n - 1] == ']';
    size_t k = 1;
    int starts[64], ends[64], count = 0;
    if (ok && n > 2) {
        for (;;) {
            if (value[k] != '"' || count == 64) { ok = false; break; }
            size_t s = ++k;
            while (k < n - 1 && ((value[k] >= 'a' && value[k] <= 'z') || (value[k] >= '0' && value[k] <= '9'))) k++;
            if (k == s || !(value[s] >= 'a' && value[s] <= 'z') || value[k] != '"') { ok = false; break; }
            starts[count] = (int)s;
            ends[count++] = (int)k;
            k++;
            if (k == n - 1) break;
            if (value[k] != ',' || value[k + 1] != ' ') { ok = false; break; }
            k += 2;
        }
    }
    if (!ok) fail("bad_config", vp, "bad_config.lexicons", NULL);
    for (int j = 0; j < count; j++) {
        char *lex = xstrndup(value + starts[j], (size_t)(ends[j] - starts[j]));
        Pos at = vp;
        at.col += starts[j] - 1;
        int found = -1;
        for (int q = 1; q < NLEXICONS; q++) {
            if (strcmp(LEXICON_NAMES[q], lex) == 0) found = q;
        }
        if (found < 0) fail("bad_config", at, "bad_config.unknown_lexicon", "lexicon", lex, NULL);
        for (int q = 0; q < j; q++) {
            if (ends[q] - starts[q] == ends[j] - starts[j] && memcmp(value + starts[q], lex, strlen(lex)) == 0)
                fail("bad_config", at, "bad_config.duplicate_lexicon", "lexicon", lex, NULL);
        }
        use_lexicon(found);
    }
}

/* glossary.txt (section 12.3), if there is one. */
static void read_glossary(const char *dir) {
    int f = add_file("glossary.txt", join(dir, "glossary.txt"));
    Source src;
    if (!load_source(f, &src, true)) return;
    for (size_t k = 0; k < src.len; k++) {
        if (src.cps[k] == '\t') fail("bad_whitespace", src.pos[k], "bad_whitespace.tab", NULL);
        if (src.cps[k] == '\r') fail("bad_whitespace", src.pos[k], "bad_whitespace.carriage_return", NULL);
    }
    Vec words = {0}; /* char * */
    Vec lines = {0}; /* line numbers, as intptr_t */
    size_t i = 0;
    while (i < src.len) {
        size_t j = i;
        while (j < src.len && src.cps[j] != '\n') j++;
        Pos lp = src.pos[i];
        size_t n = j - i;
        const uint32_t *c = src.cps + i;
        i = j + 1;
        if (n == 0 || c[0] == '#') continue;
        size_t w = 0;
        while (w < n && ((c[w] >= 'a' && c[w] <= 'z') || (c[w] >= '0' && c[w] <= '9'))) w++;
        if (w == 0 || w > 31 || !(c[0] >= 'a' && c[0] <= 'z') || w + 2 >= n + 0 || c[w] != ':' || c[w + 1] != ' ' ||
            c[w + 2] == ' ')
            fail("bad_config", lp, "bad_config.glossary_line", NULL);
        char *word = xalloc(w + 1);
        for (size_t k = 0; k < w; k++) word[k] = (char)c[k];
        int lex = lexicon_of(word);
        if (lex >= 0) fail("bad_config", lp, "bad_config.glossary_known", "word", word, "lexicon", LEXICON_NAMES[lex], NULL);
        for (int k = 0; k < words.len; k++) {
            if (strcmp(words.items[k], word) == 0)
                fail("bad_config", lp, "bad_config.glossary_duplicate", "word", word, "line",
                     strf("%d", (int)(intptr_t)lines.items[k]), NULL);
        }
        vec_push(&words, word);
        vec_push(&lines, (void *)(intptr_t)lp.line);
        add_glossary_word(word);
    }
}

/* unknown_word for the package name or a module name. */
static void check_name_words(const char *name, Pos at) {
    const char *key, *lexicon;
    char *word = first_non_word(name, &key, &lexicon);
    if (!word) return;
    if (lexicon) fail("unknown_word", at, key, "word", word, "lexicon", lexicon, NULL);
    fail("unknown_word", at, key, "word", word, NULL);
}

static bool read_config(const char *dir, bool build, char **name, Pos *name_pos) {
    int f = add_file("motl.toml", join(dir, "motl.toml"));
    Source src;
    Pos start = {1, 1, f};
    if (!load_source(f, &src, true)) fail("bad_config", start, "bad_config.missing", NULL);
    static const char *const keys[] = {"name", "kind", "stack_budget", "lexicons"};
    int next = 0;
    bool library = false;
    Pos kind_pos = start;
    size_t i = 0;
    while (i < src.len) {
        size_t j = i;
        while (j < src.len && src.cps[j] != '\n') j++;
        Pos lp = src.pos[i];
        /* the line as ASCII (other characters can't be part of a valid line) */
        char *text = xalloc(j - i + 1);
        bool ascii = true;
        for (size_t k = i; k < j; k++) {
            if (src.cps[k] >= 0x80) ascii = false;
            text[k - i] = (char)(src.cps[k] < 0x80 ? src.cps[k] : '?');
        }
        size_t n = j - i;
        i = j + 1;
        if (n == 0 || text[0] == '#') continue;
        char *eq = strstr(text, " = ");
        if (!eq || eq == text || strchr(text, ' ') != eq || eq[3] == '\0' || eq[3] == ' ' || !ascii)
            fail("bad_config", lp, "bad_config.line", NULL);
        char *key = xstrndup(text, (size_t)(eq - text));
        char *value = eq + 3;
        size_t vlen = strlen(value);
        Pos vp = lp;
        vp.col += (int)(eq - text) + 3;
        int which = -1;
        for (int k = 0; k < 4; k++) {
            if (strcmp(keys[k], key) == 0) which = k;
        }
        if (which < 0) fail("bad_config", lp, "bad_config.unknown_key", "key", key, NULL);
        if (next == 4) fail("bad_config", lp, "bad_config.line", NULL);
        if (which != next) fail("bad_config", lp, "bad_config.order", "expected_key", keys[next], "key", key, NULL);
        next++;
        if (which == 0) {
            if (vlen < 2 || value[0] != '"' || value[vlen - 1] != '"' || !ident_ok(value + 1, vlen - 2))
                fail("bad_config", vp, "bad_config.name", NULL);
            *name = xstrndup(value + 1, vlen - 2);
            *name_pos = vp;
            name_pos->col++;
        } else if (which == 1) {
            kind_pos = vp;
            if (strcmp(value, "\"program\"") == 0) library = false;
            else if (strcmp(value, "\"library\"") == 0) library = true;
            else fail("bad_config", vp, "bad_config.kind", NULL);
        } else if (which == 3) {
            read_lexicons(value, vp);
        } else {
            bool ok = vlen > 0 && vlen <= 9 && !(value[0] == '0' && vlen > 1);
            long v = 0;
            for (size_t k = 0; ok && k < vlen; k++) {
                if (value[k] < '0' || value[k] > '9') ok = false;
                else v = v * 10 + (value[k] - '0');
            }
            if (!ok || v < 4096 || v > 67108864) fail("bad_config", vp, "bad_config.budget", NULL);
        }
    }
    if (next < 4) fail("bad_config", src.end, "bad_config.missing_key", "expected_key", keys[next], NULL);
    if (build && library) fail("bad_config", kind_pos, "bad_config.library_build", NULL);
    return !library;
}

/* ---- modules (section 12.2) ---------------------------------------------- */

static void find_modules(const char *root, const char *rel, Vec *out) {
    char *path = rel[0] ? join(root, rel) : (char *)root;
    DIR *d = opendir(path);
    if (!d) return;
    struct dirent *ent;
    while ((ent = readdir(d))) {
        const char *name = ent->d_name;
        if (strcmp(name, ".") == 0 || strcmp(name, "..") == 0) continue;
        char *sub = rel[0] ? strf("%s/%s", rel, name) : xstrdup(name);
        char *full = join(root, sub);
        struct stat st;
        if (stat(full, &st) != 0) continue;
        if (S_ISDIR(st.st_mode)) {
            find_modules(root, sub, out);
        } else if (S_ISREG(st.st_mode)) {
            size_t n = strlen(sub);
            if (n > 5 && strcmp(sub + n - 5, ".motl") == 0) vec_push(out, sub);
        }
    }
    closedir(d);
}

static int cmp_str(const void *a, const void *b) {
    return strcmp(*(char *const *)a, *(char *const *)b);
}

typedef struct {
    char *modpath;
    char *rel;
} ModFile;

static int cmp_mod(const void *a, const void *b) {
    return strcmp((*(ModFile *const *)a)->modpath, (*(ModFile *const *)b)->modpath);
}

static Module *load_module(const char *modpath, int file) {
    Module *m = xalloc(sizeof *m);
    m->path = xstrdup(modpath);
    const char *dot = strrchr(modpath, '.');
    m->last = xstrdup(dot ? dot + 1 : modpath);
    if (strcmp(modpath, "main") == 0) {
        m->cprefix = "m_";
    } else {
        Buf b = {0};
        buf_puts(&b, "m_");
        for (const char *p = modpath; *p; p++) {
            if (*p == '.') buf_puts(&b, "__");
            else buf_putc(&b, *p);
        }
        buf_puts(&b, "__");
        m->cprefix = buf_str(&b);
    }
    m->file = file;
    return m;
}

static void parse_file(Module *m) {
    load_source(m->file, &m->src, false);
    int ntoks;
    Token *toks = lex(&m->src, m->file, &ntoks);
    parse_module(m, toks, ntoks);
    m->end = m->src.end;
}

int main(int argc, char **argv) {
    const char *mode = NULL, *input, *output;
    if (argc == 4 && strcmp(argv[2], "-o") == 0) {
        input = argv[1];
        output = argv[3];
    } else if (argc == 5 && (strcmp(argv[1], "build") == 0 || strcmp(argv[1], "test") == 0) &&
               strcmp(argv[3], "-o") == 0) {
        mode = argv[1];
        input = argv[2];
        output = argv[4];
    } else {
        usage();
    }
    init_types();
    init_builtins();
    Program *p = xalloc(sizeof *p);
    p->test_mode = mode && strcmp(mode, "test") == 0;
    bool package = (mode && strcmp(mode, "build") == 0) || (p->test_mode && is_dir(input));
    Vec mods = {0};
    if (!package) {
        if (is_dir(input)) usage();
        words_single_file();
        int f = add_file(input, input);
        Module *m = load_module("main", f);
        parse_file(m);
        vec_push(&mods, m);
        p->single = true;
        p->program = true;
        p->main = m;
        p->main_missing_pos = m->end;
    } else {
        if (!is_dir(input)) usage();
        g_package = true;
        char *pkg_name = NULL;
        Pos pkg_name_pos = {1, 1, 0};
        p->program = read_config(input, !p->test_mode, &pkg_name, &pkg_name_pos);
        read_glossary(input);
        check_name_words(pkg_name, pkg_name_pos);
        char *src_dir = join(input, "src");
        Vec files = {0};
        find_modules(src_dir, "", &files);
        qsort(files.items, (size_t)files.len, sizeof(void *), cmp_str);
        ModFile **mf = xalloc(sizeof(ModFile *) * (size_t)(files.len + 1));
        for (int k = 0; k < files.len; k++) {
            char *rel = files.items[k];
            mf[k] = xalloc(sizeof(ModFile));
            mf[k]->rel = rel;
            char *mp = xstrndup(rel, strlen(rel) - 5);
            for (char *q = mp; *q; q++) {
                if (*q == '/') *q = '.';
            }
            mf[k]->modpath = mp;
        }
        qsort(mf, (size_t)files.len, sizeof(ModFile *), cmp_mod);
        /* module names, in module order */
        int *fids = xalloc(sizeof(int) * (size_t)(files.len + 1));
        for (int k = 0; k < files.len; k++) {
            fids[k] = add_file(strf("src/%s", mf[k]->rel), join(src_dir, mf[k]->rel));
            const char *s = mf[k]->modpath;
            while (*s) {
                const char *e = strchr(s, '.');
                size_t n = e ? (size_t)(e - s) : strlen(s);
                char *part = xstrndup(s, n);
                if (!ident_ok(part, n) || is_keyword_word(part)) {
                    Pos at = {1, 1, fids[k]};
                    fail("bad_module_name", at, "bad_module_name", "part", part, NULL);
                }
                s += n;
                if (*s == '.') s++;
            }
            s = mf[k]->modpath;
            while (*s) {
                const char *e = strchr(s, '.');
                size_t n = e ? (size_t)(e - s) : strlen(s);
                Pos at = {1, 1, fids[k]};
                check_name_words(xstrndup(s, n), at);
                s += n;
                if (*s == '.') s++;
            }
        }
        for (int k = 0; k < files.len; k++) {
            Module *m = load_module(mf[k]->modpath, fids[k]);
            parse_file(m);
            vec_push(&mods, m);
            if (strcmp(m->path, "main") == 0) {
                p->main = m;
                p->main_missing_pos = m->end;
            }
        }
        if (!p->main) {
            Pos at = {1, 1, 0};
            p->main_missing_pos = at;
        }
    }
    p->mods = (Module **)mods.items;
    p->nmods = mods.len;
    Vec tests = {0};
    for (int m = 0; m < p->nmods; m++) {
        for (int k = 0; k < p->mods[m]->nitems; k++) {
            Item *it = p->mods[m]->items[k];
            if (it->kind == IT_TEST) {
                it->test_index = tests.len;
                vec_push(&tests, it);
            }
        }
    }
    p->tests = (Item **)tests.items;
    p->ntests = tests.len;

    check_program(p);
    Buf out = {0};
    emit_program(p, &out);

    FILE *f = fopen(output, "wb");
    if (!f || fwrite(out.data, 1, out.len, f) != out.len || fclose(f) != 0) {
        fprintf(stderr, "motlc: cannot write %s\n", output);
        return 2;
    }
    arena_free_all();
    return 0;
}
