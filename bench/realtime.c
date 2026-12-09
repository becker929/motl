/* The realtime target (targets/realtime/README.md), written by hand in C
 * against the runtime's audio layer, for bench/run.py to compare with the
 * MotL solution, and to check the checker.
 *
 *     clang -std=c99 -O2 -ffp-contract=off -I runtime bench/realtime.c runtime/motl_audio.c runtime/motl_rt.c \
 *         -framework AudioToolbox -framework CoreAudio -framework CoreMIDI -framework CoreFoundation -o realtime
 *
 * motl_rt.c is for read_standard_input only.
 */
#include "motl_audio.h"
#include "motl_rt.h"

#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define RATE 48000
#define BLOCK 128
#define VOICES 16
#define DELAY 14400
#define MAX_EVENTS 65536

enum { OFF, SET, ON };
enum { E_ON, E_OFF, E_CUTOFF, E_VOLUME };

typedef struct {
    uint64_t frame;
    int order, line, kind, key, velocity;
    double value;
} event;

static event events[MAX_EVENTS];
static int event_count;

/* Seconds with up to three decimals, as milliseconds; -1 if bad. */
static long milliseconds(const char *w, long low, long high) {
    long whole = 0, part = 0;
    int digits = 0, places = 0;
    while (*w >= '0' && *w <= '9' && digits < 5) whole = whole * 10 + (*w++ - '0'), digits++;
    if (digits == 0 || digits > 4) return -1;
    if (*w == '.') {
        w++;
        while (*w >= '0' && *w <= '9' && places < 4) part = part * 10 + (*w++ - '0'), places++;
        if (places == 0 || places > 3) return -1;
        while (places < 3) part *= 10, places++;
    }
    if (*w) return -1;
    long v = whole * 1000 + part;
    return v < low || v > high ? -1 : v;
}

static int whole(const char *w, int low, int high) {
    int v = 0, digits = 0;
    while (*w >= '0' && *w <= '9' && digits < 4) v = v * 10 + (*w++ - '0'), digits++;
    return digits == 0 || digits > 3 || *w || v < low || v > high ? -1 : v;
}

static int decimal(const char *w, double low, double high, double *out) {
    int negative = *w == '-';
    if (negative) w++;
    long digits = 0;
    int count = 0, places = 0;
    while (*w >= '0' && *w <= '9' && count < 6) digits = digits * 10 + (*w++ - '0'), count++;
    if (count == 0 || count > 5) return 0;
    if (*w == '.') {
        w++;
        while (*w >= '0' && *w <= '9' && places < 4) digits = digits * 10 + (*w++ - '0'), places++;
        if (places == 0 || places > 3) return 0;
    }
    if (*w) return 0;
    double v = (double)digits / (places == 0 ? 1.0 : places == 1 ? 10.0 : places == 2 ? 100.0 : 1000.0);
    if (negative) v = -v;
    if (!(v >= low && v <= high)) return 0;
    *out = v;
    return 1;
}

static int by_time(const void *a, const void *b) {
    const event *x = a, *y = b;
    if (x->frame != y->frame) return x->frame < y->frame ? -1 : 1;
    if (x->order != y->order) return x->order - y->order;
    return x->line - y->line;
}

