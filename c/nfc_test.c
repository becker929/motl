/* Tests nfc.c against unicode/nfc_tests.txt: `make nfc-test`. Each line is
 * NFC or NOT, then code points in hex. */
#include "common.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    FILE *f = fopen(argv[1], "r");
    if (!f) return 2;
    char line[4096];
    int n = 0, bad = 0;
    while (fgets(line, sizeof line, f)) {
        if (strlen(line) < 4) continue;
        bool want = strncmp(line, "NFC", 3) == 0;
        uint32_t cps[512];
        size_t m = 0;
        char *p = line + 3;
        for (;;) {
            char *end;
            unsigned long v = strtoul(p, &end, 16);
            if (end == p) break;
            cps[m++] = (uint32_t)v;
            p = end;
        }
        bool got = nfc_first_change(cps, m) < 0;
        n++;
        if (got != want) {
            bad++;
            printf("wrong: %s", line);
        }
    }
    fclose(f);
    printf("%d lines, %d wrong\n", n, bad);
    arena_free_all();
    return bad != 0;
}
