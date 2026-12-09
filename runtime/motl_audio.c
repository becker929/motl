/* The audio device, MIDI input and standard input (SPEC.md sections 9.1,
 * 9.8 and 9.9): the only part of the runtime that uses Apple's frameworks,
 * CoreAudio, AudioToolbox and CoreMIDI.
 *
 * A MotL audio thread writes whole blocks with motl_audio_write. They go
 * into a ring of samples; the consumer takes them out. For the default
 * output device the consumer is CoreAudio's render callback; for a paced
 * recording it is a thread of ours that takes one block a period. The ring
 * has one producer and one consumer, so its two counters need no lock:
 * each side writes only its own and reads the other's with acquire order.
 * The producer waits on a Mach semaphore that the consumer signals after
 * every take, which is safe on CoreAudio's real-time thread.
 *
 * The thread that writes to the output device joins the device's audio
 * workgroup, so the system schedules it with the device's own thread. It
 * leaves when it closes the device or when it ends, whichever is first.
 *
 * MIDI arrives on CoreMIDI's threads, from the input port and from our
 * virtual destination, so there may be two producers. They share a small
 * mutex between themselves; the MotL side, the one consumer, never takes it.
 */
#include "motl_audio.h"

#include <AudioToolbox/AudioToolbox.h>
#include <CoreMIDI/CoreMIDI.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <mach/semaphore.h>
#include <mach/thread_policy.h>
#include <os/workgroup.h>
#include <poll.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { DEVICE, PACED, UNPACED };

struct motl_audio_device {
    int kind;
    uint32_t rate, channels, frames;
    uint64_t block;          /* samples in a block: frames * channels */
    /* The ring: producer writes head, consumer writes tail. */
    float *ring;
    uint64_t ring_samples;
    uint64_t head, tail;     /* samples ever written and taken; atomic */
    uint64_t late;           /* atomic, written by the consumer */
    uint64_t waiting;        /* the consumer's: empty takes not yet counted */
    int primed, closing;     /* atomic flags */
    semaphore_t room;        /* signaled after every take */
    semaphore_t wake;        /* for the pacer: primed or closing */
    pthread_t writer;        /* the thread made real-time, if any */
    int writer_set;
    os_workgroup_t workgroup; /* the output device's, or NULL */
    /* The default output device. */
    AudioComponentInstance unit;
    /* A recording. */
    int fd;
    char *path;
    float *recorded;
    uint64_t recorded_samples, recorded_capacity;
    pthread_t pacer;
    int pacer_started;
};

