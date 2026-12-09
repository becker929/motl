/* Tests of the audio device, MIDI input and standard input (SPEC.md
 * sections 9.1, 9.8 and 9.9) against the real OS.
 *
 *     make audio           recordings, MIDI and standard input
 *     make audio-device    also the default output device, playing silence
 *
 * A paced recording takes one block a period, as a device does, so it is
 * a load test that makes no sound: it runs once idle and once with every
 * core kept busy, and must have no late blocks either way. Prints one line
 * per check and exits 1 if any failed. */
#include "motl_audio.h"

#include <CoreMIDI/CoreMIDI.h>
#include <fcntl.h>
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static int failures = 0;

static void check(int ok, const char *what) {
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}

#define IS(err) ((err) + 1)
#define RATE 48000
#define FRAMES 128
#define CHANNELS 2

static char scratch[1024];

static const char *path_of(const char *name) {
    static char path[2048];
    snprintf(path, sizeof path, "%s/%s", scratch, name);
    return path;
}

static uint32_t record(const char *name, bool paced, motl_audio *out) {
    const char *path = path_of(name);
    return motl_audio_record((const uint8_t *)path, strlen(path), RATE, CHANNELS, FRAMES, paced, out);
}

/* Block n of a pattern every sample of which is different. */
static void pattern(float *block, uint64_t n) {
    for (uint64_t i = 0; i < FRAMES * CHANNELS; i++) block[i] = (float)((n * FRAMES * CHANNELS + i) % 65521) / 65521.0f;
}

/* The recording's samples, if it is a plain 48000 Hz stereo float WAV of
 * `blocks` blocks matching the pattern. */
static int recorded_pattern(const char *name, uint64_t blocks) {
    FILE *f = fopen(path_of(name), "rb");
    if (!f) return 0;
    uint8_t head[44];
    uint64_t samples = blocks * FRAMES * CHANNELS;
    float *got = malloc(samples * sizeof(float) + 1);
    int ok = got && fread(head, 1, 44, f) == 44 && fread(got, sizeof(float), samples + 1, f) == samples &&
             memcmp(head, "RIFF", 4) == 0 && memcmp(head + 8, "WAVEfmt ", 8) == 0 && memcmp(head + 36, "data", 4) == 0 &&
             head[20] == 3 && head[22] == CHANNELS && *(uint32_t *)(head + 24) == RATE &&
             *(uint32_t *)(head + 40) == samples * 4 && *(uint32_t *)(head + 4) == 36 + samples * 4;
    float block[FRAMES * CHANNELS];
    for (uint64_t n = 0; ok && n < blocks; n++) {
        pattern(block, n);
        ok = memcmp(block, got + n * FRAMES * CHANNELS, sizeof block) == 0;
    }
    free(got);
    fclose(f);
    return ok;
}

static void sleep_ms(long ms) {
    struct timespec t = {ms / 1000, (ms % 1000) * 1000000};
    nanosleep(&t, NULL);
}

/* A synthesizer's worth of work for one block: about a tenth of the
 * period, so the producer is busy but keeps up. */
static volatile double sink;
static void work(void) {
    double x = 0;
    for (int i = 0; i < 16 * FRAMES * 4; i++) x += sin(i * 0.001);
    sink = x;
}

static int stop_load; /* atomic */
static void *load(void *unused) {
    (void)unused;
    volatile double x = 1;
    while (!__atomic_load_n(&stop_load, __ATOMIC_RELAXED)) x = sqrt(x + 1.0);
    return NULL;
}

