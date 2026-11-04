/* MotL runtime, slice 1: buffered stdout, traps, exit. */
#include "motl_rt.h"

#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static char out_buf[65536];
static size_t out_len = 0;

static void write_all(int fd, const char *bytes, size_t len) {
    while (len > 0) {
        ssize_t n = write(fd, bytes, len);
        if (n <= 0) _exit(1);  /* stdout is gone: nothing sensible is left to do */
        bytes += n;
        len -= (size_t)n;
    }
}

static void flush_out(void) {
    write_all(1, out_buf, out_len);
    out_len = 0;
}

void motl_print(const char *bytes, size_t len) {
    while (len > 0) {
        size_t room = sizeof out_buf - out_len;
        size_t take = len < room ? len : room;
        memcpy(out_buf + out_len, bytes, take);
        out_len += take;
        bytes += take;
        len -= take;
        if (out_len == sizeof out_buf) flush_out();
    }
}

void motl_print_i64(int64_t value) {
    char digits[20];
    size_t n = 0;
    uint64_t mag;
    if (value < 0) {
        motl_print("-", 1);
        mag = (uint64_t)0 - (uint64_t)value;  /* defined for INT64_MIN too */
    } else {
        mag = (uint64_t)value;
    }
    do {
        digits[n] = (char)('0' + (int)(mag % 10));
        n = n + 1;
        mag = mag / 10;
    } while (mag != 0);
    while (n > 0) {
        n = n - 1;
        motl_print(&digits[n], 1);
    }
}

void motl_print_bool(bool value) {
    if (value) motl_print("true", 4);
    else motl_print("false", 5);
}

void motl_trap(int kind) {
    static const char *const names[] = {"overflow", "divide_by_zero", "exit_range"};
    const char *name = names[kind];
    flush_out();
    write_all(2, "trap: ", 6);
    write_all(2, name, strlen(name));
    write_all(2, "\n", 1);
    _exit(101);
}

void motl_exit_now(int64_t code) {
    flush_out();
    _exit((int)code);
}

void motl_start(void) {}

int motl_finish(void) {
    flush_out();
    return 0;
}
