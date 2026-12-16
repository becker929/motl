/* MotL runtime, v0.2. Trusted C: every function here is fully defined for
 * every input. Checked arithmetic uses plain comparisons, no compiler
 * builtins, so it also compiles under CompCert.
 *
 * This header is the complete interface between emitted C and the runtime
 * (SPEC.md section 14.3). Its comments are part of the spec. */
#ifndef MOTL_RT_H
#define MOTL_RT_H

#include <float.h>
#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* Trap kinds. A trap flushes stdout, writes "trap: KIND\n" to stderr and
 * exits with status 101. */
#define MOTL_TRAP_OVERFLOW 0
#define MOTL_TRAP_DIVIDE_BY_ZERO 1
#define MOTL_TRAP_EXIT_RANGE 2
#define MOTL_TRAP_BOUNDS 3
#define MOTL_TRAP_SHIFT_RANGE 4
#define MOTL_TRAP_CONVERSION 5
#define MOTL_TRAP_IO 6
#define MOTL_TRAP_DEPTH 7

__attribute__((noreturn)) void motl_trap(int kind);
/* For a switch default that the compiler knows can't be reached. Writes
 * "trap: internal" and exits with status 101. */
__attribute__((noreturn)) void motl_trap_internal(void);

#include "motl_ops.h"

/* The math operations that aren't exact (SPEC.md section 6): each calls the
 * C library's function. They are here, not inline in motl_ops.h, so that the
 * library is what computes them. Inline, clang folds a call with a constant
 * argument at compile time (an f32 one in double), and turns a sine and a
 * cosine of the same value into one sincos call; either can change the last
 * bit, and the interpreter couldn't follow. */
float motl_sin_f32(float a);
float motl_cos_f32(float a);
float motl_tan_f32(float a);
float motl_tanh_f32(float a);
float motl_exp_f32(float a);
float motl_log_f32(float a);
float motl_log10_f32(float a);
float motl_pow_f32(float a, float b);
double motl_sin_f64(double a);
double motl_cos_f64(double a);
double motl_tan_f64(double a);
double motl_tanh_f64(double a);
double motl_exp_f64(double a);
double motl_log_f64(double a);
double motl_log10_f64(double a);
double motl_pow_f64(double a, double b);

/* A program's main passes its arguments here, after motl_start(). A test
 * build doesn't, so it has none (SPEC.md section 9.5). */
void motl_arguments(int argc, char **argv);
uint64_t motl_argument_count(void);
/* The length of argument index in bytes; missing when there is no such argument. */
uint32_t motl_argument_length(uint64_t index, uint64_t *length);
uint32_t motl_argument_copy(uint64_t index, uint8_t *buf, uint64_t len, uint64_t *count);

/* Program start and end. main calls motl_start() first and returns
 * motl_finish(), which flushes stdout and returns 0. */
void motl_start(void);
int motl_finish(void);

/* Output, buffered. A failed write traps "io". */
void motl_print(const char *bytes, size_t len);
void motl_print_i64(int64_t value);
void motl_print_u64(uint64_t value);
void motl_print_bool(bool value);
/* The fewest digits that read back as the same value (SPEC.md section 6). */
void motl_print_f32(float value);
void motl_print_f64(double value);
void motl_print_bytes(const uint8_t *bytes, uint64_t len);
/* print_error: flushes the print buffer, then writes every byte to
 * standard error, unbuffered. A failed write traps "io". */
void motl_print_error(const uint8_t *bytes, uint64_t len);
/* A string literal's bytes, for a slice of u8: its own storage, which
 * lives as long as the program (SPEC.md section 14.2). */
const uint8_t *motl_text(const char *text);
__attribute__((noreturn)) void motl_exit_now(int64_t code);

static inline void motl_exit(int64_t code) {
    if (code < 0 || code > 255) motl_trap(MOTL_TRAP_EXIT_RANGE);
    motl_exit_now(code);
}

/* expect and expect_equal. `where` is the call's location as the spec writes
 * it ("12:5" or "src/parse.motl:12:5"). */
void motl_expect(bool ok, const char *where);
void motl_expect_eq_i64(int64_t got, int64_t expected, const char *where);
void motl_expect_eq_u64(uint64_t got, uint64_t expected, const char *where);
void motl_expect_eq_bool(bool got, bool expected, const char *where);
/* trap(reason: "..."): flushes stdout, writes "trap: trap at WHERE: REASON"
 * and a newline to stderr, and exits with status 101 (SPEC.md section 10).
 * `reason` is the string's `len` bytes. */