static uint64_t load(const uint64_t *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static void store(uint64_t *p, uint64_t v) { __atomic_store_n(p, v, __ATOMIC_RELEASE); }
static int load_flag(const int *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static void store_flag(int *p, int v) { __atomic_store_n(p, v, __ATOMIC_RELEASE); }

static uint64_t nanoseconds_to_ticks(uint64_t ns) {
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    return ns * tb.denom / tb.numer;
}

/* Make the calling thread a time-constraint thread for blocks of `period`
 * nanoseconds: the scheduler then runs it like an audio device's own. */
static void make_real_time(uint64_t period_ns) {
    uint64_t period = nanoseconds_to_ticks(period_ns);
    thread_time_constraint_policy_data_t policy;
    policy.period = (uint32_t)period;
    policy.computation = (uint32_t)(period / 2);
    policy.constraint = (uint32_t)period;
    policy.preemptible = 1;
    thread_policy_set(pthread_mach_thread_np(pthread_self()), THREAD_TIME_CONSTRAINT_POLICY,
                      (thread_policy_t)&policy, THREAD_TIME_CONSTRAINT_POLICY_COUNT);
}

/* A thread's membership of a workgroup, left when the thread ends. */
struct joined {
    os_workgroup_t workgroup;
    os_workgroup_join_token_s token;
};

static pthread_key_t joined_key;
static pthread_once_t joined_once = PTHREAD_ONCE_INIT;

static void leave(void *value) {
    struct joined *j = value;
    os_workgroup_leave(j->workgroup, &j->token);
    os_release(j->workgroup);
    free(j);
}

static void make_key(void) {
    if (pthread_key_create(&joined_key, leave) != 0) abort();
}

static void join(os_workgroup_t workgroup) {
    pthread_once(&joined_once, make_key);
    struct joined *j = pthread_getspecific(joined_key);
    if (j) {
        if (j->workgroup == workgroup) return;
        pthread_setspecific(joined_key, NULL);
        leave(j);
    }
    j = calloc(1, sizeof *j);
    if (!j) return;
    if (os_workgroup_join(workgroup, &j->token) != 0) {
        free(j);
        return;
    }
    os_retain(workgroup);
    j->workgroup = workgroup;
    pthread_setspecific(joined_key, j);
}

/* Leave this thread's workgroup now if it is this one. */
static void leave_now(os_workgroup_t workgroup) {
    if (!workgroup) return;
    pthread_once(&joined_once, make_key);
    struct joined *j = pthread_getspecific(joined_key);
    if (j && j->workgroup == workgroup) {
        pthread_setspecific(joined_key, NULL);
        leave(j);
    }
}

static uint64_t block_ns(const struct motl_audio_device *d) {
    return (uint64_t)d->frames * 1000000000u / d->rate;
}

/* Copy n samples out of the ring at `from` (a count of samples taken). */
static void ring_read(const struct motl_audio_device *d, uint64_t from, float *out, uint64_t n) {
    uint64_t at = from % d->ring_samples, first = d->ring_samples - at;
    if (first > n) first = n;
    memcpy(out, d->ring + at, first * sizeof(float));
    memcpy(out + first, d->ring, (n - first) * sizeof(float));
}

static void ring_write(struct motl_audio_device *d, uint64_t to, const float *in, uint64_t n) {
    uint64_t at = to % d->ring_samples, first = d->ring_samples - at;
    if (first > n) first = n;
    memcpy(d->ring + at, in, first * sizeof(float));
    memcpy(d->ring, in + first, (n - first) * sizeof(float));
}

/* A take that finds the ring empty may be a dropout, or the program may
 * have written its last block and not closed the device yet. So it waits
 * in `waiting`, and counts as late only when a later write shows the
 * program was still playing. Close drops it. */
static void count_late(struct motl_audio_device *d, uint64_t blocks) {
    if (blocks) __atomic_add_fetch(&d->late, blocks, __ATOMIC_RELEASE);
}

/* CoreAudio's render callback, on its real-time thread: take what the
 * device asks for, playing silence for whatever is missing. */
static OSStatus render(void *context, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *time,
                       UInt32 bus, UInt32 frames, AudioBufferList *buffers) {
    (void)flags;
    (void)time;
    (void)bus;
    struct motl_audio_device *d = context;
    float *out = buffers->mBuffers[0].mData;
    uint64_t need = (uint64_t)frames * d->channels;
    if (buffers->mBuffers[0].mDataByteSize < need * sizeof(float)) need = buffers->mBuffers[0].mDataByteSize / sizeof(float);
    uint64_t tail = d->tail, have = load(&d->head) - tail;
    uint64_t take = 0;
    if (load_flag(&d->primed)) {
        take = have < need ? have : need;
        if (take == 0) {
            d->waiting++;
        } else {
            count_late(d, d->waiting + (take < need && !load_flag(&d->closing)));
            d->waiting = 0;
        }
        ring_read(d, tail, out, take);
        store(&d->tail, tail + take);
        semaphore_signal(d->room);
    }
    memset(out + take, 0, (need - take) * sizeof(float));
    return noErr;
}

/* Room in the recording for `samples` more; 0 if memory ran out. */
static int grow(struct motl_audio_device *d, uint64_t samples) {
    if (d->recorded_samples + samples <= d->recorded_capacity) return 1;
    uint64_t capacity = d->recorded_capacity * 2;
    while (capacity < d->recorded_samples + samples) capacity *= 2;
    float *grown = realloc(d->recorded, capacity * sizeof(float));
    if (!grown) return 0;
    d->recorded = grown;
    d->recorded_capacity = capacity;
    return 1;
}

/* A paced recording's consumer: one block a period, from when the ring is
 * primed until it is closed and empty. A late block is recorded as a block
 * of silence, once it is known to be late. */
static void *pace(void *context) {
    struct motl_audio_device *d = context;
    make_real_time(block_ns(d));
    while (!load_flag(&d->primed)) semaphore_wait(d->wake);
    uint64_t period = nanoseconds_to_ticks(block_ns(d)), next = mach_absolute_time();
    for (;;) {
        next += period;
        mach_wait_until(next);
        uint64_t tail = d->tail, have = load(&d->head) - tail;
        if (have < d->block) {
            if (load_flag(&d->closing)) break;
            d->waiting++;
            continue;
        }
        if (!grow(d, (d->waiting + 1) * d->block)) abort();
        memset(d->recorded + d->recorded_samples, 0, d->waiting * d->block * sizeof(float));
        d->recorded_samples += d->waiting * d->block;
        count_late(d, d->waiting);
        d->waiting = 0;
        ring_read(d, tail, d->recorded + d->recorded_samples, d->block);
        store(&d->tail, tail + d->block);
        d->recorded_samples += d->block;
        semaphore_signal(d->room);
    }
    return NULL;
}

static uint32_t bad_shape(uint32_t rate, uint32_t channels, uint32_t frames) {
    return rate < 8000 || rate > 192000 || channels < 1 || channels > 2 || frames < 16 || frames > 4096;
}

static struct motl_audio_device *new_device(int kind, uint32_t rate, uint32_t channels, uint32_t frames) {
    struct motl_audio_device *d = calloc(1, sizeof *d);
    if (!d) return NULL;
    d->kind = kind;
    d->rate = rate;
    d->channels = channels;
    d->frames = frames;
    d->block = (uint64_t)frames * channels;
    d->fd = -1;
    if (semaphore_create(mach_task_self(), &d->room, SYNC_POLICY_FIFO, 0) != KERN_SUCCESS) {
        free(d);
        return NULL;
    }
    if (semaphore_create(mach_task_self(), &d->wake, SYNC_POLICY_FIFO, 0) != KERN_SUCCESS) {
        semaphore_destroy(mach_task_self(), d->room);
        free(d);
        return NULL;
    }
    return d;
}

static void free_device(struct motl_audio_device *d) {
    semaphore_destroy(mach_task_self(), d->room);
    semaphore_destroy(mach_task_self(), d->wake);
    free(d->ring);
    free(d->recorded);
    free(d->path);
    free(d);
}

static int make_ring(struct motl_audio_device *d, uint64_t device_frames) {
    uint64_t frames = 2 * (uint64_t)d->frames + 2 * device_frames;
    d->ring_samples = frames * d->channels;
    d->ring = calloc(d->ring_samples, sizeof(float));
    return d->ring != NULL;
}

uint32_t motl_audio_open(uint32_t rate, uint32_t channels, uint32_t frames, motl_audio *out) {
    if (bad_shape(rate, channels, frames)) return MOTL_AUDIO_BAD_FORMAT + 1;
    struct motl_audio_device *d = new_device(DEVICE, rate, channels, frames);
    if (!d) return MOTL_AUDIO_UNEXPECTED + 1;
    AudioComponentDescription want = {kAudioUnitType_Output, kAudioUnitSubType_DefaultOutput, kAudioUnitManufacturer_Apple, 0, 0};
    AudioComponent component = AudioComponentFindNext(NULL, &want);
    if (!component || AudioComponentInstanceNew(component, &d->unit) != noErr) {
        free_device(d);
        return MOTL_AUDIO_NO_DEVICE + 1;
    }
    AudioStreamBasicDescription format;
    memset(&format, 0, sizeof format);
    format.mSampleRate = rate;
    format.mFormatID = kAudioFormatLinearPCM;
    format.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    format.mBytesPerPacket = 4 * channels;
    format.mFramesPerPacket = 1;
    format.mBytesPerFrame = 4 * channels;
    format.mChannelsPerFrame = channels;
    format.mBitsPerChannel = 32;
    uint32_t error = 0;
    if (AudioUnitSetProperty(d->unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &format, sizeof format) != noErr) {
        error = MOTL_AUDIO_BAD_FORMAT + 1;
    }
    UInt32 device_frames = frames, size = sizeof device_frames;
    if (!error) {
        /* Ask for the block size; the device may choose another. */
        AudioUnitSetProperty(d->unit, kAudioDevicePropertyBufferFrameSize, kAudioUnitScope_Global, 0, &device_frames, size);
        if (AudioUnitGetProperty(d->unit, kAudioDevicePropertyBufferFrameSize, kAudioUnitScope_Global, 0, &device_frames, &size) != noErr) {
            device_frames = 4096;
        }
        AURenderCallbackStruct callback = {render, d};
        if (AudioUnitSetProperty(d->unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &callback, sizeof callback) != noErr ||
            !make_ring(d, device_frames > 4096 ? 4096 : device_frames)) {
            error = MOTL_AUDIO_UNEXPECTED + 1;
        }
    }
    if (!error && AudioUnitInitialize(d->unit) != noErr) error = MOTL_AUDIO_NO_DEVICE + 1;
    if (!error && AudioOutputUnitStart(d->unit) != noErr) {
        AudioUnitUninitialize(d->unit);
        error = MOTL_AUDIO_NO_DEVICE + 1;
    }
    if (error) {
        AudioComponentInstanceDispose(d->unit);
        free_device(d);
        return error;
    }
    os_workgroup_t workgroup = NULL;
    size = sizeof workgroup;
    if (AudioUnitGetProperty(d->unit, kAudioOutputUnitProperty_OSWorkgroup, kAudioUnitScope_Global, 0, &workgroup, &size) == noErr) {
        d->workgroup = workgroup;
    }
    out->device = d;
    return 0;
}

/* A path from MotL bytes: no NUL inside, not empty, not too long. */
static char *c_path(const uint8_t *path, uint64_t len) {
    if (len == 0 || len >= PATH_MAX || memchr(path, 0, len)) return NULL;
    char *s = malloc(len + 1);
    if (!s) return NULL;
    memcpy(s, path, len);
    s[len] = 0;
    return s;
}

uint32_t motl_audio_record(const uint8_t *path, uint64_t path_len, uint32_t rate, uint32_t channels, uint32_t frames,
                           bool paced, motl_audio *out) {
    if (bad_shape(rate, channels, frames)) return MOTL_AUDIO_BAD_FORMAT + 1;
    struct motl_audio_device *d = new_device(paced ? PACED : UNPACED, rate, channels, frames);
    if (!d) return MOTL_AUDIO_UNEXPECTED + 1;
    d->path = c_path(path, path_len);
    if (d->path) {
        do {
            d->fd = open(d->path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW, 0644);
        } while (d->fd < 0 && errno == EINTR);
    }
    if (d->fd < 0) {
        free_device(d);
        return MOTL_AUDIO_CANNOT_WRITE + 1;
    }
    d->recorded_capacity = (uint64_t)rate * channels * 16;
    d->recorded = malloc(d->recorded_capacity * sizeof(float));
    int ok = d->recorded != NULL;
    if (ok && paced) {
        ok = make_ring(d, frames);
        if (ok) {
            pthread_attr_t attr;
            pthread_attr_init(&attr);
            pthread_attr_setstacksize(&attr, 1 << 20);
            ok = pthread_create(&d->pacer, &attr, pace, d) == 0;
            pthread_attr_destroy(&attr);
            d->pacer_started = ok;
        }
    }
    if (!ok) {
        close(d->fd);
        unlink(d->path);
        free_device(d);
        return MOTL_AUDIO_UNEXPECTED + 1;
    }
    out->device = d;
    return 0;
}

uint32_t motl_audio_write(motl_audio *device, const float *samples, uint64_t count) {
    struct motl_audio_device *d = device->device;
    if (count != d->block) return MOTL_AUDIO_BAD_BLOCK + 1;
    if (d->kind == UNPACED) {
        if (!grow(d, count)) return MOTL_AUDIO_UNEXPECTED + 1;
        memcpy(d->recorded + d->recorded_samples, samples, count * sizeof(float));
        d->recorded_samples += count;
        return 0;
    }
    if (!d->writer_set || !pthread_equal(d->writer, pthread_self())) {
        make_real_time(block_ns(d));
        if (d->workgroup) join(d->workgroup);
        d->writer = pthread_self();
        d->writer_set = 1;
    }
    uint64_t head = d->head;
    /* Wait for room. If the consumer takes nothing for a second, the
     * device is gone. */
    while (d->ring_samples - (head - load(&d->tail)) < count) {
        mach_timespec_t second = {1, 0};
        if (semaphore_timedwait(d->room, second) == KERN_OPERATION_TIMED_OUT &&
            d->ring_samples - (head - load(&d->tail)) < count) {
            return MOTL_AUDIO_DISCONNECTED + 1;
        }
    }
    ring_write(d, head, samples, count);
    store(&d->head, head + count);
    /* Start taking once the ring is full: the most the device can ask for
     * at once is then waiting. */
    if (!load_flag(&d->primed) && d->ring_samples - (head + count - load(&d->tail)) < d->block) {
        store_flag(&d->primed, 1);
        semaphore_signal(d->wake);
    }
    return 0;
}

uint64_t motl_audio_late_blocks(motl_audio *device) {
    return __atomic_load_n(&device->device->late, __ATOMIC_ACQUIRE);
}

static void put32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
    p[2] = (uint8_t)(v >> 16);
    p[3] = (uint8_t)(v >> 24);
}

/* The recording, as a 32-bit float WAV with a plain header. */
static int write_recording(struct motl_audio_device *d) {
    uint64_t bytes = d->recorded_samples * 4;
    if (bytes > 0xFFFFFFFFu - 36) return 0;
    uint8_t head[44];
    memcpy(head, "RIFF", 4);
    put32(head + 4, (uint32_t)(36 + bytes));
    memcpy(head + 8, "WAVEfmt ", 8);
    put32(head + 16, 16);
    put32(head + 20, 3 | d->channels << 16);
    put32(head + 24, d->rate);
    put32(head + 28, d->rate * d->channels * 4);
    put32(head + 32, d->channels * 4 | 32u << 16);
    memcpy(head + 36, "data", 4);
    put32(head + 40, (uint32_t)bytes);
    const uint8_t *parts[2] = {head, (const uint8_t *)d->recorded};
    uint64_t sizes[2] = {44, bytes};
    for (int i = 0; i < 2; i++) {
        uint64_t done = 0;
        while (done < sizes[i]) {
            ssize_t n = write(d->fd, parts[i] + done, sizes[i] - done);
            if (n < 0 && errno == EINTR) continue;
            if (n <= 0) return 0;
            done += (uint64_t)n;
        }
    }
    return 1;
}

uint32_t motl_audio_close(motl_audio device) {
    struct motl_audio_device *d = device.device;
    uint32_t error = 0;
    store_flag(&d->closing, 1);
    store_flag(&d->primed, 1);
    semaphore_signal(d->wake);
    if (d->kind == DEVICE) {
        /* Let the device play what was written: at most the ring's length,
         * with a second to spare. */
        uint64_t limit = mach_absolute_time() +
                         nanoseconds_to_ticks(d->ring_samples / d->channels * 1000000000u / d->rate + 1000000000u);
        while (load(&d->tail) != d->head && mach_absolute_time() < limit) {
            mach_timespec_t wait = {0, 10000000};
            semaphore_timedwait(d->room, wait);
        }
        AudioOutputUnitStop(d->unit);
        leave_now(d->workgroup);
        if (d->workgroup) os_release(d->workgroup);
        AudioUnitUninitialize(d->unit);
        AudioComponentInstanceDispose(d->unit);
    } else {
        if (d->pacer_started) pthread_join(d->pacer, NULL);
        int ok = write_recording(d);
        if (close(d->fd) != 0) ok = 0;
        if (!ok) {
            unlink(d->path);
            error = MOTL_AUDIO_CANNOT_WRITE + 1;
        }
    }
    free_device(d);
    return error;
}

/* MIDI */

#define MIDI_RING 1024

struct motl_midi_port {
    MIDIClientRef client;
    MIDIPortRef port;
    MIDIEndpointRef destination;
    pthread_mutex_t producers;
    motl_midi_message ring[MIDI_RING];
    uint64_t head, tail, dropped; /* atomic */
    int closing, active;          /* atomic */
};

static void midi_push(struct motl_midi_port *m, uint8_t status, uint8_t first, uint8_t second) {
    pthread_mutex_lock(&m->producers);
    uint64_t head = m->head;
    if (head - load(&m->tail) >= MIDI_RING) {
        __atomic_add_fetch(&m->dropped, 1, __ATOMIC_RELEASE);
    } else {
        motl_midi_message *slot = &m->ring[head % MIDI_RING];
        slot->status = status;
        slot->first = first;
        slot->second = second;
        store(&m->head, head + 1);
    }
    pthread_mutex_unlock(&m->producers);
}

/* How many 32-bit words a Universal MIDI Packet of this type has. */
static uint32_t ump_words(uint32_t type) {
    static const uint8_t words[16] = {1, 1, 1, 2, 2, 4, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4};
    return words[type & 15];
}

static void midi_events(struct motl_midi_port *m, const MIDIEventList *list) {
    __atomic_add_fetch(&m->active, 1, __ATOMIC_ACQ_REL);
    if (!load_flag(&m->closing)) {
        const MIDIEventPacket *packet = &list->packet[0];
        for (UInt32 i = 0; i < list->numPackets; i++) {
            UInt32 n = packet->wordCount;
            for (UInt32 w = 0; w < n;) {
                uint32_t word = packet->words[w];
                uint32_t type = word >> 28;
                /* MIDI 1.0 channel voice messages only. */
                if (type == 2) {
                    midi_push(m, (uint8_t)(word >> 16), (uint8_t)((word >> 8) & 0x7F), (uint8_t)(word & 0x7F));
                }
                w += ump_words(type);
            }
            packet = MIDIEventPacketNext(packet);
        }
    }
    __atomic_sub_fetch(&m->active, 1, __ATOMIC_ACQ_REL);
}

uint32_t motl_midi_open(const uint8_t *name, uint64_t name_len, motl_midi *out) {
    if (name_len == 0 || name_len > 255) return MOTL_MIDI_BAD_NAME + 1;
    CFStringRef cf_name = CFStringCreateWithBytes(NULL, name, (CFIndex)name_len, kCFStringEncodingUTF8, false);
    if (!cf_name) return MOTL_MIDI_BAD_NAME + 1;
    struct motl_midi_port *m = calloc(1, sizeof *m);
    if (!m || pthread_mutex_init(&m->producers, NULL) != 0) {
        free(m);
        CFRelease(cf_name);
        return MOTL_MIDI_UNEXPECTED + 1;
    }
    uint32_t error = 0;
    if (MIDIClientCreateWithBlock(cf_name, &m->client, NULL) != noErr) {
        error = MOTL_MIDI_UNAVAILABLE + 1;
    } else if (MIDIInputPortCreateWithProtocol(m->client, cf_name, kMIDIProtocol_1_0, &m->port,
                                               ^(const MIDIEventList *list, void *source) {
                                                 (void)source;
                                                 midi_events(m, list);
                                               }) != noErr ||
               MIDIDestinationCreateWithProtocol(m->client, cf_name, kMIDIProtocol_1_0, &m->destination,
                                                 ^(const MIDIEventList *list, void *source) {
                                                   (void)source;
                                                   midi_events(m, list);
                                                 }) != noErr) {
        error = MOTL_MIDI_UNAVAILABLE + 1;
    } else {
        ItemCount sources = MIDIGetNumberOfSources();
        for (ItemCount i = 0; i < sources; i++) {
            MIDIEndpointRef source = MIDIGetSource(i);
            if (source) MIDIPortConnectSource(m->port, source, NULL);
        }
    }
    CFRelease(cf_name);
    if (error) {
        if (m->client) MIDIClientDispose(m->client);
        pthread_mutex_destroy(&m->producers);
        free(m);
        return error;
    }
    out->port = m;
    return 0;
}

bool motl_midi_receive(motl_midi *input, motl_midi_message *out) {
    struct motl_midi_port *m = input->port;
    uint64_t tail = m->tail;
    if (load(&m->head) == tail) return false;
    *out = m->ring[tail % MIDI_RING];
    store(&m->tail, tail + 1);
    return true;
}

uint64_t motl_midi_dropped(motl_midi *input) {
    return __atomic_load_n(&input->port->dropped, __ATOMIC_ACQUIRE);
}

void motl_midi_close(motl_midi input) {
    struct motl_midi_port *m = input.port;
    store_flag(&m->closing, 1);
    MIDIEndpointDispose(m->destination);
    MIDIPortDispose(m->port);
    MIDIClientDispose(m->client);
    /* A callback that started before the dispose may still be running. */
    while (__atomic_load_n(&m->active, __ATOMIC_ACQUIRE) != 0) usleep(1000);
    pthread_mutex_destroy(&m->producers);
    free(m);
}

/* Standard input */

uint32_t motl_read_standard_input(uint8_t *buf, uint64_t len, uint32_t timeout_ms, uint64_t *count) {
    struct pollfd p = {0, POLLIN, 0};
    int ready;
    do {
        ready = poll(&p, 1, timeout_ms == 0 ? -1 : (int)(timeout_ms > INT_MAX ? INT_MAX : timeout_ms));
    } while (ready < 0 && errno == EINTR);
    if (ready < 0) return MOTL_INPUT_IO + 1;
    if (ready == 0) return MOTL_INPUT_TIMED_OUT + 1;
    ssize_t n;
    do {
        n = read(0, buf, len > SSIZE_MAX ? SSIZE_MAX : len);
    } while (n < 0 && errno == EINTR);
    if (n < 0) return errno == EIO ? MOTL_INPUT_IO + 1 : MOTL_INPUT_UNEXPECTED + 1;
    *count = (uint64_t)n;
    return 0;
}