static void recordings(void) {
    float block[FRAMES * CHANNELS];
    motl_audio d;
    uint64_t late;

    check(record("unpaced.wav", false, &d) == 0, "record unpaced: opens");
    int ok = 1;
    for (uint64_t n = 0; n < 50; n++) {
        pattern(block, n);
        ok &= motl_audio_write(&d, block, FRAMES * CHANNELS) == 0;
    }
    check(ok, "record unpaced: 50 writes");
    check(motl_audio_write(&d, block, FRAMES) == IS(MOTL_AUDIO_BAD_BLOCK), "a short block is bad_block");
    check(motl_audio_late_blocks(&d) == 0, "record unpaced: no late blocks");
    check(motl_audio_close(d) == 0, "record unpaced: closes");
    check(recorded_pattern("unpaced.wav", 50), "record unpaced: the file holds every block, in order");

    check(record("unpaced.wav", false, &d) == IS(MOTL_AUDIO_CANNOT_WRITE), "an existing file is cannot_write");
    const char *missing = path_of("no/such/folder.wav");
    check(motl_audio_record((const uint8_t *)missing, strlen(missing), RATE, CHANNELS, FRAMES, false, &d) ==
              IS(MOTL_AUDIO_CANNOT_WRITE), "a missing folder is cannot_write");
    check(motl_audio_record((const uint8_t *)"", 0, RATE, CHANNELS, FRAMES, false, &d) == IS(MOTL_AUDIO_CANNOT_WRITE),
          "an empty path is cannot_write");
    check(motl_audio_record((const uint8_t *)"a\0b", 3, RATE, CHANNELS, FRAMES, false, &d) == IS(MOTL_AUDIO_CANNOT_WRITE),
          "a path with a NUL is cannot_write");
    check(motl_audio_record((const uint8_t *)"x.wav", 5, RATE, 3, FRAMES, false, &d) == IS(MOTL_AUDIO_BAD_FORMAT),
          "3 channels is bad_format");
    check(motl_audio_record((const uint8_t *)"x.wav", 5, RATE, CHANNELS, 8, false, &d) == IS(MOTL_AUDIO_BAD_FORMAT),
          "8 frames is bad_format");
    check(access(path_of("x.wav"), F_OK) != 0, "bad_format writes nothing");

    check(record("empty.wav", true, &d) == 0 && motl_audio_close(d) == 0, "a paced recording closed at once");
    check(recorded_pattern("empty.wav", 0), "  holds no frames");

    /* Paced, one second, idle and loaded. */
    const char *names[2] = {"paced.wav", "loaded.wav"};
    for (int loaded = 0; loaded < 2; loaded++) {
        pthread_t hogs[64];
        long cores = sysconf(_SC_NPROCESSORS_ONLN);
        if (cores > 64) cores = 64;
        __atomic_store_n(&stop_load, 0, __ATOMIC_RELAXED);
        if (loaded) {
            for (long i = 0; i < cores; i++) pthread_create(&hogs[i], NULL, load, NULL);
        }
        const uint64_t blocks = RATE / FRAMES;
        check(record(names[loaded], true, &d) == 0, loaded ? "paced with every core busy: opens" : "paced: opens");
        ok = 1;
        for (uint64_t n = 0; n < blocks; n++) {
            work();
            pattern(block, n);
            ok &= motl_audio_write(&d, block, FRAMES * CHANNELS) == 0;
        }
        late = motl_audio_late_blocks(&d);
        check(motl_audio_close(d) == 0 && ok, "  375 writes and a close");
        __atomic_store_n(&stop_load, 1, __ATOMIC_RELAXED);
        if (loaded) {
            for (long i = 0; i < cores; i++) pthread_join(hogs[i], NULL);
        }
        char line[100];
        snprintf(line, sizeof line, "  no late blocks (%llu)", (unsigned long long)late);
        check(late == 0, line);
        check(recorded_pattern(names[loaded], blocks), "  the file holds every block, in order");
    }

    /* A pause after the last write, before the close, is not a dropout. */
    check(record("pause.wav", true, &d) == 0, "paced, a pause before the close: opens");
    for (uint64_t n = 0; n < 20; n++) {
        pattern(block, n);
        motl_audio_write(&d, block, FRAMES * CHANNELS);
    }
    sleep_ms(60);
    late = motl_audio_late_blocks(&d);
    check(motl_audio_close(d) == 0, "  closes");
    check(late == 0, "  no late blocks");
    check(recorded_pattern("pause.wav", 20), "  the file holds the 20 blocks and no silence");

    /* A producer that can't keep up: a block every 6 ms, wanted every 2.7. */
    check(record("slow.wav", true, &d) == 0, "paced, slow producer: opens");
    for (uint64_t n = 0; n < 40; n++) {
        pattern(block, n);
        motl_audio_write(&d, block, FRAMES * CHANNELS);
        sleep_ms(6);
    }
    late = motl_audio_late_blocks(&d);
    check(motl_audio_close(d) == 0, "  closes");
    check(late >= 20, "  counts its late blocks");
    struct stat st;
    check(stat(path_of("slow.wav"), &st) == 0 && (uint64_t)st.st_size == 44 + (40 + late) * FRAMES * CHANNELS * 4,
          "  and records each as a block of silence");
}

