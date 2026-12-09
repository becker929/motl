/* The effects target (targets/effects/README.md), written by hand in
   plain C as a speed baseline for the MotL version. bench/run.py builds
   both with the same flags and times them on the same chain and file.

   It checks less than the brief asks: enough to run good chains on good
   files (16- or 24-bit integers or 32-bit floats, mono or stereo). */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>


static uint32_t u16(const unsigned char *p) { return p[0] | p[1] << 8; }
static uint32_t u32(const unsigned char *p) { return p[0] | p[1] << 8 | p[2] << 16 | (uint32_t)p[3] << 24; }

static void biquad(double *x, size_t n, double b0, double b1, double b2, double a1, double a2) {
    double x1 = 0, x2 = 0, y1 = 0, y2 = 0;
    for (size_t i = 0; i < n; i++) {
        double v = x[i];
        double y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        x2 = x1, x1 = v, y2 = y1, y1 = y;
        x[i] = y;
    }
}

static void eq(double **ch, int channels, size_t n, double rate, const char *kind, double f, double gain, double q) {
    double a = pow(10.0, gain / 40.0), w = 2.0 * M_PI * f / rate, c = cos(w), al = sin(w) / (2.0 * q);
    double s = 2.0 * sqrt(a) * al, b0, b1, b2, a0, a1, a2;
    if (!strcmp(kind, "peak")) {
        b0 = 1.0 + al * a, b1 = -2.0 * c, b2 = 1.0 - al * a, a0 = 1.0 + al / a, a1 = -2.0 * c, a2 = 1.0 - al / a;
    } else if (!strcmp(kind, "low_shelf")) {
        b0 = a * ((a + 1.0) - (a - 1.0) * c + s), b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * c);
        b2 = a * ((a + 1.0) - (a - 1.0) * c - s), a0 = (a + 1.0) + (a - 1.0) * c + s;
        a1 = -2.0 * ((a - 1.0) + (a + 1.0) * c), a2 = (a + 1.0) + (a - 1.0) * c - s;
    } else if (!strcmp(kind, "high_shelf")) {
        b0 = a * ((a + 1.0) + (a - 1.0) * c + s), b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * c);
        b2 = a * ((a + 1.0) + (a - 1.0) * c - s), a0 = (a + 1.0) - (a - 1.0) * c + s;
        a1 = 2.0 * ((a - 1.0) - (a + 1.0) * c), a2 = (a + 1.0) - (a - 1.0) * c - s;
    } else if (!strcmp(kind, "low_pass")) {
        b0 = (1.0 - c) / 2.0, b1 = 1.0 - c, b2 = (1.0 - c) / 2.0, a0 = 1.0 + al, a1 = -2.0 * c, a2 = 1.0 - al;
    } else {
        b0 = (1.0 + c) / 2.0, b1 = -(1.0 + c), b2 = (1.0 + c) / 2.0, a0 = 1.0 + al, a1 = -2.0 * c, a2 = 1.0 - al;
    }
    for (int k = 0; k < channels; k++) biquad(ch[k], n, b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);
}

static void compress(double **ch, int channels, size_t n, double rate, double threshold, double ratio, double attack,
                     double release, double makeup) {
    double up = exp(-1.0 / (attack * rate / 1000.0)), down = exp(-1.0 / (release * rate / 1000.0));
    double slope = 1.0 - 1.0 / ratio, g = 0.0;
    for (size_t i = 0; i < n; i++) {
        double peak = fabs(ch[0][i]);
        if (channels == 2) peak = fmax(peak, fabs(ch[1][i]));
        double level = peak > 0.00001 ? 20.0 * log10(peak) : -100.0;
        double want = fmax(0.0, level - threshold) * slope;
        double k = want > g ? up : down;
        g = k * g + (1.0 - k) * want;
        double gain = pow(10.0, (makeup - g) / 20.0);
        for (int c = 0; c < channels; c++) ch[c][i] = ch[c][i] * gain;
    }
}

static void saturate(double **ch, int channels, size_t n, double drive, double mix) {
    double d = pow(10.0, drive / 20.0), top = tanh(d);
    for (int c = 0; c < channels; c++)
        for (size_t i = 0; i < n; i++) ch[c][i] = mix * (tanh(d * ch[c][i]) / top) + (1.0 - mix) * ch[c][i];
}

static void delay(double **ch, int channels, size_t n, double rate, double time, double feedback, double mix) {
    size_t size = (size_t)floor(time * rate / 1000.0);
    double *line = malloc(size * sizeof *line);
    for (int c = 0; c < channels; c++) {
        memset(line, 0, size * sizeof *line);
        size_t p = 0;
        for (size_t i = 0; i < n; i++) {
            double v = ch[c][i], late = line[p];
            line[p] = v + feedback * late;
            if (++p == size) p = 0;
            ch[c][i] = (1.0 - mix) * v + mix * late;
        }
    }
    free(line);
}

static const int combs[8] = {1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617}, allpasses[4] = {556, 441, 341, 225};