__attribute__((noreturn)) void motl_trap_reason(const char *reason, uint64_t len, const char *where);

/* Bounds. Each returns its first argument, or traps "bounds". */
static inline uint64_t motl_check_index(uint64_t index, uint64_t len) {
    if (index >= len) motl_trap(MOTL_TRAP_BOUNDS);
    return index;
}
/* lo <= hi <= len. Returns lo. */
static inline uint64_t motl_check_slice(uint64_t lo, uint64_t hi, uint64_t len) {
    if (lo > hi || hi > len) motl_trap(MOTL_TRAP_BOUNDS);
    return lo;
}

/* Recursion (SPEC.md section 8.8). A function that says `recurses limit`
 * calls this first with its caller's depth in its cycle, 0 from outside
 * it. It traps "depth" unless depth < limit, and gives the call's own
 * depth, depth + 1, which it passes to the calls it makes in its cycle.
 * It never gives 0, but it isn't inline, so clang can't tell: the emitted
 * C returns when it is 0, and clang never finds a function whose every
 * path calls itself (-Winfinite-recursion). */
uint32_t motl_depth_enter(uint32_t depth, uint32_t limit);

/* Handles. Move-only in MotL; plain structs here. */
typedef struct { int32_t fd; } motl_file;
/* A file table (SPEC.md section 9.2): up to capacity open files, held in
 * places numbered from 0 in the order they were opened; count are held. */
typedef struct { motl_file *files; uint64_t count; uint64_t capacity; } motl_file_table;
typedef struct { int32_t fd; } motl_listener;
typedef struct { int32_t fd; } motl_conn;
/* A region (SPEC.md section 9.6): memory reserved at run time in blocks,
 * taken from in order and released all at once. block is the newest block,
 * or NULL while a region of 0 bytes has none. Each block begins with a
 * header of MOTL_REGION_HEADER bytes that points to the block before it,
 * and its memory follows: size bytes, of which used are taken. first is
 * the first block's size, and total the size of every block together. */
typedef struct { uint8_t *block; uint64_t size; uint64_t used; uint64_t first; uint64_t total; } motl_region;
#define MOTL_REGION_HEADER 16
/* A queue (SPEC.md section 9.7): messages of one value type passed between
 * threads. The state lives on the heap, so every thread that has a pointer
 * to the handle sees the same queue. */
typedef struct motl_queue_state motl_queue_state;
typedef struct { motl_queue_state *state; } motl_queue;
/* A table (SPEC.md section 9.10): values found by byte keys. The state
 * lives on the heap. */
typedef struct motl_table_state motl_table_state;
typedef struct { motl_table_state *state; } motl_table;

/* Every fallible function returns 0 on success, or the error variant's
 * ordinal plus 1 (SPEC.md section 9.4). Results come back through the last
 * parameter, which is written only on success. */

/* io_error ordinals */
#define MOTL_IO_BROKEN_PIPE 0
#define MOTL_IO_NO_SPACE 1
#define MOTL_IO_IO 2
#define MOTL_IO_UNEXPECTED 3
/* file_error ordinals */
#define MOTL_FILE_NOT_FOUND 0
#define MOTL_FILE_PERMISSION_DENIED 1
#define MOTL_FILE_ALREADY_EXISTS 2
#define MOTL_FILE_IS_DIRECTORY 3
#define MOTL_FILE_NOT_DIRECTORY 4
#define MOTL_FILE_NO_SPACE 5
#define MOTL_FILE_TOO_MANY_OPEN 6
#define MOTL_FILE_BAD_PATH 7
#define MOTL_FILE_IS_LINK 8
#define MOTL_FILE_NOT_REGULAR 9
#define MOTL_FILE_NO_ROOM 10
#define MOTL_FILE_IO 11
#define MOTL_FILE_UNEXPECTED 12
/* net_error ordinals */
#define MOTL_NET_ADDRESS_IN_USE 0
#define MOTL_NET_ADDRESS_UNAVAILABLE 1
#define MOTL_NET_PERMISSION_DENIED 2
#define MOTL_NET_CONNECTION_RESET 3
#define MOTL_NET_TIMED_OUT 4
#define MOTL_NET_TOO_MANY_OPEN 5
#define MOTL_NET_UNEXPECTED 6
/* format_error ordinals */
#define MOTL_FORMAT_NO_ROOM 0

