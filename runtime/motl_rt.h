/* MotL runtime, slice 1. Trusted C: every operation here is fully defined
 * for every input. Checked arithmetic uses plain comparisons, no compiler
 * builtins, so it also compiles under CompCert later. */
#ifndef MOTL_RT_H
#define MOTL_RT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define MOTL_TRAP_OVERFLOW 0
#define MOTL_TRAP_DIVIDE_BY_ZERO 1
#define MOTL_TRAP_EXIT_RANGE 2

__attribute__((noreturn)) void motl_trap(int kind);
void motl_start(void);
int motl_finish(void);
void motl_print(const char *bytes, size_t len);
void motl_print_i64(int64_t value);
void motl_print_bool(bool value);
__attribute__((noreturn)) void motl_exit_now(int64_t code);

static inline void motl_exit(int64_t code) {
    if (code < 0 || code > 255) motl_trap(MOTL_TRAP_EXIT_RANGE);
    motl_exit_now(code);
}

static inline int64_t motl_add(int64_t a, int64_t b) {
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) motl_trap(MOTL_TRAP_OVERFLOW);
    return a + b;
}

static inline int64_t motl_sub(int64_t a, int64_t b) {
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) motl_trap(MOTL_TRAP_OVERFLOW);
    return a - b;
}

static inline int64_t motl_mul(int64_t a, int64_t b) {
    if (a > 0) {
        if (b > 0) {
            if (a > INT64_MAX / b) motl_trap(MOTL_TRAP_OVERFLOW);
        } else {
            if (b < INT64_MIN / a) motl_trap(MOTL_TRAP_OVERFLOW);
        }
    } else {
        if (b > 0) {
            if (a < INT64_MIN / b) motl_trap(MOTL_TRAP_OVERFLOW);
        } else {
            if (a != 0 && b < INT64_MAX / a) motl_trap(MOTL_TRAP_OVERFLOW);
        }
    }
    return a * b;
}

static inline int64_t motl_neg(int64_t a) {
    if (a == INT64_MIN) motl_trap(MOTL_TRAP_OVERFLOW);
    return -a;
}

static inline int64_t motl_div_trunc(int64_t a, int64_t b) {
    if (b == 0) motl_trap(MOTL_TRAP_DIVIDE_BY_ZERO);
    if (a == INT64_MIN && b == -1) motl_trap(MOTL_TRAP_OVERFLOW);
    return a / b;
}

static inline int64_t motl_div_floor(int64_t a, int64_t b) {
    int64_t q;
    if (b == 0) motl_trap(MOTL_TRAP_DIVIDE_BY_ZERO);
    if (a == INT64_MIN && b == -1) motl_trap(MOTL_TRAP_OVERFLOW);
    q = a / b;
    if (a % b != 0 && ((a < 0) != (b < 0))) q = q - 1;
    return q;
}

static inline int64_t motl_rem(int64_t a, int64_t b) {
    if (b == 0) motl_trap(MOTL_TRAP_DIVIDE_BY_ZERO);
    if (b == -1) return 0;
    return a % b;
}

static inline int64_t motl_mod(int64_t a, int64_t b) {
    int64_t r;
    if (b == 0) motl_trap(MOTL_TRAP_DIVIDE_BY_ZERO);
    if (b == -1) return 0;
    r = a % b;
    if (r != 0 && ((r < 0) != (b < 0))) r = r + b;
    return r;
}

/* Wrapping: unsigned arithmetic is defined modulo 2^64; memcpy turns the
 * bits back into int64_t without an implementation-defined conversion. */
static inline int64_t motl_from_bits(uint64_t bits) {
    int64_t r;
    memcpy(&r, &bits, sizeof r);
    return r;
}

static inline int64_t motl_wrap_add(int64_t a, int64_t b) { return motl_from_bits((uint64_t)a + (uint64_t)b); }
static inline int64_t motl_wrap_sub(int64_t a, int64_t b) { return motl_from_bits((uint64_t)a - (uint64_t)b); }
static inline int64_t motl_wrap_mul(int64_t a, int64_t b) { return motl_from_bits((uint64_t)a * (uint64_t)b); }

_Static_assert(sizeof(int64_t) == 8, "int64_t is 8 bytes");
_Static_assert(sizeof(void *) == 8, "pointers are 8 bytes");

#endif
