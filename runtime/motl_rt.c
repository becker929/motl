/* MotL runtime, v0.2: buffered stdout, traps, exit, files, sockets, time,
 * formatting and the test harness. Trusted C. */
#include "motl_rt.h"

#include <arpa/inet.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static char out_buf[65536];
static size_t out_len = 0;

/* Writes everything or reports failure. Used for stdout and stderr. */
static bool write_fd_all(int fd, const char *bytes, size_t len) {
    while (len > 0) {
        ssize_t n = write(fd, bytes, len);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return false;
        bytes += n;
        len -= (size_t)n;
    }
    return true;
}

/* stderr is the last resort: if it is gone, there is no one left to tell. */
static void write_err(const char *bytes, size_t len) {
    (void)write_fd_all(2, bytes, len);
}

static void write_err_str(const char *s) {
    write_err(s, strlen(s));
}

/* The threads of a together block (SPEC.md section 8.7) share the print
 * buffer. One lock keeps each print call's text whole. A trap or exit takes
 * it too and never gives it back, so it flushes a buffer that no other thread
 * is writing, and other threads' output waits until the process is gone. It
 * is recursive because a print that can't flush traps while it holds it. */
static pthread_mutex_t out_lock;
static pthread_once_t out_once = PTHREAD_ONCE_INIT;

static void out_lock_init(void) {
    pthread_mutexattr_t kind;
    if (pthread_mutexattr_init(&kind) != 0 || pthread_mutexattr_settype(&kind, PTHREAD_MUTEX_RECURSIVE) != 0 ||
        pthread_mutex_init(&out_lock, &kind) != 0) {
        write_err_str("trap: internal\n");
        _exit(101);
    }
    (void)pthread_mutexattr_destroy(&kind);
}

static void out_enter(void) {
    if (pthread_once(&out_once, out_lock_init) != 0 || pthread_mutex_lock(&out_lock) != 0) {
        write_err_str("trap: internal\n");
        _exit(101);
    }
}

static void out_leave(void) {
    (void)pthread_mutex_unlock(&out_lock);
}

static bool flush_out_quiet(void) {
    bool ok;
    out_enter();
    ok = write_fd_all(1, out_buf, out_len);
    out_len = 0;
    out_leave();
    return ok;
}

static __attribute__((noreturn)) void trap_named(const char *name) {
    out_enter();
    (void)flush_out_quiet();
    write_err("trap: ", 6);
    write_err_str(name);
    write_err("\n", 1);
    _exit(101);
}

static void flush_out(void) {
    if (!flush_out_quiet()) trap_named("io");
}

void motl_trap(int kind) {
    static const char *const names[] = {"overflow", "divide_by_zero", "exit_range", "bounds", "shift_range", "conversion", "io", "depth"};
    if (kind < 0 || kind > MOTL_TRAP_DEPTH) trap_named("internal");
    trap_named(names[kind]);
}

uint32_t motl_depth_enter(uint32_t depth, uint32_t limit) {
    if (depth >= limit) motl_trap(MOTL_TRAP_DEPTH);
    return depth + 1;
}

void motl_trap_internal(void) {
    trap_named("internal");
}

void motl_print(const char *bytes, size_t len) {
    out_enter();
    while (len > 0) {
        size_t room = sizeof out_buf - out_len;
        size_t take = len < room ? len : room;
        memcpy(out_buf + out_len, bytes, take);
        out_len += take;
        bytes += take;
        len -= take;
        if (out_len == sizeof out_buf) flush_out();
    }
    out_leave();
}

void motl_print_bytes(const uint8_t *bytes, uint64_t len) {
    /* uint8_t and char have the same representation; print copies bytes. */
    out_enter();
    while (len > 0) {
        size_t room = sizeof out_buf - out_len;
        size_t take = len < room ? (size_t)len : room;
        memcpy(out_buf + out_len, bytes, take);
        out_len += take;
        bytes += take;
        len -= take;
        if (out_len == sizeof out_buf) flush_out();
    }
    out_leave();
}

void motl_print_error(const uint8_t *bytes, uint64_t len) {
    bool ok;
    out_enter();
    flush_out();
    /* uint8_t and char have the same representation. */
    ok = write_fd_all(2, (const char *)bytes, (size_t)len);
    out_leave();
    if (!ok) trap_named("io");
}

const uint8_t *motl_text(const char *text) {
    /* uint8_t and char have the same representation. */
    return (const uint8_t *)text;
}

/* Decimal digits of mag, most significant first, into digits[]; returns the count. */
static size_t u64_digits(uint64_t mag, char digits[20]) {
    char rev[20];
    size_t n = 0;
    size_t i;
    do {
        rev[n] = (char)('0' + (int)(mag % 10));
        n = n + 1;
        mag = mag / 10;
    } while (mag != 0);
    for (i = 0; i < n; i++) digits[i] = rev[n - 1 - i];
    return n;
}

void motl_print_u64(uint64_t value) {
    char digits[20];
    size_t n = u64_digits(value, digits);
    motl_print(digits, n);
}

void motl_print_i64(int64_t value) {
    out_enter();
    if (value < 0) {
        motl_print("-", 1);
        motl_print_u64((uint64_t)0 - (uint64_t)value);  /* defined for INT64_MIN too */
    } else {
        motl_print_u64((uint64_t)value);
    }
    out_leave();
}

void motl_print_bool(bool value) {
    if (value) motl_print("true", 4);
    else motl_print("false", 5);
}

/* The fewest significant digits, 1 to `most`, whose correctly rounded value
 * reads back as x (SPEC.md section 6, "Printing floats"). x is finite and
 * positive. Writes the digits, with no point, to digits[] and returns how
 * many; *exponent is the power of ten of the first digit. */
static int shortest_digits(double x, bool single, char digits[24], int *exponent) {
    char text[48];
    const char *at;
    int most = single ? 9 : 17;
    int p, n = 0, e = 0;
    bool negative = false;
    for (p = 0; p < most; p++) {
        snprintf(text, sizeof text, "%.*e", p, x);
        if (single ? strtof(text, NULL) == (float)x : strtod(text, NULL) == x) break;
    }
    /* text is "D.DDDe+XX" or "De-XX": digits, then the exponent. */
    for (at = text; *at != 'e' && *at != '\0'; at++) {
        if (*at >= '0' && *at <= '9' && n < 24) digits[n++] = *at;
    }
    if (*at == 'e') at++;
    if (*at == '-') negative = true;
    if (*at == '-' || *at == '+') at++;
    for (; *at >= '0' && *at <= '9'; at++) e = e * 10 + (*at - '0');
    *exponent = negative ? -e : e;
    return n;
}