/* 0 and the frames, or prints the error and returns 1. */
static int parse(char *text, uint64_t *frames) {
    long length = -1;
    int line = 0;
    event_count = 0;
    for (char *s = text; s;) {
        char *end = strchr(s, '\n');
        if (end) *end = 0;
        line++;
        char *words[8];
        int n = 0;
        for (char *w = strtok(s, " "); w; w = strtok(NULL, " ")) {
            if (n < 8) words[n] = w;
            n++;
        }
        s = end ? end + 1 : NULL;
        if (n == 0 || words[0][0] == '#') continue;
        int ok = 0;
        if (strcmp(words[0], "length") == 0 && n == 2) {
            long v = milliseconds(words[1], 1, 600000);
            if (v >= 0) length = v, ok = 1;
        } else if (strcmp(words[0], "note") == 0 && n == 5 && event_count + 2 <= MAX_EVENTS) {
            long start = milliseconds(words[1], 0, 600000), held = milliseconds(words[2], 1, 600000);
            int key = whole(words[3], 0, 127), velocity = whole(words[4], 1, 127);
            if (start >= 0 && held >= 0 && key >= 0 && velocity >= 0) {
                events[event_count++] = (event){(uint64_t)start * 48, ON, line, E_ON, key, velocity, 0};
                events[event_count++] = (event){(uint64_t)(start + held) * 48, OFF, line, E_OFF, key, 0, 0};
                ok = 1;
            }
        } else if ((strcmp(words[0], "cutoff") == 0 || strcmp(words[0], "volume") == 0) && n == 3 && event_count < MAX_EVENTS) {
            int cutoff = words[0][0] == 'c';
            long at = milliseconds(words[1], 0, 600000);
            double v;
            if (at >= 0 && decimal(words[2], cutoff ? 20 : -100, cutoff ? 6000 : 12, &v)) {
                events[event_count++] = (event){(uint64_t)at * 48, SET, line, cutoff ? E_CUTOFF : E_VOLUME, 0, 0, v};
                ok = 1;
            }
        }
        if (!ok) {
            printf("bad score at line %d\n", line);
            return 1;
        }
    }
    if (length < 0) {
        printf("bad score: no length\n");
        return 1;
    }
    for (int i = 0; i < event_count; i++) {
        if (events[i].kind != E_OFF && events[i].frame >= (uint64_t)length * 48) {
            printf("bad score at line %d\n", events[i].line);
            return 1;
        }
    }
    qsort(events, (size_t)event_count, sizeof(event), by_time);
    *frames = ((uint64_t)length * 48 + BLOCK - 1) / BLOCK * BLOCK;
    return 0;
}

typedef struct {
    int key, gate;
    uint64_t started;
    double env, gain, phase_1, phase_2, step_1, step_2, low, band, left, right;
} voice;

typedef struct {
    voice voices[VOICES];
    uint64_t count;
    double tune, volume;
    double *left_line, *right_line;
    int place;
} synth;

static int idle(const voice *v) { return !v->gate && v->env == 0.0; }

static void start(voice *v, int key, int velocity, uint64_t count, int fresh) {
    if (fresh) v->phase_1 = v->phase_2 = v->low = v->band = v->env = 0.0;
    double frequency = 440.0 * pow(2.0, (key - 69) / 12.0);
    v->step_1 = frequency * 1.003 / 48000.0;
    v->step_2 = frequency * 0.997 / 48000.0;
    double pan = (key - 60) / 48.0;
    if (pan > 1.0) pan = 1.0;
    if (pan < -1.0) pan = -1.0;
    v->left = 0.5 - 0.3 * pan;
    v->right = 0.5 + 0.3 * pan;
    v->key = key;
    v->gate = 1;
    v->gain = velocity / 127.0 * 0.15;
    v->started = count;
}

static void note_on(synth *s, int key, int velocity) {
    s->count++;
    for (int i = 0; i < VOICES; i++) {
        if (s->voices[i].gate && s->voices[i].key == key) return start(&s->voices[i], key, velocity, s->count, 0);
    }
    for (int i = 0; i < VOICES; i++) {
        if (idle(&s->voices[i])) return start(&s->voices[i], key, velocity, s->count, 1);
    }
    int oldest = 0;
    for (int i = 1; i < VOICES; i++) {
        if (s->voices[i].started < s->voices[oldest].started) oldest = i;
    }
    start(&s->voices[oldest], key, velocity, s->count, 1);
}

static void note_off(synth *s, int key) {
    for (int i = 0; i < VOICES; i++) {
        if (s->voices[i].gate && s->voices[i].key == key) s->voices[i].gate = 0;
    }
}

static void set_cutoff(synth *s, double hertz) { s->tune = 2.0 * sin(M_PI * hertz / 48000.0); }
static void set_volume(synth *s, double decibels) { s->volume = pow(10.0, decibels / 20.0); }