/* argument_error ordinals */
#define MOTL_ARGUMENT_MISSING 0
#define MOTL_ARGUMENT_NO_ROOM 1
/* memory_error ordinals */
#define MOTL_MEMORY_NO_MEMORY 0
#define MOTL_MEMORY_NO_ROOM 1
/* queue_error ordinals */
#define MOTL_QUEUE_FULL 0
/* input_error ordinals */
#define MOTL_INPUT_TIMED_OUT 0
#define MOTL_INPUT_IO 1
#define MOTL_INPUT_UNEXPECTED 2

/* Regions (SPEC.md section 9.6). The memory starts zeroed and is never reused
 * before the region is released, so everything taken starts at zero.
 * motl_region_take takes count elements of size bytes each, aligned to 16
 * bytes from the start of the newest block's memory. When they don't fit
 * there, it takes a new block from the system, as big as the first block
 * or as the take, whichever is bigger, and they start it; the rest of the
 * old block is never used. A take of no bytes gives NULL and changes
 * nothing. no_room: count * size overflows, the blocks would hold more
 * than 2^40 bytes in all, or the system gives no block; the region is as
 * it was. *out is written only on success. The emitted C passes the
 * element size as sizeof(T), the one sizeof the emitted-C checker allows.
 * motl_region_release frees every block. */
uint32_t motl_region_create(uint64_t bytes, motl_region *out);
uint32_t motl_region_take(motl_region *memory, uint64_t count, uint64_t size, void **out);
void motl_region_release(motl_region memory);

/* Lists (SPEC.md section 9.11): n values of size bytes each at p, with room
 * for room of them, in memory. motl_list_add copies the value at value
 * after the last one. When the list is full, it takes room for twice as
 * many from the region (8 for an empty list) with motl_region_take, copies
 * the n values there and adds; the old piece stays in the region, unused.
 * *out is where the values are now: p, unless they moved. On no_room (the
 * region can't give the piece), nothing changes and *out is p. The emitted
 * C passes the value's size as sizeof(T), the one sizeof the emitted-C
 * checker allows. motl_list_shorten gives length, or traps "bounds" if it
 * is more than n. */
uint32_t motl_list_add(motl_region *memory, void *p, uint64_t *n, uint64_t *room, const void *value, uint64_t size,
                       void **out);
uint64_t motl_list_shorten(uint64_t length, uint64_t n);

/* Queues (SPEC.md section 9.7): bounded, lock-free, any number of senders
 * and receivers, after Dmitry Vyukov's bounded MPMC queue. capacity is from
 * 1 to 16777216 (otherwise no_room); size is the message's size in bytes,
 * which the emitted C passes as sizeof(T). Each message is copied in and
 * out by size. motl_queue_send fails with full when capacity messages are
 * waiting (and, while another thread is still copying a message out, it may
 * find the queue full a little early); it never waits. motl_queue_receive
 * copies the oldest message to *out and returns true, or returns false and
 * writes nothing when there is none; it never waits. Messages one thread
 * sends are received in the order it sent them. Only send and receive may
 * run on several threads at once; create and release take and give back
 * memory. */
uint32_t motl_queue_create(uint64_t capacity, uint64_t size, motl_queue *out);
uint32_t motl_queue_send(motl_queue *messages, const void *message);
bool motl_queue_receive(motl_queue *messages, void *out);
void motl_queue_release(motl_queue messages);

/* Tables (SPEC.md section 9.10): open addressing by the keys' FNV-1a hash,
 * with a power of two of slots, at least twice capacity. capacity is from 1
 * to 16777216 (otherwise no_room); size is the value's size in bytes, which
 * the emitted C passes as sizeof(T). motl_table_put copies the key and the
 * value in; it fails with no_room when the key is new and the table holds
 * capacity keys, or with no_memory when the key's copy can't be had, and
 * then the table is as it was. motl_table_find copies the key's value to
 * *out and returns true, or returns false and writes nothing. */