static void reverb(double **ch, int channels, size_t n, uint64_t rate, double size, double damping, double mix) {
    double feedback = size * 0.28 + 0.7, damp = damping * 0.4;
    double *in = calloc(n, sizeof *in), *wet = malloc(n * sizeof *wet), *line = malloc((1640 * rate / 44100 + 1) * sizeof *line);
    for (size_t i = 0; i < n; i++) {
        double sum = 0.0;
        for (int c = 0; c < channels; c++) sum += ch[c][i];
        in[i] = sum * 0.015;
    }
    for (int c = 0; c < channels; c++) {
        memset(wet, 0, n * sizeof *wet);
        for (int k = 0; k < 8; k++) {
            size_t len = (size_t)(combs[k] + 23 * c) * rate / 44100, p = 0;
            double store = 0.0;
            memset(line, 0, len * sizeof *line);
            for (size_t i = 0; i < n; i++) {
                double out = line[p];
                store = out * (1.0 - damp) + store * damp;
                line[p] = in[i] + store * feedback;
                if (++p == len) p = 0;
                wet[i] += out;
            }
        }
        for (int k = 0; k < 4; k++) {
            size_t len = (size_t)(allpasses[k] + 23 * c) * rate / 44100, p = 0;
            memset(line, 0, len * sizeof *line);
            for (size_t i = 0; i < n; i++) {
                double late = line[p];
                line[p] = wet[i] + late * 0.5;
                if (++p == len) p = 0;
                wet[i] = late - wet[i];
            }
        }
        for (size_t i = 0; i < n; i++) ch[c][i] = mix * (wet[i] * 3.0) + (1.0 - mix) * ch[c][i];
    }
    free(in), free(wet), free(line);
}

static void put32(unsigned char *p, uint32_t v) { p[0] = v, p[1] = v >> 8, p[2] = v >> 16, p[3] = v >> 24; }

int main(int argc, char **argv) {
    if (argc != 4) {
        printf("usage: effects CHAIN INPUT OUTPUT\n");
        return 2;
    }
    FILE *f = fopen(argv[2], "rb");
    if (!f) {
        printf("can't open the input\n");
        return 1;
    }
    fseek(f, 0, SEEK_END);
    long size = ftell(f);
    fseek(f, 0, SEEK_SET);
    unsigned char *bytes = malloc((size_t)size);
    if (fread(bytes, 1, (size_t)size, f) != (size_t)size) return 1;
    fclose(f);
    const unsigned char *fmt = NULL, *data = NULL;
    uint32_t data_size = 0;
    for (long at = 12; at + 8 <= size;) {
        uint32_t len = u32(bytes + at + 4);
        if (!memcmp(bytes + at, "fmt ", 4) && !fmt) fmt = bytes + at + 8;
        if (!memcmp(bytes + at, "data", 4) && !data) data = bytes + at + 8, data_size = len;
        at += 8 + len + (len & 1);
    }
    uint32_t tag = u16(fmt), channels = u16(fmt + 2), rate = u32(fmt + 4), bits = u16(fmt + 14);
    if (tag == 0xFFFE) tag = u16(fmt + 24);
    size_t width = bits / 8, n = data_size / (width * channels);
    double *ch[2];
    for (uint32_t c = 0; c < channels; c++) {
        ch[c] = malloc(n * sizeof(double));
        for (size_t i = 0; i < n; i++) {
            const unsigned char *p = data + (i * channels + c) * width;
            if (tag == 3) {
                uint32_t b = u32(p);
                float v;
                memcpy(&v, &b, 4);
                ch[c][i] = v;
            } else if (bits == 16) {
                ch[c][i] = (int16_t)u16(p) / 32768.0;
            } else {
                int32_t v = (int32_t)(p[0] | p[1] << 8 | p[2] << 16);
                if (v >= 1 << 23) v -= 1 << 24;
                ch[c][i] = v / 8388608.0;
            }
        }
    }
    FILE *chain = fopen(argv[1], "r");
    if (!chain) {
        printf("can't open the chain\n");
        return 1;
    }
    char line[256], kind[32], name[32];
    double p[5];
    while (fgets(line, sizeof line, chain)) {
        if (sscanf(line, "%31s", name) != 1 || name[0] == '#') continue;
        if (!strcmp(name, "eq") && sscanf(line, " eq %31s %lf %lf %lf", kind, &p[0], &p[1], &p[2]) == 4)
            eq(ch, (int)channels, n, rate, kind, p[0], p[1], p[2]);
        else if (sscanf(line, " compress %lf %lf %lf %lf %lf", &p[0], &p[1], &p[2], &p[3], &p[4]) == 5)
            compress(ch, (int)channels, n, rate, p[0], p[1], p[2], p[3], p[4]);
        else if (sscanf(line, " saturate %lf %lf", &p[0], &p[1]) == 2)
            saturate(ch, (int)channels, n, p[0], p[1]);
        else if (sscanf(line, " delay %lf %lf %lf", &p[0], &p[1], &p[2]) == 3)
            delay(ch, (int)channels, n, rate, p[0], p[1], p[2]);
        else if (sscanf(line, " reverb %lf %lf %lf", &p[0], &p[1], &p[2]) == 3)
            reverb(ch, (int)channels, n, rate, p[0], p[1], p[2]);
    }
    fclose(chain);
    size_t bytes_out = n * channels * 4;
    unsigned char *out = malloc(44 + bytes_out);
    memcpy(out, "RIFF", 4), put32(out + 4, (uint32_t)(36 + bytes_out)), memcpy(out + 8, "WAVEfmt ", 8);
    put32(out + 16, 16), put32(out + 20, 3 | channels << 16), put32(out + 24, rate);
    put32(out + 28, rate * channels * 4), put32(out + 32, channels * 4 | 32u << 16), memcpy(out + 36, "data", 4);
    put32(out + 40, (uint32_t)bytes_out);
    for (size_t i = 0; i < n; i++)
        for (uint32_t c = 0; c < channels; c++) {
            float s = (float)ch[c][i];
            uint32_t b;
            memcpy(&b, &s, 4);
            put32(out + 44 + (i * channels + c) * 4, b);
        }
    FILE *o = fopen(argv[3], "wx");
    if (!o || fwrite(out, 1, 44 + bytes_out, o) != 44 + bytes_out || fclose(o)) {
        printf("can't write the output\n");
        return 1;
    }
    printf("wrote %zu frames\n", n);
    return 0;
}