static void print_float(double x, bool single) {
    char digits[24];
    char out[64];
    size_t len = 0;
    int n, e, i;
    if (x != x) {
        motl_print("nan", 3);
        return;
    }
    if (signbit(x)) {
        out[len++] = '-';
        x = -x;
    }
    if (x == HUGE_VAL) {
        motl_print(out, len);
        motl_print("infinity", 8);
        return;
    }
    if (x == 0.0) {
        motl_print(out, len);
        motl_print("0.0", 3);
        return;
    }
    n = shortest_digits(x, single, digits, &e);
    if (e > -7 && e < 21) {
        if (e >= 0) {
            for (i = 0; i <= e; i++) out[len++] = i < n ? digits[i] : '0';
            out[len++] = '.';
            if (n > e + 1) {
                for (i = e + 1; i < n; i++) out[len++] = digits[i];
            } else {
                out[len++] = '0';
            }
        } else {
            out[len++] = '0';
            out[len++] = '.';
            for (i = 0; i < -e - 1; i++) out[len++] = '0';
            for (i = 0; i < n; i++) out[len++] = digits[i];
        }
        motl_print(out, len);
        return;
    }
    out[len++] = digits[0];
    if (n > 1) {
        out[len++] = '.';
        for (i = 1; i < n; i++) out[len++] = digits[i];
    }
    out[len++] = 'e';
    motl_print(out, len);
    if (e < 0) motl_print_i64(e);
    else motl_print_u64((uint64_t)e);
}

void motl_print_f32(float value) {
    out_enter();
    print_float((double)value, true);
    out_leave();
}

void motl_print_f64(double value) {
    out_enter();
    print_float(value, false);
    out_leave();
}

void motl_exit_now(int64_t code) {
    out_enter();
    flush_out();
    _exit((int)code);
}

void motl_start(void) {}

static uint64_t argument_total = 0;
static char **argument_values = NULL;

void motl_arguments(int argc, char **argv) {
    if (argc > 1 && argv != NULL) {
        argument_total = (uint64_t)(argc - 1);
        argument_values = argv + 1;
    }
}

uint64_t motl_argument_count(void) {
    return argument_total;
}

uint32_t motl_argument_length(uint64_t index, uint64_t *length) {
    if (index >= argument_total || argument_values == NULL) return MOTL_ARGUMENT_MISSING + 1;
    *length = (uint64_t)strlen(argument_values[index]);
    return 0;
}

uint32_t motl_argument_copy(uint64_t index, uint8_t *buf, uint64_t len, uint64_t *count) {
    size_t n;
    if (index >= argument_total || argument_values == NULL) return MOTL_ARGUMENT_MISSING + 1;
    n = strlen(argument_values[index]);
    if ((uint64_t)n > len) return MOTL_ARGUMENT_NO_ROOM + 1;
    memcpy(buf, argument_values[index], n);
    *count = (uint64_t)n;
    return 0;
}

int motl_finish(void) {
    out_enter();
    flush_out();
    out_leave();
    return 0;
}

/* regions */

/* Every program is built with AddressSanitizer (SPEC.md section 14.1), whose
 * allocator by default aborts when it can't give memory. A region that can't
 * be had is the error memory_error.no_memory instead, so the allocator must
 * return NULL like the system's. */
const char *__asan_default_options(void);
const char *__asan_default_options(void) {
    return "allocator_may_return_null=1";
}

/* more than 1 TiB in all is never given (SPEC.md section 9.6) */
#define MOTL_REGION_MOST ((uint64_t)1 << 40)

/* A zeroed block of bytes bytes after its header, which points to before;
 * NULL if the system won't give it. */
static uint8_t *region_block(uint64_t bytes, uint8_t *before) {
    uint8_t *block;
    if (bytes > (uint64_t)SIZE_MAX - MOTL_REGION_HEADER) return NULL;
    block = calloc((size_t)bytes + MOTL_REGION_HEADER, 1);
    if (block != NULL) memcpy(block, &before, sizeof before);
    return block;
}

uint32_t motl_region_create(uint64_t bytes, motl_region *out) {
    uint8_t *block = NULL;
    if (bytes > 0) {
        if (bytes > MOTL_REGION_MOST) return MOTL_MEMORY_NO_MEMORY + 1;
        block = region_block(bytes, NULL);
        if (block == NULL) return MOTL_MEMORY_NO_MEMORY + 1;
    }
    out->block = block;
    out->size = bytes;
    out->used = 0;
    out->first = bytes;
    out->total = bytes;
    return 0;
}

uint32_t motl_region_take(motl_region *memory, uint64_t count, uint64_t size, void **out) {
    /* used <= size <= 2^40, so rounding it up to 16 can't overflow */
    uint64_t start = (memory->used + 15) / 16 * 16;
    uint64_t bytes, grow;
    uint8_t *block;
    if (size != 0 && count > UINT64_MAX / size) return MOTL_MEMORY_NO_ROOM + 1;
    bytes = count * size;
    if (bytes == 0) {
        *out = NULL;
        return 0;
    }
    if (memory->block != NULL && start <= memory->size && bytes <= memory->size - start) {
        *out = memory->block + MOTL_REGION_HEADER + start;
        memory->used = start + bytes;
        return 0;
    }
    /* another block: as big as the first, or as the take */
    grow = bytes > memory->first ? bytes : memory->first;
    if (grow > MOTL_REGION_MOST - memory->total) return MOTL_MEMORY_NO_ROOM + 1;
    block = region_block(grow, memory->block);
    if (block == NULL) return MOTL_MEMORY_NO_ROOM + 1;
    memory->block = block;
    memory->size = grow;
    memory->used = bytes;
    memory->total += grow;
    *out = block + MOTL_REGION_HEADER;
    return 0;
}

void motl_region_release(motl_region memory) {
    uint8_t *block = memory.block;
    while (block != NULL) {
        uint8_t *before;
        memcpy(&before, block, sizeof before);
        free(block);
        block = before;
    }
}

/* lists */

uint32_t motl_list_add(motl_region *memory, void *p, uint64_t *n, uint64_t *room, const void *value, uint64_t size,
                       void **out) {
    uint8_t *values = p;
    void *moved = NULL;
    uint64_t more;
    uint32_t code;
    *out = p;
    if (*n >= *room) {
        if (*room > UINT64_MAX / 2) return MOTL_MEMORY_NO_ROOM + 1;
        more = *room == 0 ? 8 : *room * 2;
        code = motl_region_take(memory, more, size, &moved);
        if (code != 0) return code;
        if (*n > 0 && size > 0) memcpy(moved, p, (size_t)(*n * size));
        values = moved;
        *room = more;
        *out = moved;
    }
    if (size > 0) memcpy(values + *n * size, value, (size_t)size);
    *n += 1;
    return 0;
}

uint64_t motl_list_shorten(uint64_t length, uint64_t n) {
    if (length > n) motl_trap(MOTL_TRAP_BOUNDS);
    return length;
}

/* tables */

/* Each slot is `stride` bytes: the key's hash, its length, a pointer to its
 * copy (NULL while the slot is empty), then the value's bytes. */