/* MIDI: send to our own virtual destination from a second client. */
static void midi(void) {
    motl_midi m;
    const uint8_t name[] = "motl test";
    check(motl_midi_open(name, 0, &m) == IS(MOTL_MIDI_BAD_NAME), "an empty name is bad_name");
    if (motl_midi_open(name, sizeof name - 1, &m) != 0) {
        check(0, "midi opens");
        return;
    }
    check(1, "midi opens");
    motl_midi_message got;
    check(!motl_midi_receive(&m, &got), "nothing waiting at first");

    MIDIEndpointRef destination = 0;
    for (ItemCount i = 0; i < MIDIGetNumberOfDestinations() && !destination; i++) {
        MIDIEndpointRef e = MIDIGetDestination(i);
        CFStringRef s = NULL;
        if (MIDIObjectGetStringProperty(e, kMIDIPropertyName, &s) == noErr && s) {
            if (CFStringCompare(s, CFSTR("motl test"), 0) == kCFCompareEqualTo) destination = e;
            CFRelease(s);
        }
    }
    check(destination != 0, "the virtual destination is listed");
    MIDIClientRef client;
    MIDIPortRef out;
    if (!destination || MIDIClientCreateWithBlock(CFSTR("motl test sender"), &client, NULL) != noErr ||
        MIDIOutputPortCreate(client, CFSTR("out"), &out) != noErr) {
        check(0, "a sender");
        motl_midi_close(m);
        return;
    }
    MIDIEventList list;
    MIDIEventPacket *p = MIDIEventListInit(&list, kMIDIProtocol_1_0);
    p = MIDIEventListAdd(&list, sizeof list, p, 0, 1, (UInt32[]){0x20903C64}); /* note on 60, 100 */
    p = MIDIEventListAdd(&list, sizeof list, p, 0, 1, (UInt32[]){0x20B04A40}); /* CC 74, 64 */
    p = MIDIEventListAdd(&list, sizeof list, p, 0, 1, (UInt32[]){0x10F80000}); /* clock: not a channel message */
    p = MIDIEventListAdd(&list, sizeof list, p, 0, 1, (UInt32[]){0x20803C00}); /* note off 60 */
    check(p != NULL && MIDISendEventList(out, destination, &list) == noErr, "send four messages");
    motl_midi_message all[8];
    int n = 0;
    for (int tries = 0; tries < 200 && n < 3; tries++) {
        while (n < 8 && motl_midi_receive(&m, &all[n])) n++;
        if (n < 3) sleep_ms(5);
    }
    sleep_ms(20);
    while (n < 8 && motl_midi_receive(&m, &all[n])) n++;
    check(n == 3, "three channel messages arrive, the clock doesn't");
    check(n == 3 && all[0].status == 0x90 && all[0].first == 60 && all[0].second == 100, "  note on 60, 100");
    check(n == 3 && all[1].status == 0xB0 && all[1].first == 74 && all[1].second == 64, "  control 74, 64");
    check(n == 3 && all[2].status == 0x80 && all[2].first == 60, "  note off 60");
    check(motl_midi_dropped(&m) == 0, "  none dropped");
    MIDIClientDispose(client);
    motl_midi_close(m);
    check(1, "midi closes");
}

/* Standard input, through a pipe put on fd 0. */
static void standard_input(void) {
    int saved = dup(0), fds[2];
    if (saved < 0 || pipe(fds) != 0 || dup2(fds[0], 0) < 0) {
        check(0, "a pipe for standard input");
        return;
    }
    close(fds[0]);
    uint8_t buf[64];
    uint64_t count = 99;
    check(motl_read_standard_input(buf, sizeof buf, 50, &count) == IS(MOTL_INPUT_TIMED_OUT) && count == 99,
          "nothing typed: timed_out after 50 ms");
    check(write(fds[1], "cutoff 400\nquit\n", 16) == 16, "type two lines");
    check(motl_read_standard_input(buf, sizeof buf, 50, &count) == 0 && count == 16 &&
              memcmp(buf, "cutoff 400\nquit\n", 16) == 0, "  both come back");
    check(write(fds[1], "abc", 3) == 3, "type three more bytes");
    check(motl_read_standard_input(buf, 2, 0, &count) == 0 && count == 2 && memcmp(buf, "ab", 2) == 0, "  two fit");
    check(motl_read_standard_input(buf, 2, 0, &count) == 0 && count == 1 && buf[0] == 'c', "  then the last");
    close(fds[1]);
    check(motl_read_standard_input(buf, sizeof buf, 0, &count) == 0 && count == 0, "closed: count 0");
    dup2(saved, 0);
    close(saved);
}

/* The default output device, playing silence for half a second. */
static void device(void) {
    motl_audio d;
    uint32_t r = motl_audio_open(RATE, CHANNELS, FRAMES, &d);
    check(r == 0, "the default output device opens");
    if (r != 0) return;
    float block[FRAMES * CHANNELS];
    memset(block, 0, sizeof block);
    int ok = 1;
    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    for (int n = 0; n < RATE / FRAMES / 2; n++) {
        work();
        ok &= motl_audio_write(&d, block, FRAMES * CHANNELS) == 0;
    }
    uint64_t late = motl_audio_late_blocks(&d);
    check(motl_audio_close(d) == 0 && ok, "  187 blocks of silence and a close");
    clock_gettime(CLOCK_MONOTONIC, &t1);
    double seconds = (double)(t1.tv_sec - t0.tv_sec) + (double)(t1.tv_nsec - t0.tv_nsec) / 1e9;
    char line[100];
    snprintf(line, sizeof line, "  took the time it plays (%.2f s)", seconds);
    check(seconds > 0.4 && seconds < 1.5, line);
    snprintf(line, sizeof line, "  no late blocks (%llu)", (unsigned long long)late);
    check(late == 0, line);
}

int main(int argc, char **argv) {
    const char *tmp = getenv("TMPDIR");
    snprintf(scratch, sizeof scratch, "%s/motl-audio-XXXXXX", tmp ? tmp : "/tmp");
    if (!mkdtemp(scratch)) {
        perror(scratch);
        return 2;
    }
    recordings();
    midi();
    standard_input();
    if (argc > 1 && strcmp(argv[1], "device") == 0) device();
    printf("%s\n", failures ? "FAIL" : "all passed");
    return failures ? 1 : 0;
}
