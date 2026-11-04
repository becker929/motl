/* motlc INPUT.motl -o OUTPUT.c  (SPEC.md section 1) */
#include "common.h"

#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 4 || strcmp(argv[2], "-o") != 0) {
        fputs("usage: motlc INPUT.motl -o OUTPUT.c\n", stderr);
        return 2;
    }

    Source src;
    load_source(argv[1], &src);
    int ntoks;
    Token *toks = lex(&src, &ntoks);
    Program *prog = parse(toks, ntoks);
    check(prog, src.end);
    Buf out = {0};
    emit(prog, &out);

    FILE *f = fopen(argv[3], "wb");
    if (!f || fwrite(out.data, 1, out.len, f) != out.len || fclose(f) != 0) {
        fprintf(stderr, "motlc: cannot write %s\n", argv[3]);
        return 2;
    }
    arena_free_all();
    return 0;
}