struct motl_table_state {
    uint64_t mask;
    uint64_t capacity;
    uint64_t count;
    uint64_t size;
    uint64_t stride;
    uint8_t *slots;
};

typedef struct { uint64_t hash; uint64_t len; uint8_t *key; } table_slot;

#define MOTL_TABLE_MOST 16777216u

static uint64_t table_hash(const uint8_t *key, uint64_t len) {
    uint64_t hash = 14695981039346656037u, i;
    for (i = 0; i < len; i++) hash = (hash ^ key[i]) * 1099511628211u;
    return hash;
}

static uint8_t *table_at(motl_table_state *t, uint64_t i) {
    return t->slots + (i & t->mask) * t->stride;
}

/* The slot holding key, or the empty slot where it would go. There is
 * always an empty slot, since count <= capacity < slots. */
static uint8_t *table_slot_of(motl_table_state *t, const uint8_t *key, uint64_t len, uint64_t hash) {
    uint64_t i = hash;
    for (;;) {
        uint8_t *at = table_at(t, i);
        table_slot s;
        memcpy(&s, at, sizeof s);
        if (s.key == NULL) return at;
        if (s.hash == hash && s.len == len && (len == 0 || memcmp(s.key, key, (size_t)len) == 0)) return at;
        i = i + 1;
    }
}

uint32_t motl_table_create(uint64_t capacity, uint64_t size, motl_table *out) {
    motl_table_state *t;
    uint64_t slots = 1, stride;
    if (capacity < 1 || capacity > MOTL_TABLE_MOST) return MOTL_MEMORY_NO_ROOM + 1;
    while (slots < capacity * 2) slots = slots * 2;
    /* more than 1 TiB is never given, as for a region (SPEC.md section 9.6) */
    if (size > ((uint64_t)1 << 40)) return MOTL_MEMORY_NO_MEMORY + 1;
    stride = sizeof(table_slot) + (size + 7) / 8 * 8;
    if (stride > ((uint64_t)1 << 40) / slots || slots * stride > (uint64_t)SIZE_MAX) return MOTL_MEMORY_NO_MEMORY + 1;
    t = calloc(1, sizeof *t);
    if (t == NULL) return MOTL_MEMORY_NO_MEMORY + 1;
    t->slots = calloc((size_t)slots, (size_t)stride);
    if (t->slots == NULL) {
        free(t);
        return MOTL_MEMORY_NO_MEMORY + 1;
    }
    t->mask = slots - 1;
    t->capacity = capacity;
    t->size = size;
    t->stride = stride;
    out->state = t;
    return 0;
}

uint32_t motl_table_put(motl_table *entries, const uint8_t *key, uint64_t len, const void *value) {
    motl_table_state *t = entries->state;
    uint64_t hash = table_hash(key, len);
    uint8_t *at = table_slot_of(t, key, len, hash);
    table_slot s;
    memcpy(&s, at, sizeof s);
    if (s.key == NULL) {
        if (t->count >= t->capacity) return MOTL_MEMORY_NO_ROOM + 1;
        if (len > (uint64_t)SIZE_MAX - 1) return MOTL_MEMORY_NO_MEMORY + 1;
        /* one byte more, so an empty key still has a copy that isn't NULL */
        s.key = malloc((size_t)len + 1);
        if (s.key == NULL) return MOTL_MEMORY_NO_MEMORY + 1;
        if (len > 0) memcpy(s.key, key, (size_t)len);
        s.hash = hash;
        s.len = len;
        memcpy(at, &s, sizeof s);
        t->count = t->count + 1;
    }
    if (t->size > 0) memcpy(at + sizeof s, value, (size_t)t->size);
    return 0;
}

bool motl_table_find(motl_table *entries, const uint8_t *key, uint64_t len, void *out) {
    motl_table_state *t = entries->state;
    uint8_t *at = table_slot_of(t, key, len, table_hash(key, len));
    table_slot s;
    memcpy(&s, at, sizeof s);
    if (s.key == NULL) return false;
    if (t->size > 0) memcpy(out, at + sizeof s, (size_t)t->size);
    return true;
}

void motl_table_release(motl_table entries) {
    motl_table_state *t = entries.state;
    uint64_t i;
    for (i = 0; i <= t->mask; i++) {
        table_slot s;
        memcpy(&s, table_at(t, i), sizeof s);
        free(s.key);
    }
    free(t->slots);
    free(t);
}

/* queues */

/* Dmitry Vyukov's bounded multi-producer, multi-consumer queue. There are
 * `slots` cells, a power of two, `stride` bytes apart: each is a sequence
 * number and then a message's bytes. enqueue_pos and dequeue_pos count every
 * send and receive ever claimed, and a cell's sequence number says whose
 * turn it is: pos when it is free for the send at pos, pos + 1 when it holds
 * that send's message, pos + slots when the receive at pos is done with it.
 * A sender or receiver claims a position with a compare-and-swap, copies the
 * message, then publishes the new sequence number with a release store that
 * the next owner's acquire load sees. Nothing ever waits: a cell that isn't
 * ready is full for a sender and empty for a receiver. capacity may be less
 * than slots, so a sender also counts the messages waiting. The two
 * positions sit on separate cache lines. */
struct motl_queue_state {
    uint64_t enqueue_pos;
    uint8_t apart_1[120];
    uint64_t dequeue_pos;
    uint8_t apart_2[120];
    uint64_t mask;
    uint64_t capacity;
    uint64_t size;
    uint64_t stride;
    uint8_t *cells;
};

#define MOTL_QUEUE_MOST 16777216u

static uint64_t *queue_cell(motl_queue_state *q, uint64_t pos) {
    return (uint64_t *)(void *)(q->cells + (pos & q->mask) * q->stride);
}

uint32_t motl_queue_create(uint64_t capacity, uint64_t size, motl_queue *out) {
    motl_queue_state *q;
    uint64_t slots = 1, stride, i;
    if (capacity < 1 || capacity > MOTL_QUEUE_MOST) return MOTL_MEMORY_NO_ROOM + 1;
    while (slots < capacity) slots = slots * 2;
    /* more than 1 TiB is never given, as for a region (SPEC.md section 9.6) */
    if (size > ((uint64_t)1 << 40)) return MOTL_MEMORY_NO_MEMORY + 1;
    stride = 8 + (size + 7) / 8 * 8;
    if (stride > ((uint64_t)1 << 40) / slots || slots * stride > (uint64_t)SIZE_MAX) return MOTL_MEMORY_NO_MEMORY + 1;
    q = calloc(1, sizeof *q);
    if (q == NULL) return MOTL_MEMORY_NO_MEMORY + 1;
    q->cells = calloc((size_t)slots, (size_t)stride);
    if (q->cells == NULL) {
        free(q);
        return MOTL_MEMORY_NO_MEMORY + 1;
    }
    q->mask = slots - 1;
    q->capacity = capacity;
    q->size = size;
    q->stride = stride;
    for (i = 0; i < slots; i++) __atomic_store_n(queue_cell(q, i), i, __ATOMIC_RELAXED);
    out->state = q;
    return 0;
}