uint32_t motl_table_create(uint64_t capacity, uint64_t size, motl_table *out);
uint32_t motl_table_put(motl_table *entries, const uint8_t *key, uint64_t len, const void *value);
bool motl_table_find(motl_table *entries, const uint8_t *key, uint64_t len, void *out);
void motl_table_release(motl_table entries);

/* together (SPEC.md section 8.7): a task is a function of the emitted file
 * and a pointer to its arguments. motl_together runs each of the count tasks
 * on a new thread whose stack is at least stack bytes, and returns when every
 * one has returned. If a thread can't be started, it traps "thread". Output
 * is locked, so each print call's text stays whole, and a trap or exit on
 * any thread ends the program. A program's main runs m_main the same way,
 * as one task, so it has the stack the budget asks for (section 14.2). */
typedef struct { void (*run)(void *args); void *args; } motl_task;
void motl_together(motl_task *tasks, uint64_t count, uint64_t stack);

/* write_stdout: flushes the print buffer, then writes every byte. */
uint32_t motl_write_stdout(const uint8_t *bytes, uint64_t len, uint64_t *count);
/* read_standard_input (SPEC.md section 9.1): one read of at most len bytes
 * of standard input, waiting at most timeout_ms for the first (0: no
 * limit). count 0 means the end of the input. Nothing waiting in time:
 * timed_out. */
uint32_t motl_read_standard_input(uint8_t *buf, uint64_t len, uint32_t timeout_ms, uint64_t *count);

uint32_t motl_file_open_read(const uint8_t *path, uint64_t path_len, motl_file *out);
/* Fails with already_exists if the file exists. Mode 0644. */
uint32_t motl_file_create(const uint8_t *path, uint64_t path_len, motl_file *out);
/* One read: count is 0 at the end of the file. */
uint32_t motl_file_read(motl_file *handle, uint8_t *buf, uint64_t len, uint64_t *count);
/* Writes every byte; count is len. */
uint32_t motl_file_write(motl_file *handle, const uint8_t *bytes, uint64_t len, uint64_t *count);
/* SPEC.md section 9.2: a regular file inside root, every name matched
 * byte for byte, no symbolic links. */
uint32_t motl_file_open_under(const uint8_t *root, uint64_t root_len, const uint8_t *path, uint64_t path_len,
                              motl_file *out);
uint32_t motl_file_size(motl_file *handle, uint64_t *size);
uint32_t motl_file_close(motl_file handle);
/* SPEC.md section 9.2: removes the entry path, a file or a symbolic link
 * itself. A directory fails with is_directory and is left as it was. */
uint32_t motl_file_remove(const uint8_t *path, uint64_t path_len);

/* SPEC.md section 9.2: the names in the folder path, but . and .., sorted
 * by their bytes, each followed by a zero byte, at the start of buf. A
 * list that doesn't fit is no_room, and buf is left as it was. */
uint32_t motl_folder_list(const uint8_t *path, uint64_t path_len, uint8_t *buf, uint64_t len, uint64_t *count);

/* SPEC.md section 9.2: what is at path, following links: a folder, a
 * file (anything else that is there), or nothing. ENOENT and ENOTDIR are
 * missing; any other failure to look is an error. */
#define MOTL_PATH_KIND_FILE 0u
#define MOTL_PATH_KIND_FOLDER 1u
#define MOTL_PATH_KIND_MISSING 2u
uint32_t motl_path_kind_of(const uint8_t *path, uint64_t path_len, uint32_t *kind);

/* File tables (SPEC.md section 9.2). capacity is from 1 to 65536
 * (otherwise memory_error no_room). create_file and open_read open a file
 * as motl_file_create and motl_file_open_read do, put it in the next
 * place and give that place's number; a full table is too_many_open, and
 * then nothing is opened or created. write and read are motl_file_write
 * and motl_file_read on the file in place; a place that holds no file
 * traps "bounds". close closes every file, in place order, and frees the
 * table, whatever fails; it fails with the first file's error. */
uint32_t motl_file_table_create(uint64_t capacity, motl_file_table *out);
uint32_t motl_file_table_create_file(motl_file_table *table, const uint8_t *path, uint64_t path_len, uint64_t *place);
uint32_t motl_file_table_open_read(motl_file_table *table, const uint8_t *path, uint64_t path_len, uint64_t *place);
uint32_t motl_file_table_write(motl_file_table *table, uint64_t place, const uint8_t *bytes, uint64_t len,
                               uint64_t *count);