static void frame(synth *s, double *l, double *r) {
    double left = 0, right = 0, f = s->tune, release = exp(-1.0 / 12000.0);
    for (int i = 0; i < VOICES; i++) {
        voice *v = &s->voices[i];
        if (idle(v)) continue;
        if (v->gate) {
            v->env = fmin(1.0, v->env + 1.0 / 240.0);
        } else {
            v->env = v->env * release;
            if (v->env < 0.0001) {
                v->env = 0.0;
                continue;
            }
        }
        double wave = (2.0 * v->phase_1 - 1.0) + (2.0 * v->phase_2 - 1.0);
        v->phase_1 += v->step_1;
        if (v->phase_1 >= 1.0) v->phase_1 -= 1.0;
        v->phase_2 += v->step_2;
        if (v->phase_2 >= 1.0) v->phase_2 -= 1.0;
        v->low = v->low + f * v->band;
        double high = 0.5 * wave - v->low - 0.8 * v->band;
        v->band = v->band + f * high;
        double out = v->low * v->env * v->gain;
        left += out * v->left;
        right += out * v->right;
    }
    double middle = 0.5 * (left + right);
    double late_left = s->left_line[s->place], late_right = s->right_line[s->place];
    s->left_line[s->place] = middle + 0.4 * late_right;
    s->right_line[s->place] = 0.4 * late_left;
    s->place = s->place + 1 < DELAY ? s->place + 1 : 0;
    *l = (left + 0.3 * late_left) * s->volume;
    *r = (right + 0.3 * late_right) * s->volume;
}

static synth *new_synth(void) {
    synth *s = calloc(1, sizeof *s);
    s->left_line = calloc(DELAY, sizeof(double));
    s->right_line = calloc(DELAY, sizeof(double));
    s->tune = 2.0 * sin(M_PI * 2000.0 / 48000.0);
    s->volume = 1.0;
    return s;
}

/* Single-producer, single-consumer queues between the two threads. */
typedef struct {
    int kind; /* 0 cutoff, 1 volume, 2 level, 3 quit; answers: 4 level, 5 finished */
    double value;
} message;

typedef struct {
    message items[256];
    uint64_t head, tail;
} queue;

static int send(queue *q, message m) {
    uint64_t head = q->head;
    if (head - __atomic_load_n(&q->tail, __ATOMIC_ACQUIRE) >= 256) return 0;
    q->items[head % 256] = m;
    __atomic_store_n(&q->head, head + 1, __ATOMIC_RELEASE);
    return 1;
}

static int receive(queue *q, message *m) {
    uint64_t tail = q->tail;
    if (__atomic_load_n(&q->head, __ATOMIC_ACQUIRE) == tail) return 0;
    *m = q->items[tail % 256];
    __atomic_store_n(&q->tail, tail + 1, __ATOMIC_RELEASE);
    return 1;
}

typedef struct {
    synth *s;
    motl_audio *device;
    motl_midi *midi;
    uint64_t frames;
    queue commands, answers;
    int failed;
} player;

/* The audio loop: render calls it directly, play on its own thread. */
static void *audio(void *context) {
    player *p = context;
    float block[BLOCK * 2];
    double loudest = 0;
    int e = 0;
    for (uint64_t at = 0; at < p->frames; at += BLOCK) {
        message m;
        int quit = 0;
        while (receive(&p->commands, &m)) {
            if (m.kind == 0) set_cutoff(p->s, m.value);
            if (m.kind == 1) set_volume(p->s, m.value);
            if (m.kind == 2) {
                send(&p->answers, (message){4, loudest});
                loudest = 0;
            }
            if (m.kind == 3) quit = 1;
        }
        if (quit) break;
        motl_midi_message mm;
        while (p->midi && motl_midi_receive(p->midi, &mm)) {
            int kind = mm.status & 0xF0;
            if (kind == 0x90 && mm.second > 0) note_on(p->s, mm.first, mm.second);
            if (kind == 0x80 || (kind == 0x90 && mm.second == 0)) note_off(p->s, mm.first);
            if (kind == 0xB0 && mm.first == 74) set_cutoff(p->s, 20.0 * pow(300.0, mm.second / 127.0));
        }
        for (int i = 0; i < BLOCK; i++) {
            while (e < event_count && events[e].frame == at + (uint64_t)i) {
                event *x = &events[e++];
                if (x->kind == E_ON) note_on(p->s, x->key, x->velocity);
                if (x->kind == E_OFF) note_off(p->s, x->key);
                if (x->kind == E_CUTOFF) set_cutoff(p->s, x->value);
                if (x->kind == E_VOLUME) set_volume(p->s, x->value);
            }
            double l, r;
            frame(p->s, &l, &r);
            if (fabs(l) > loudest) loudest = fabs(l);
            if (fabs(r) > loudest) loudest = fabs(r);
            block[2 * i] = (float)l;
            block[2 * i + 1] = (float)r;
        }
        if (motl_audio_write(p->device, block, BLOCK * 2) != 0) {
            p->failed = 1;
            break;
        }
    }
    send(&p->answers, (message){5, 0});
    return NULL;
}