uint32_t motl_queue_send(motl_queue *messages, const void *message) {
    motl_queue_state *q = messages->state;
    uint64_t pos = __atomic_load_n(&q->enqueue_pos, __ATOMIC_RELAXED);
    uint64_t *cell;
    for (;;) {
        uint64_t seq, taken;
        cell = queue_cell(q, pos);
        seq = __atomic_load_n(cell, __ATOMIC_ACQUIRE);
        if (seq == pos) {
            /* free; but capacity messages may be waiting in the other cells */
            taken = __atomic_load_n(&q->dequeue_pos, __ATOMIC_RELAXED);
            if (pos >= taken && pos - taken >= q->capacity) return MOTL_QUEUE_FULL + 1;
            if (__atomic_compare_exchange_n(&q->enqueue_pos, &pos, pos + 1, false, __ATOMIC_RELAXED, __ATOMIC_RELAXED)) break;
            /* another sender claimed pos first; pos is now the next position */
        } else if (seq < pos) {
            /* the message from a lap ago is still there, or still being copied out */
            return MOTL_QUEUE_FULL + 1;
        } else {
            /* another sender claimed pos and filled it; start again from the newest position */
            pos = __atomic_load_n(&q->enqueue_pos, __ATOMIC_RELAXED);
        }
    }
    memcpy(cell + 1, message, (size_t)q->size);
    __atomic_store_n(cell, pos + 1, __ATOMIC_RELEASE);
    return 0;
}

bool motl_queue_receive(motl_queue *messages, void *out) {
    motl_queue_state *q = messages->state;
    uint64_t pos = __atomic_load_n(&q->dequeue_pos, __ATOMIC_RELAXED);
    uint64_t *cell;
    for (;;) {
        uint64_t seq;
        cell = queue_cell(q, pos);
        seq = __atomic_load_n(cell, __ATOMIC_ACQUIRE);
        if (seq == pos + 1) {
            if (__atomic_compare_exchange_n(&q->dequeue_pos, &pos, pos + 1, false, __ATOMIC_RELAXED, __ATOMIC_RELAXED)) break;
            /* another receiver claimed pos first; pos is now the next position */
        } else if (seq < pos + 1) {
            /* empty, or the send at pos is still copying its message in */
            return false;
        } else {
            pos = __atomic_load_n(&q->dequeue_pos, __ATOMIC_RELAXED);
        }
    }
    memcpy(out, cell + 1, (size_t)q->size);
    __atomic_store_n(cell, pos + q->mask + 1, __ATOMIC_RELEASE);
    return true;
}

void motl_queue_release(motl_queue messages) {
    if (messages.state == NULL) return;
    free(messages.state->cells);
    free(messages.state);
}

/* together */

static void *task_main(void *task) {
    motl_task *t = task;
    t->run(t->args);
    return NULL;
}

void motl_together(motl_task *tasks, uint64_t count, uint64_t stack) {
    pthread_t *threads;
    pthread_attr_t attr;
    uint64_t i, page;
    long got = sysconf(_SC_PAGESIZE);
    if (count == 0) return;
    /* a stack is a whole number of pages, and at least the system's least */
    page = got > 0 ? (uint64_t)got : 16384;
    if (stack < (uint64_t)PTHREAD_STACK_MIN) stack = (uint64_t)PTHREAD_STACK_MIN;
    if (stack > ((uint64_t)1 << 40) || count > SIZE_MAX / sizeof *threads) trap_named("thread");
    stack = (stack + page - 1) / page * page;
    threads = calloc((size_t)count, sizeof *threads);
    if (threads == NULL) trap_named("thread");
    if (pthread_attr_init(&attr) != 0 || pthread_attr_setstacksize(&attr, (size_t)stack) != 0) trap_named("thread");
    for (i = 0; i < count; i++) {
        if (pthread_create(&threads[i], &attr, task_main, &tasks[i]) != 0) trap_named("thread");
    }
    (void)pthread_attr_destroy(&attr);
    for (i = 0; i < count; i++) (void)pthread_join(threads[i], NULL);
    free(threads);
}

/* expect */

static void err_i64(int64_t value) {
    char digits[20];
    size_t n;
    if (value < 0) {
        write_err("-", 1);
        n = u64_digits((uint64_t)0 - (uint64_t)value, digits);
    } else {
        n = u64_digits((uint64_t)value, digits);
    }
    write_err(digits, n);
}

static void err_u64(uint64_t value) {
    char digits[20];
    size_t n = u64_digits(value, digits);
    write_err(digits, n);
}

static void err_bool(bool value) {
    write_err_str(value ? "true" : "false");
}

static void expect_head(const char *kind, const char *where) {
    out_enter();
    (void)flush_out_quiet();
    write_err("trap: ", 6);
    write_err_str(kind);
    write_err(" at ", 4);
    write_err_str(where);
}

void motl_expect(bool ok, const char *where) {
    if (ok) return;
    expect_head("expect", where);
    write_err("\n", 1);
    _exit(101);
}

void motl_trap_reason(const char *reason, uint64_t len, const char *where) {
    expect_head("trap", where);
    write_err(": ", 2);
    write_err(reason, (size_t)len);
    write_err("\n", 1);
    _exit(101);
}

void motl_expect_eq_i64(int64_t got, int64_t expected, const char *where) {
    if (got == expected) return;
    expect_head("expect_equal", where);
    write_err(": got ", 6);
    err_i64(got);
    write_err(", expected ", 11);
    err_i64(expected);
    write_err("\n", 1);
    _exit(101);
}

void motl_expect_eq_u64(uint64_t got, uint64_t expected, const char *where) {
    if (got == expected) return;
    expect_head("expect_equal", where);
    write_err(": got ", 6);
    err_u64(got);
    write_err(", expected ", 11);
    err_u64(expected);
    write_err("\n", 1);
    _exit(101);
}

void motl_expect_eq_bool(bool got, bool expected, const char *where) {
    if (got == expected) return;
    expect_head("expect_equal", where);
    write_err(": got ", 6);
    err_bool(got);
    write_err(", expected ", 11);
    err_bool(expected);
    write_err("\n", 1);
    _exit(101);
}

/* Error mapping. Each returns the ordinal plus 1. */

static uint32_t io_err(int e) {
    if (e == EPIPE) return MOTL_IO_BROKEN_PIPE + 1;
    if (e == ENOSPC || e == EDQUOT) return MOTL_IO_NO_SPACE + 1;
    if (e == EIO) return MOTL_IO_IO + 1;
    return MOTL_IO_UNEXPECTED + 1;
}