uint32_t motl_file_table_read(motl_file_table *table, uint64_t place, uint8_t *buf, uint64_t len, uint64_t *count);
uint32_t motl_file_table_close(motl_file_table table);

/* address is a.b.c.d. SO_REUSEADDR and SO_NOSIGPIPE are set. */
uint32_t motl_tcp_listen(uint8_t a, uint8_t b, uint8_t c, uint8_t d, uint16_t port, uint32_t backlog, motl_listener *out);
uint32_t motl_tcp_accept(motl_listener *server, motl_conn *out);
/* One read, waiting at most timeout_ms (0: no limit). count 0: the peer closed. */
uint32_t motl_conn_read(motl_conn *peer, uint8_t *buf, uint64_t len, uint32_t timeout_ms, uint64_t *count);
/* Writes every byte, each wait at most timeout_ms; count is len. */
uint32_t motl_conn_write(motl_conn *peer, const uint8_t *bytes, uint64_t len, uint32_t timeout_ms, uint64_t *count);
/* SPEC.md section 9.3: end of data, read and drop until the peer closes,
 * at most linger_ms (0: no limit), then close. Never resets. */
uint32_t motl_conn_close(motl_conn peer, uint32_t linger_ms);
/* Resets the connection now. */
void motl_conn_abort(motl_conn peer);
uint32_t motl_listener_close(motl_listener server);

uint64_t motl_clock_mono_ns(void);
void motl_sleep_ms(uint32_t ms);

/* Decimal digits of value at buf[pos]; count is the number of digits.
 * Fails with no_room (and writes nothing) if they don't fit. */
uint32_t motl_format_u64(uint8_t *buf, uint64_t len, uint64_t pos, uint64_t value, uint64_t *count);
/* Copies src to dst[pos]; count is src_len. Fails with no_room (and copies
 * nothing) if pos + src_len > dst_len. dst and src never overlap. */
uint32_t motl_copy_bytes(uint8_t *dst, uint64_t dst_len, uint64_t pos, const uint8_t *src, uint64_t src_len, uint64_t *count);

/* Test harness (SPEC.md sections 13 and 14.4). */
void motl_test_start(int argc, char **argv, uint32_t count, const char *const *names);
/* Returns the index of the test this process runs. In the parent it never
 * returns: it runs every test in a child and exits with the summary. */
int64_t motl_test_next(void);
/* A test returned: flush and exit the child with status 0. */
__attribute__((noreturn)) void motl_test_pass(void);

/* Slice 1 names for the i64 operations, kept so slice 1 output still
 * builds. New code uses the suffixed names. */
static inline int64_t motl_add(int64_t a, int64_t b) { return motl_add_i64(a, b); }
static inline int64_t motl_sub(int64_t a, int64_t b) { return motl_sub_i64(a, b); }
static inline int64_t motl_mul(int64_t a, int64_t b) { return motl_mul_i64(a, b); }
static inline int64_t motl_neg(int64_t a) { return motl_neg_i64(a); }
static inline int64_t motl_div_trunc(int64_t a, int64_t b) { return motl_div_trunc_i64(a, b); }
static inline int64_t motl_div_floor(int64_t a, int64_t b) { return motl_div_floor_i64(a, b); }
static inline int64_t motl_rem(int64_t a, int64_t b) { return motl_rem_i64(a, b); }
static inline int64_t motl_mod(int64_t a, int64_t b) { return motl_mod_i64(a, b); }
static inline int64_t motl_wrap_add(int64_t a, int64_t b) { return motl_wrap_add_i64(a, b); }
static inline int64_t motl_wrap_sub(int64_t a, int64_t b) { return motl_wrap_sub_i64(a, b); }
static inline int64_t motl_wrap_mul(int64_t a, int64_t b) { return motl_wrap_mul_i64(a, b); }

_Static_assert(sizeof(int64_t) == 8, "int64_t is 8 bytes");
_Static_assert(sizeof(void *) == 8, "pointers are 8 bytes");
_Static_assert(sizeof(float) == 4 && sizeof(double) == 8, "IEEE float sizes");
_Static_assert(FLT_MANT_DIG == 24 && DBL_MANT_DIG == 53, "IEEE float formats");

#endif
