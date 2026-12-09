/* The render target (targets/render/README.md), written by hand in plain C
   as a speed baseline for the MotL version. bench/run.py builds both with
   the same flags and times them on the same score.

   It checks less than the brief asks: enough to read good scores. */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum kind { KICK, HAT, PAD };

struct hit {
    uint64_t step;
    enum kind kind;
    double pitch; /* kick: Hz; pad: MIDI note */
    int open;
    uint64_t steps;
    double velocity;
};

static uint64_t rate = 48000, tempo = 120, length = 0;

static uint64_t start_of(uint64_t step) { return step * rate * 15 / tempo; }

static void bad(int line) {
    printf("bad score at line %d\n", line);
    exit(1);
}

static struct hit *read_score(FILE *f, size_t *count) {
    size_t cap = 256, n = 0;
    struct hit *hits = malloc(cap * sizeof *hits);
    char text[1024];
    int line = 0;
    while (fgets(text, sizeof text, f)) {
        char *w[6];
        int words = 0;
        line++;
        text[strcspn(text, "\n")] = 0;
        for (char *p = strtok(text, " "); p && words < 6; p = strtok(NULL, " ")) w[words++] = p;
        if (words == 0 || w[0][0] == '#') continue;
        if (words == 2 && !strcmp(w[0], "rate")) { rate = strtoull(w[1], NULL, 10); continue; }
        if (words == 2 && !strcmp(w[0], "tempo")) { tempo = strtoull(w[1], NULL, 10); continue; }
        if (words == 2 && !strcmp(w[0], "length")) { length = strtoull(w[1], NULL, 10); continue; }
        if (n == cap) hits = realloc(hits, (cap *= 2) * sizeof *hits);
        struct hit *h = &hits[n];
        memset(h, 0, sizeof *h);
        h->step = strtoull(w[0], NULL, 10);
        if (words == 4 && !strcmp(w[1], "kick")) {
            h->kind = KICK, h->pitch = atof(w[2]), h->velocity = atof(w[3]);
        } else if (words == 4 && !strcmp(w[1], "hat")) {
            h->kind = HAT, h->open = !strcmp(w[2], "open"), h->velocity = atof(w[3]);
        } else if (words == 5 && !strcmp(w[1], "pad")) {
            h->kind = PAD, h->pitch = atof(w[2]), h->steps = strtoull(w[3], NULL, 10), h->velocity = atof(w[4]);
        } else {
            bad(line);
        }
        n++;
    }
    *count = n;
    return hits;
}

static void kick(double *mix, uint64_t total, uint64_t start, double pitch, double gain) {
    for (uint64_t n = 0; n < rate / 2 && start + n < total; n++) {
        double t = (double)n / (double)rate;
        double phase = 2.0 * M_PI * (pitch * t + 0.12 * pitch * (1.0 - exp(-t / 0.03)));
        mix[start + n] += gain * exp(-t / 0.08) * sin(phase);
    }
}

static void hat(double *mix, uint64_t total, uint64_t start, int open, double gain, uint64_t stop) {
    uint64_t count = open ? rate / 2 : rate / 10;
    double decay = open ? 0.1 : 0.02;
    if (stop > 0 && stop - start < count) count = stop - start;
    uint32_t x = (uint32_t)start * 2654435761u + 1u;
    if (x == 0) x = 1;
    double last = 0.0;
    for (uint64_t n = 0; n < count && start + n < total; n++) {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        double white = (double)x / 2147483648.0 - 1.0;
        double t = (double)n / (double)rate;
        mix[start + n] += gain * exp(-t / decay) * 0.5 * (white - last);
        last = white;
    }
}

static void pad(double *mix, uint64_t total, uint64_t start, uint64_t hold, double note, double gain) {
    double f = 440.0 * pow(2.0, (note - 69.0) / 12.0);
    double attack = (double)(rate / 4);
    uint64_t release = rate / 2;
    double held = fmin(1.0, (double)hold / attack);
    for (uint64_t n = 0; n < hold + release && start + n < total; n++) {
        double t = (double)n / (double)rate;
        double envelope = n < hold ? fmin(1.0, (double)n / attack) : held * (1.0 - (double)(n - hold) / (double)release);
        double w = 2.0 * M_PI * f * t;
        double tone = sin(w) + sin(1.004 * w) + sin(0.996 * w) + 0.5 * sin(0.5 * w);
        mix[start + n] += gain * envelope * tone;
    }
}

static void put32(unsigned char *p, uint32_t v) {
    p[0] = v & 255, p[1] = (v >> 8) & 255, p[2] = (v >> 16) & 255, p[3] = v >> 24;
}

int main(int argc, char **argv) {
    if (argc != 3) {
        printf("usage: render SCORE OUTPUT\n");
        return 2;
    }
    FILE *f = fopen(argv[1], "r");
    if (!f) {
        printf("can't open the score\n");
        return 1;
    }
    size_t count;
    struct hit *hits = read_score(f, &count);
    fclose(f);
    uint64_t total = start_of(length);
    double *mix = calloc(total ? total : 1, sizeof *mix);
    for (size_t i = 0; i < count; i++) {
        struct hit *h = &hits[i];
        uint64_t start = start_of(h->step);
        if (h->kind == KICK) {
            kick(mix, total, start, h->pitch, 0.6 * h->velocity / 127.0);
        } else if (h->kind == HAT) {
            uint64_t stop = 0;
            for (size_t j = 0; j < count; j++) {
                uint64_t s = start_of(hits[j].step);
                if (hits[j].kind == HAT && s > start && (stop == 0 || s < stop)) stop = s;
            }
            hat(mix, total, start, h->open, h->velocity / 127.0, stop);
        } else {
            pad(mix, total, start, start_of(h->step + h->steps) - start, h->pitch, 0.08 * h->velocity / 127.0);
        }
    }
    unsigned char *out = malloc(44 + 4 * total);
    memcpy(out, "RIFF", 4), put32(out + 4, (uint32_t)(36 + 4 * total)), memcpy(out + 8, "WAVEfmt ", 8);
    put32(out + 16, 16), put32(out + 20, 3 | 1u << 16), put32(out + 24, (uint32_t)rate);
    put32(out + 28, (uint32_t)(4 * rate)), put32(out + 32, 4 | 32u << 16), memcpy(out + 36, "data", 4);
    put32(out + 40, (uint32_t)(4 * total));
    for (uint64_t i = 0; i < total; i++) {
        float s = (float)mix[i];
        uint32_t bits;
        memcpy(&bits, &s, 4);
        put32(out + 44 + 4 * i, bits);
    }
    FILE *o = fopen(argv[2], "wx");
    if (!o || fwrite(out, 1, 44 + 4 * total, o) != 44 + 4 * total || fclose(o)) {
        printf("can't write the output\n");
        return 1;
    }
    printf("wrote %llu frames\n", (unsigned long long)total);
    return 0;
}