static uint32_t file_err(int e) {
    if (e == ENOENT) return MOTL_FILE_NOT_FOUND + 1;
    if (e == EACCES || e == EPERM) return MOTL_FILE_PERMISSION_DENIED + 1;
    if (e == EEXIST) return MOTL_FILE_ALREADY_EXISTS + 1;
    if (e == EISDIR) return MOTL_FILE_IS_DIRECTORY + 1;
    if (e == ENOTDIR) return MOTL_FILE_NOT_DIRECTORY + 1;
    if (e == ENOSPC || e == EDQUOT) return MOTL_FILE_NO_SPACE + 1;
    if (e == EMFILE || e == ENFILE) return MOTL_FILE_TOO_MANY_OPEN + 1;
    if (e == ENAMETOOLONG) return MOTL_FILE_BAD_PATH + 1;
    if (e == EIO) return MOTL_FILE_IO + 1;
    return MOTL_FILE_UNEXPECTED + 1;
}

static uint32_t net_err(int e) {
    if (e == EADDRINUSE) return MOTL_NET_ADDRESS_IN_USE + 1;
    if (e == EADDRNOTAVAIL) return MOTL_NET_ADDRESS_UNAVAILABLE + 1;
    if (e == EACCES || e == EPERM) return MOTL_NET_PERMISSION_DENIED + 1;
    if (e == ECONNRESET || e == EPIPE || e == ECONNABORTED) return MOTL_NET_CONNECTION_RESET + 1;
    if (e == ETIMEDOUT || e == EAGAIN || e == EWOULDBLOCK) return MOTL_NET_TIMED_OUT + 1;
    if (e == EMFILE || e == ENFILE) return MOTL_NET_TOO_MANY_OPEN + 1;
    return MOTL_NET_UNEXPECTED + 1;
}

/* Standard output */

uint32_t motl_write_stdout(const uint8_t *bytes, uint64_t len, uint64_t *count) {
    uint64_t done = 0;
    uint32_t err = 0;
    out_enter();
    if (!flush_out_quiet()) err = io_err(errno);
    while (err == 0 && done < len) {
        ssize_t n = write(1, bytes + done, (size_t)(len - done));
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) err = io_err(errno);
        else if (n == 0) err = MOTL_IO_IO + 1;
        else done += (uint64_t)n;
    }
    out_leave();
    if (err != 0) return err;
    *count = len;
    return 0;
}

/* Standard input. One read of what is waiting, after waiting at most
 * timeout_ms for something to be (0: no limit). */
uint32_t motl_read_standard_input(uint8_t *buf, uint64_t len, uint32_t timeout_ms, uint64_t *count) {
    struct pollfd p;
    int ready;
    ssize_t n;
    p.fd = 0;
    p.events = POLLIN;
    p.revents = 0;
    do {
        ready = poll(&p, 1, timeout_ms == 0 ? -1 : (timeout_ms > 2147483647u ? 2147483647 : (int)timeout_ms));
    } while (ready < 0 && errno == EINTR);
    if (ready < 0) return MOTL_INPUT_IO + 1;
    if (ready == 0) return MOTL_INPUT_TIMED_OUT + 1;
    do {
        n = read(0, buf, len > SSIZE_MAX ? SSIZE_MAX : (size_t)len);
    } while (n < 0 && errno == EINTR);
    if (n < 0) return errno == EIO ? MOTL_INPUT_IO + 1 : MOTL_INPUT_UNEXPECTED + 1;
    *count = (uint64_t)n;
    return 0;
}

/* Files */

/* Copies a path into a NUL-terminated buffer; false if it's not a valid path. */
static bool c_path(const uint8_t *path, uint64_t len, char out[1024]) {
    uint64_t i;
    if (len == 0 || len > 1023) return false;
    for (i = 0; i < len; i++) {
        if (path[i] == 0) return false;
        out[i] = (char)path[i];
    }
    out[len] = 0;
    return true;
}

static uint32_t open_path(const uint8_t *path, uint64_t len, int flags, motl_file *out) {
    char cpath[1024];
    int fd;
    if (!c_path(path, len, cpath)) return MOTL_FILE_BAD_PATH + 1;
    do {
        fd = open(cpath, flags | O_CLOEXEC, 0644);
    } while (fd < 0 && errno == EINTR);
    if (fd < 0) return file_err(errno);
    if ((flags & O_ACCMODE) == O_RDONLY) {
        struct stat st;
        if (fstat(fd, &st) == 0 && S_ISDIR(st.st_mode)) {
            close(fd);
            return MOTL_FILE_IS_DIRECTORY + 1;
        }
    }
    out->fd = fd;
    return 0;
}

uint32_t motl_file_open_read(const uint8_t *path, uint64_t path_len, motl_file *out) {
    return open_path(path, path_len, O_RDONLY, out);
}

uint32_t motl_file_create(const uint8_t *path, uint64_t path_len, motl_file *out) {
    return open_path(path, path_len, O_WRONLY | O_CREAT | O_EXCL, out);
}

uint32_t motl_file_read(motl_file *handle, uint8_t *buf, uint64_t len, uint64_t *count) {
    ssize_t n;
    do {
        n = read(handle->fd, buf, (size_t)len);
    } while (n < 0 && errno == EINTR);
    if (n < 0) return file_err(errno);
    *count = (uint64_t)n;
    return 0;
}

uint32_t motl_file_write(motl_file *handle, const uint8_t *bytes, uint64_t len, uint64_t *count) {
    uint64_t done = 0;
    while (done < len) {
        ssize_t n = write(handle->fd, bytes + done, (size_t)(len - done));
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) return file_err(errno);
        if (n == 0) return MOTL_FILE_IO + 1;
        done += (uint64_t)n;
    }
    *count = len;
    return 0;
}

/* True if dir has an entry whose name is exactly name[0..len], byte for
 * byte. On a volume that folds case or Unicode normalization, open() would
 * also find other spellings; readdir returns the names as stored. */
static bool exact_entry(int dir, const char *name, size_t len, uint32_t *err) {
    DIR *d;
    struct dirent *e;
    bool found = false;
    int copy = dup(dir);
    if (copy < 0) {
        *err = file_err(errno);
        return false;
    }
    d = fdopendir(copy);
    if (d == NULL) {
        *err = file_err(errno);
        close(copy);
        return false;
    }
    errno = 0;
    while ((e = readdir(d)) != NULL) {
        if (strlen(e->d_name) == len && memcmp(e->d_name, name, len) == 0) {
            found = true;
            break;
        }
    }
    *err = found ? 0 : (errno != 0 ? file_err(errno) : MOTL_FILE_NOT_FOUND + 1);
    closedir(d);
    return found;
}

/* The rules for path in SPEC.md section 9.2: names joined by single '/',
 * no '.', '..' or empty name, each 1 to 255 bytes. */