static void answer(message m) {
    if (m.value == 0) {
        printf("level silent\n");
    } else {
        printf("level %d\n", (int)floor(20.0 * log10(m.value) + 0.5));
    }
    fflush(stdout);
}

/* The control thread: commands in, levels out, until the audio ends. */
static void *control(void *context) {
    player *p = context;
    char line[256];
    size_t used = 0;
    int reading = 1;
    for (;;) {
        message m;
        while (receive(&p->answers, &m)) {
            if (m.kind == 5) return NULL;
            answer(m);
        }
        if (!reading) {
            struct timespec t = {0, 10000000};
            nanosleep(&t, NULL);
            continue;
        }
        uint8_t buf[256];
        uint64_t count = 0;
        uint32_t r = motl_read_standard_input(buf, sizeof buf, 10, &count);
        if (r == MOTL_INPUT_TIMED_OUT + 1) continue;
        if (r != 0 || count == 0) {
            reading = 0;
            continue;
        }
        for (uint64_t i = 0; i < count; i++) {
            if (buf[i] != '\n') {
                if (used < sizeof line - 1) line[used++] = (char)buf[i];
                continue;
            }
            line[used] = 0;
            used = 0;
            char word[32], extra[2];
            double v;
            int n = sscanf(line, "%31s %1s", word, extra);
            char value[64];
            if (sscanf(line, "%31s %63s %1s", word, value, extra) == 2 && strcmp(word, "cutoff") == 0 && decimal(value, 20, 6000, &v)) {
                send(&p->commands, (message){0, v});
            } else if (sscanf(line, "%31s %63s %1s", word, value, extra) == 2 && strcmp(word, "volume") == 0 &&
                       decimal(value, -100, 12, &v)) {
                send(&p->commands, (message){1, v});
            } else if (n == 1 && strcmp(word, "level") == 0) {
                send(&p->commands, (message){2, 0});
            } else if (n == 1 && strcmp(word, "quit") == 0) {
                send(&p->commands, (message){3, 0});
            } else {
                printf("bad command\n");
                fflush(stdout);
            }
        }
    }
}

static char *slurp(const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    size_t size = 0, capacity = 4096;
    char *text = malloc(capacity + 1);
    size_t n;
    while (text && (n = fread(text + size, 1, capacity - size, f)) > 0) {
        size += n;
        if (size == capacity) text = realloc(text, (capacity *= 2) + 1);
    }
    fclose(f);
    if (text) text[size] = 0;
    return text;
}

int main(int argc, char **argv) {
    int rendering = argc == 4 && strcmp(argv[1], "render") == 0;
    int playing = (argc == 3 || argc == 4) && strcmp(argv[1], "play") == 0;
    if (!rendering && !playing) {
        printf("usage: realtime render SCORE OUTPUT\n       realtime play SCORE [OUTPUT]\n");
        return 2;
    }
    char *text = slurp(argv[2]);
    if (!text) {
        printf("can't open the score\n");
        return 1;
    }
    uint64_t frames;
    if (parse(text, &frames)) return 1;
    motl_audio device;
    if (argc == 4) {
        if (motl_audio_record((const uint8_t *)argv[3], strlen(argv[3]), RATE, 2, BLOCK, playing, &device) != 0) {
            printf("can't write the output\n");
            return 1;
        }
    } else if (motl_audio_open(RATE, 2, BLOCK, &device) != 0) {
        printf("can't open the audio device\n");
        return 1;
    }
    player p = {new_synth(), &device, NULL, frames, {0}, {0}, 0};
    if (rendering) {
        audio(&p);
        if (motl_audio_close(device) != 0) {
            printf("can't write the output\n");
            return 1;
        }
        printf("wrote %llu frames\n", (unsigned long long)frames);
        return 0;
    }
    motl_midi midi;
    if (motl_midi_open((const uint8_t *)"realtime", 8, &midi) != 0) {
        motl_audio_close(device);
        printf("can't open MIDI\n");
        return 1;
    }
    p.midi = &midi;
    pthread_t a, c;
    pthread_create(&a, NULL, audio, &p);
    pthread_create(&c, NULL, control, &p);
    pthread_join(a, NULL);
    pthread_join(c, NULL);
    motl_midi_close(midi);
    uint64_t late = motl_audio_late_blocks(&device);
    if (motl_audio_close(device) != 0) {
        printf("can't write the output\n");
        return 1;
    }
    printf("late blocks: %llu\n", (unsigned long long)late);
    return 0;
}