static bool under_path_ok(const uint8_t *path, uint64_t len) {
    uint64_t i = 0;
    if (len == 0 || len > 1023) return false;
    while (i <= len) {
        uint64_t j = i;
        while (j < len && path[j] != '/') {
            if (path[j] == 0) return false;
            j++;
        }
        if (j == i || j - i > 255) return false;
        if (path[i] == '.' && (j - i == 1 || (j - i == 2 && path[i + 1] == '.'))) return false;
        if (j == len) return true;
        i = j + 1;
        if (i == len) return false; /* a trailing '/' */
    }
    return false;
}

uint32_t motl_file_open_under(const uint8_t *root, uint64_t root_len, const uint8_t *path, uint64_t path_len,
                              motl_file *out) {
    char croot[1024];
    char name[256];
    int dir;
    uint64_t i = 0;
    if (!c_path(root, root_len, croot) || !under_path_ok(path, path_len)) return MOTL_FILE_BAD_PATH + 1;
    do {
        dir = open(croot, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    } while (dir < 0 && errno == EINTR);
    if (dir < 0) return file_err(errno);
    for (;;) {
        struct stat st;
        uint32_t err = 0;
        uint64_t j = i;
        bool last;
        int fd;
        while (j < path_len && path[j] != '/') j++;
        memcpy(name, path + i, (size_t)(j - i));
        name[j - i] = 0;
        last = j == path_len;
        if (!exact_entry(dir, name, (size_t)(j - i), &err)) {
            close(dir);
            return err;
        }
        if (fstatat(dir, name, &st, AT_SYMLINK_NOFOLLOW) != 0) {
            err = file_err(errno);
            close(dir);
            return err;
        }
        if (S_ISLNK(st.st_mode)) {
            close(dir);
            return MOTL_FILE_IS_LINK + 1;
        }
        if (!last) {
            if (!S_ISDIR(st.st_mode)) {
                close(dir);
                return MOTL_FILE_NOT_DIRECTORY + 1;
            }
            do {
                fd = openat(dir, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
            } while (fd < 0 && errno == EINTR);
            err = fd < 0 ? (errno == ELOOP ? MOTL_FILE_IS_LINK + 1 : file_err(errno)) : 0;
            close(dir);
            if (fd < 0) return err;
            dir = fd;
            i = j + 1;
            continue;
        }
        if (S_ISDIR(st.st_mode)) {
            close(dir);
            return MOTL_FILE_IS_DIRECTORY + 1;
        }
        if (!S_ISREG(st.st_mode)) {
            close(dir);
            return MOTL_FILE_NOT_REGULAR + 1;
        }
        /* O_NONBLOCK so a FIFO swapped in since the fstatat can't block the open. */
        do {
            fd = openat(dir, name, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
        } while (fd < 0 && errno == EINTR);
        err = fd < 0 ? (errno == ELOOP ? MOTL_FILE_IS_LINK + 1 : file_err(errno)) : 0;
        close(dir);
        if (fd < 0) return err;
        if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
            close(fd);
            return MOTL_FILE_NOT_REGULAR + 1;
        }
        (void)fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) & ~O_NONBLOCK);
        out->fd = fd;
        return 0;
    }
}

uint32_t motl_file_size(motl_file *handle, uint64_t *size) {
    struct stat st;
    if (fstat(handle->fd, &st) != 0) return file_err(errno);
    *size = st.st_size < 0 ? 0 : (uint64_t)st.st_size;
    return 0;
}

uint32_t motl_file_close(motl_file handle) {
    /* close is not retried on EINTR: on macOS the descriptor is gone either way. */
    if (close(handle.fd) != 0 && errno != EINTR) return file_err(errno);
    return 0;
}

uint32_t motl_file_remove(const uint8_t *path, uint64_t path_len) {
    char cpath[1024];
    int r;
    if (!c_path(path, path_len, cpath)) return MOTL_FILE_BAD_PATH + 1;
    do {
        r = unlink(cpath);
    } while (r != 0 && errno == EINTR);
    if (r != 0) {
        int e = errno;
        /* unlink refuses a directory with EPERM on macOS and EISDIR on Linux. */
        if (e == EPERM || e == EISDIR) {
            struct stat st;
            if (lstat(cpath, &st) == 0 && S_ISDIR(st.st_mode)) return MOTL_FILE_IS_DIRECTORY + 1;
        }
        return file_err(e);
    }
    return 0;
}

/* folder_list */

typedef struct {
    char *name;
    size_t len;
} folder_name;

/* Byte order, as memcmp orders them; the start of a name comes first. */
static int folder_name_order(const void *a, const void *b) {
    const folder_name *x = a;
    const folder_name *y = b;
    size_t n = x->len < y->len ? x->len : y->len;
    int c = memcmp(x->name, y->name, n);
    if (c != 0) return c;
    return x->len < y->len ? -1 : (x->len > y->len ? 1 : 0);
}

static void folder_names_free(folder_name *names, size_t count) {
    size_t i;
    for (i = 0; i < count; i++) free(names[i].name);
    free(names);
}

/* Every entry of dir but . and .., copied; fails with a file_error code. */
static uint32_t folder_read(DIR *dir, folder_name **out, size_t *out_count) {
    folder_name *names = NULL;
    size_t count = 0, room = 0;
    for (;;) {
        struct dirent *entry;
        size_t len;
        errno = 0;
        entry = readdir(dir);
        if (entry == NULL) {
            if (errno != 0) {
                uint32_t err = file_err(errno);
                folder_names_free(names, count);
                return err;
            }
            break;
        }
        len = strlen(entry->d_name);
        if ((len == 1 && entry->d_name[0] == '.') || (len == 2 && entry->d_name[0] == '.' && entry->d_name[1] == '.')) {
            continue;
        }
        if (count == room) {
            size_t bigger = room == 0 ? 16 : room * 2;
            folder_name *grown = realloc(names, bigger * sizeof *grown);
            if (grown == NULL) {
                folder_names_free(names, count);
                return MOTL_FILE_UNEXPECTED + 1;
            }
            names = grown;
            room = bigger;
        }
        names[count].name = malloc(len == 0 ? 1 : len);
        if (names[count].name == NULL) {
            folder_names_free(names, count);
            return MOTL_FILE_UNEXPECTED + 1;
        }
        memcpy(names[count].name, entry->d_name, len);
        names[count].len = len;
        count = count + 1;
    }
    *out = names;
    *out_count = count;
    return 0;
}

uint32_t motl_folder_list(const uint8_t *path, uint64_t path_len, uint8_t *buf, uint64_t len, uint64_t *count) {
    char cpath[1024];
    DIR *dir;
    folder_name *names = NULL;
    size_t n = 0, i;
    uint64_t total = 0, at = 0;
    uint32_t err;
    if (!c_path(path, path_len, cpath)) return MOTL_FILE_BAD_PATH + 1;
    do {
        dir = opendir(cpath);
    } while (dir == NULL && errno == EINTR);
    if (dir == NULL) return file_err(errno);
    err = folder_read(dir, &names, &n);
    (void)closedir(dir);
    if (err != 0) return err;
    if (n > 1) qsort(names, n, sizeof *names, folder_name_order);
    for (i = 0; i < n; i++) total = total + (uint64_t)names[i].len + 1;
    if (total > len) {
        folder_names_free(names, n);
        return MOTL_FILE_NO_ROOM + 1;
    }
    for (i = 0; i < n; i++) {
        memcpy(buf + at, names[i].name, names[i].len);
        at = at + (uint64_t)names[i].len;
        buf[at] = 0;
        at = at + 1;
    }
    folder_names_free(names, n);
    *count = total;
    return 0;
}

/* path_kind_of */

uint32_t motl_path_kind_of(const uint8_t *path, uint64_t path_len, uint32_t *kind) {
    char cpath[1024];
    struct stat info;
    int r;
    if (!c_path(path, path_len, cpath)) return MOTL_FILE_BAD_PATH + 1;
    do {
        r = stat(cpath, &info);
    } while (r != 0 && errno == EINTR);
    if (r != 0) {
        if (errno == ENOENT || errno == ENOTDIR) {
            *kind = MOTL_PATH_KIND_MISSING;
            return 0;
        }
        return file_err(errno);
    }
    *kind = S_ISDIR(info.st_mode) ? MOTL_PATH_KIND_FOLDER : MOTL_PATH_KIND_FILE;
    return 0;
}

/* file tables */

#define MOTL_FILE_TABLE_MOST 65536u

uint32_t motl_file_table_create(uint64_t capacity, motl_file_table *out) {
    motl_file *files;
    if (capacity < 1 || capacity > MOTL_FILE_TABLE_MOST) return MOTL_MEMORY_NO_ROOM + 1;
    files = calloc((size_t)capacity, sizeof *files);
    if (files == NULL) return MOTL_MEMORY_NO_MEMORY + 1;
    out->files = files;
    out->count = 0;
    out->capacity = capacity;
    return 0;
}

/* Opens path with flags into the next place of table. */
static uint32_t table_open(motl_file_table *table, const uint8_t *path, uint64_t len, int flags, uint64_t *place) {
    uint32_t r;
    if (table->count >= table->capacity) return MOTL_FILE_TOO_MANY_OPEN + 1;
    r = open_path(path, len, flags, &table->files[table->count]);
    if (r != 0) return r;
    *place = table->count;
    table->count += 1;
    return 0;
}

uint32_t motl_file_table_create_file(motl_file_table *table, const uint8_t *path, uint64_t path_len, uint64_t *place) {
    return table_open(table, path, path_len, O_WRONLY | O_CREAT | O_EXCL, place);
}

uint32_t motl_file_table_open_read(motl_file_table *table, const uint8_t *path, uint64_t path_len, uint64_t *place) {
    return table_open(table, path, path_len, O_RDONLY, place);
}

uint32_t motl_file_table_write(motl_file_table *table, uint64_t place, const uint8_t *bytes, uint64_t len,
                               uint64_t *count) {
    if (place >= table->count) motl_trap(MOTL_TRAP_BOUNDS);
    return motl_file_write(&table->files[place], bytes, len, count);
}

uint32_t motl_file_table_read(motl_file_table *table, uint64_t place, uint8_t *buf, uint64_t len, uint64_t *count) {
    if (place >= table->count) motl_trap(MOTL_TRAP_BOUNDS);
    return motl_file_read(&table->files[place], buf, len, count);
}

uint32_t motl_file_table_close(motl_file_table table) {
    uint32_t first = 0;
    uint64_t i;
    for (i = 0; i < table.count; i++) {
        uint32_t r = motl_file_close(table.files[i]);
        if (first == 0) first = r;
    }
    free(table.files);
    return first;
}

/* Sockets */

static void no_sigpipe(int fd) {
    int one = 1;
    (void)setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
}

uint32_t motl_tcp_listen(uint8_t a, uint8_t b, uint8_t c, uint8_t d, uint16_t port, uint32_t backlog, motl_listener *out) {
    struct sockaddr_in addr;
    int one = 1;
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return net_err(errno);
    (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
    no_sigpipe(fd);
    if (setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) != 0) {
        int e = errno;
        close(fd);
        return net_err(e);
    }
    memset(&addr, 0, sizeof addr);
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    addr.sin_addr.s_addr = htonl(((uint32_t)a << 24) | ((uint32_t)b << 16) | ((uint32_t)c << 8) | (uint32_t)d);
    if (bind(fd, (struct sockaddr *)&addr, sizeof addr) != 0 || listen(fd, backlog > 1024 ? 1024 : (int)backlog) != 0) {
        int e = errno;
        close(fd);
        return net_err(e);
    }
    out->fd = fd;
    return 0;
}

uint32_t motl_tcp_accept(motl_listener *server, motl_conn *out) {
    int fd;
    do {
        fd = accept(server->fd, NULL, NULL);
    } while (fd < 0 && (errno == EINTR || errno == ECONNABORTED));
    if (fd < 0) return net_err(errno);
    (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
    no_sigpipe(fd);
    out->fd = fd;
    return 0;
}

/* Waits until fd is ready for events; 0 when ready, else an error ordinal + 1. */
static uint32_t wait_fd(int fd, short events, uint32_t timeout_ms) {
    struct pollfd p;
    int r;
    p.fd = fd;
    p.events = events;
    p.revents = 0;
    do {
        r = poll(&p, 1, timeout_ms == 0 ? -1 : (timeout_ms > 2147483647u ? 2147483647 : (int)timeout_ms));
    } while (r < 0 && errno == EINTR);
    if (r < 0) return net_err(errno);
    if (r == 0) return MOTL_NET_TIMED_OUT + 1;
    return 0;
}

uint32_t motl_conn_read(motl_conn *peer, uint8_t *buf, uint64_t len, uint32_t timeout_ms, uint64_t *count) {
    ssize_t n;
    uint32_t w = wait_fd(peer->fd, POLLIN, timeout_ms);
    if (w != 0) return w;
    do {
        n = recv(peer->fd, buf, (size_t)len, 0);
    } while (n < 0 && errno == EINTR);
    if (n < 0) return net_err(errno);
    *count = (uint64_t)n;
    return 0;
}

uint32_t motl_conn_write(motl_conn *peer, const uint8_t *bytes, uint64_t len, uint32_t timeout_ms, uint64_t *count) {
    uint64_t done = 0;
    while (done < len) {
        ssize_t n;
        uint32_t w = wait_fd(peer->fd, POLLOUT, timeout_ms);
        if (w != 0) return w;
        n = send(peer->fd, bytes + done, (size_t)(len - done), 0);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) return net_err(errno);
        done += (uint64_t)n;
    }
    *count = len;
    return 0;
}

static uint64_t mono_ms(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) trap_named("internal");
    return (uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u;
}

/* SPEC.md section 9.3: end of data, then read and drop until the peer
 * closes, at most linger_ms in all, then close. Nothing is left unread, so
 * the close can't become a reset. */
uint32_t motl_conn_close(motl_conn peer, uint32_t linger_ms) {
    uint32_t err = 0;
    uint64_t deadline = mono_ms() + linger_ms;
    uint8_t scrap[4096];
    if (shutdown(peer.fd, SHUT_WR) != 0 && errno != ENOTCONN) err = net_err(errno);
    while (err == 0) {
        ssize_t n;
        uint32_t wait = 0;
        if (linger_ms != 0) {
            uint64_t now = mono_ms();
            if (now >= deadline) {
                err = MOTL_NET_TIMED_OUT + 1;
                break;
            }
            wait = (uint32_t)(deadline - now);
        }
        err = wait_fd(peer.fd, POLLIN, wait);
        if (err != 0) break;
        do {
            n = recv(peer.fd, scrap, sizeof scrap, 0);
        } while (n < 0 && errno == EINTR);
        if (n == 0) break;
        if (n < 0) err = net_err(errno);
    }
    if (close(peer.fd) != 0 && errno != EINTR && err == 0) err = net_err(errno);
    return err;
}

void motl_conn_abort(motl_conn peer) {
    struct linger now = {1, 0};
    (void)setsockopt(peer.fd, SOL_SOCKET, SO_LINGER, &now, sizeof now);
    (void)close(peer.fd);
}

uint32_t motl_listener_close(motl_listener server) {
    if (close(server.fd) != 0 && errno != EINTR) return net_err(errno);
    return 0;
}

/* Time */

uint64_t motl_clock_mono_ns(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) trap_named("internal");
    return (uint64_t)ts.tv_sec * 1000000000u + (uint64_t)ts.tv_nsec;
}

void motl_sleep_ms(uint32_t ms) {
    struct timespec req, rem;
    req.tv_sec = (time_t)(ms / 1000u);
    req.tv_nsec = (long)(ms % 1000u) * 1000000L;
    while (nanosleep(&req, &rem) != 0 && errno == EINTR) req = rem;
}

/* Math (motl_rt.h says why these aren't inline) */

float motl_sin_f32(float a) { return sinf(a); }
float motl_cos_f32(float a) { return cosf(a); }
float motl_tan_f32(float a) { return tanf(a); }
float motl_tanh_f32(float a) { return tanhf(a); }
float motl_exp_f32(float a) { return expf(a); }
float motl_log_f32(float a) { return logf(a); }
float motl_log10_f32(float a) { return log10f(a); }
float motl_pow_f32(float a, float b) { return powf(a, b); }
double motl_sin_f64(double a) { return sin(a); }
double motl_cos_f64(double a) { return cos(a); }
double motl_tan_f64(double a) { return tan(a); }
double motl_tanh_f64(double a) { return tanh(a); }
double motl_exp_f64(double a) { return exp(a); }
double motl_log_f64(double a) { return log(a); }
double motl_log10_f64(double a) { return log10(a); }
double motl_pow_f64(double a, double b) { return pow(a, b); }

/* Formatting */

uint32_t motl_format_u64(uint8_t *buf, uint64_t len, uint64_t pos, uint64_t value, uint64_t *count) {
    char digits[20];
    size_t n = u64_digits(value, digits);
    if (pos > len || n > len - pos) return MOTL_FORMAT_NO_ROOM + 1;
    memcpy(buf + pos, digits, n);
    *count = n;
    return 0;
}

uint32_t motl_copy_bytes(uint8_t *dst, uint64_t dst_len, uint64_t pos, const uint8_t *src, uint64_t src_len, uint64_t *count) {
    if (pos > dst_len || src_len > dst_len - pos) return MOTL_FORMAT_NO_ROOM + 1;
    if (src_len > 0) memcpy(dst + pos, src, (size_t)src_len);
    *count = src_len;
    return 0;
}

/* Test harness */

static uint32_t test_count = 0;
static const char *const *test_names = NULL;
static int64_t test_one = -1;

void motl_test_start(int argc, char **argv, uint32_t count, const char *const *names) {
    test_count = count;
    test_names = names;
    if (argc == 3 && strcmp(argv[1], "--one") == 0) {
        char *end = NULL;
        long n = strtol(argv[2], &end, 10);
        if (end == argv[2] || *end != 0 || n < 0 || (unsigned long)n >= count) {
            write_err_str("usage: --one N, where N is a test index from 0\n");
            _exit(2);
        }
        test_one = (int64_t)n;
    } else if (argc != 1) {
        write_err_str("usage: run with no arguments, or --one N\n");
        _exit(2);
    }
}

static void out_str(const char *s) {
    motl_print(s, strlen(s));
}

/* Prints a child's stderr, each line indented five spaces. */
static void print_indented(const char *text, size_t len) {
    size_t i = 0;
    while (i < len) {
        size_t j = i;
        while (j < len && text[j] != '\n') j++;
        motl_print("     ", 5);
        motl_print(text + i, j - i);
        motl_print("\n", 1);
        i = j + 1;
    }
}

int64_t motl_test_next(void) {
    uint32_t i, passed = 0, failed = 0;
    static char err_text[16384];
    if (test_one >= 0) return test_one;
    for (i = 0; i < test_count; i++) {
        int fds[2];
        pid_t pid;
        int status = 0;
        size_t got = 0;
        flush_out();
        if (pipe(fds) != 0) trap_named("internal");
        pid = fork();
        if (pid < 0) trap_named("internal");
        if (pid == 0) {
            close(fds[0]);
            if (dup2(fds[1], 2) < 0) _exit(101);
            close(fds[1]);
            return (int64_t)i;
        }
        close(fds[1]);
        for (;;) {
            ssize_t n = read(fds[0], err_text + got, sizeof err_text - got);
            if (n < 0 && errno == EINTR) continue;
            if (n <= 0) break;
            got += (size_t)n;
            if (got == sizeof err_text) {
                char sink[512];
                while (read(fds[0], sink, sizeof sink) > 0) {}
                break;
            }
        }
        close(fds[0]);
        while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {}
        if (WIFEXITED(status) && WEXITSTATUS(status) == 0) {
            out_str("ok   ");
            out_str(test_names[i]);
            out_str("\n");
            passed++;
        } else {
            out_str("FAIL ");
            out_str(test_names[i]);
            out_str("\n");
            if (got > 0) print_indented(err_text, got);
            else if (WIFSIGNALED(status)) out_str("     killed by a signal\n");
            failed++;
        }
    }
    motl_print_u64(test_count);
    out_str(test_count == 1 ? " test: " : " tests: ");
    motl_print_u64(passed);
    out_str(" passed, ");
    motl_print_u64(failed);
    out_str(" failed\n");
    flush_out();
    _exit(failed == 0 ? 0 : 1);
}

void motl_test_pass(void) {
    out_enter();
    flush_out();
    _exit(0);
}
