"""Unit tests for tools/check_c.py: each forbidden construct is rejected
with its rule, and the allowed shapes pass.

    python3 -I tools/test_check_c.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_c  # noqa: E402

HEAD = '#include "motl_rt.h"\n'
GOOD = HEAD + '''
typedef struct { int64_t e[4]; } t_arr4;
struct t_point { int64_t xx; bool flag; };
static int64_t m_f(int64_t v_a, motl_file *v_h);
static const char *const t_names[] = {"main: one", "main: two"};
static int64_t m_f(int64_t v_a, motl_file *v_h) {
#line 3 "x.motl"
    int64_t t_1 = motl_add_i64(v_a, INT64_C(1));
    t_arr4 v_xs = {{1, 2, 3, 4}};
    struct t_point v_p = (struct t_point){1, true};
    uint8_t v_buf[16] = {0};
    (void)v_h;
    while (1) {
        if (!(t_1 < 10)) break;
        t_1 = motl_add_i64(t_1, 1);
        continue;
    }
    switch (t_1) {
    case 0:
        v_p.xx = v_xs.e[0];
        break;
    default:
        motl_trap_internal();
    }
    motl_print("hi\\012", 3);
    v_buf[0] = 1;
    return t_1 + v_p.xx + v_buf[0];
}
int main(int argc, char **argv) {
    motl_start();
    motl_test_start(argc, argv, 2, t_names);
    return motl_finish();
}
'''

# What a `together` block emits (SPEC.md sections 8.7 and 15.2).
TASKS = HEAD + '''
struct t_0job1 { uint64_t *v_total; int64_t v_step; };
struct t_0job2 { uint8_t t_0none; };
static void m_add(uint64_t *v_total, int64_t v_step);
static void m_wait(void);
static void t_0task1(void *t_0p);
static void t_0task2(void *t_0p);
static void m_add(uint64_t *v_total, int64_t v_step) {
    (void)v_step;
    (*v_total) = UINT64_C(1);
}
static void m_wait(void) {
}
int main(int argc, char **argv) {
    uint64_t v_total = 0;
    struct t_0job1 t_0t1 = { &v_total, INT64_C(2) };
    struct t_0job2 t_0t2 = { 0 };
    motl_task t_0t3[2] = { { t_0task1, &t_0t1 }, { t_0task2, &t_0t2 } };
    motl_together(t_0t3, UINT64_C(2), UINT64_C(1064960));
    return motl_finish();
}
static void t_0task1(void *t_0p) {
    struct t_0job1 *t_0job = t_0p;
    m_add(t_0job->v_total, t_0job->v_step);
}
static void t_0task2(void *t_0p) {
    struct t_0job2 *t_0job = t_0p;
    (void)t_0job;
    m_wait();
}
'''

# What a program that uses the audio device and MIDI emits (SPEC.md
# sections 9.8, 9.9 and 14.1).
AUDIO = HEAD + '''#include "motl_audio.h"
typedef struct { bool has; motl_midi_message value; } t_0opt1;
static uint32_t m_play(motl_audio *v_device, motl_midi *v_input);
static uint32_t m_play(motl_audio *v_device, motl_midi *v_input) {
    float v_block[64] = {0};
    t_0opt1 t_1 = {0};
    bool t_2 = motl_midi_receive(v_input, &t_1.value);
    t_1.has = t_2;
    if (t_1.has) {
        v_block[0] = (float)t_1.value.first;
    }
    uint32_t t_3 = motl_audio_write(v_device, v_block, UINT64_C(64));
    if (t_3 != 0) return t_3;
    uint64_t t_4 = motl_audio_late_blocks(v_device);
    (void)t_4;
    return 0;
}
int main(int argc, char **argv) {
    motl_audio v_device = {0};
    motl_midi v_input = {0};
    uint8_t v_buf[16] = {0};
    uint64_t t_1 = 0;
    (void)argc;
    (void)argv;
    motl_start();
    uint32_t t_2 = motl_read_standard_input(v_buf, UINT64_C(16), UINT32_C(0), &t_1);
    uint32_t t_3 = motl_audio_open(UINT32_C(48000), UINT32_C(2), UINT32_C(256), &v_device);
    uint32_t t_4 = motl_midi_open(v_buf, t_1, &v_input);
    uint32_t t_5 = m_play(&v_device, &v_input);
    motl_midi_close(v_input);
    uint32_t t_6 = motl_audio_close(v_device);
    (void)t_2;
    (void)t_3;
    (void)t_4;
    (void)t_5;
    (void)t_6;
    return motl_finish();
}
'''

BAD = {
    'no_goto': 'goto out;',
    'no_union': 'union { int64_t a; } u;',
    'no_sizeof': 'uint64_t n = sizeof(int64_t);',
    'no_sizeof ': 'motl_region v_m = {0}; void *t_1 = 0; uint32_t t_2 = motl_region_take(&v_m, sizeof(double), 4, &t_1);',
    'no_sizeof  ': 'motl_region v_m = {0}; void *t_1 = 0; uint32_t t_2 = motl_region_take(&v_m, 4, sizeof(double) + 1, &t_1);',
    'no_sizeof   ': 'uint64_t n = m_f(1, sizeof(double), 2);',
    'no_sizeof    ': 'motl_queue v_q = {0}; uint32_t t_2 = motl_queue_create(sizeof(double), 4, &v_q);',
    'no_sizeof     ': 'motl_queue v_q = {0}; uint32_t t_2 = motl_queue_create(4, 8, &v_q, sizeof(double));',
    'loops_are_while_1': 'for (;;) { break; }',
    'no_increment': 'int64_t a = 0; a++;',
    'no_compound_assignment': 'int64_t a = 0; a += 1;',
    'no_conditional_operator': 'int64_t a = 1 ? 2 : 3;',
    'no_comma_operator': 'int64_t a = 0; a = 1, a = 2;',
    'no_pointer_casts': 'int64_t a = 0; uint8_t *p = (uint8_t *)&a;',
    'fixed_size_arrays': 'int64_t n = 3; int64_t xs[n];',
    'calls_to_motl_only': 'memcpy(0, 0, 0);',
    'no_static_locals': 'static int64_t keep = 0;',
    'strings_as_arguments': 'uint64_t n = "x"[0];',
    'fixed_width_types': 'size_t n = 0;',
    'int_only_in_main': 'int n = 0;',
    'no_labels': 'out: return;',
    'switch_default_traps': 'switch (1) { case 1: break; }',
    'preprocessor': '#define X 1',
    'preprocessor ': '#include "motl_other.h"',
    'preprocessor  ': '#include <stdio.h>',
    'no_builtins': '__builtin_trap();',
    'no_char_literals': "int64_t c = 'a';",
    'fixed_width_types ': 'uintptr_t p = 0;',
    'no_function_pointers': 'void (*t_1)(void) = 0;',
    'no_function_pointers ': 'uint8_t *t_1 = 0; (*t_1)(0);',
    'functions_called_only': 'uint64_t t_1 = (uint64_t)m_x;',
    'functions_called_only ': 'uint64_t t_1 = (uint64_t)motl_print;',
    'task_list_only': 'motl_task t_1 = {0};',
    'task_list_only ': 'uint8_t t_1 = 0; motl_task t_2[1] = { { m_x, &t_1 } };',
    'task_list_only  ': 'motl_task t_2[2] = { { t_0task1, &t_1 } };',
}


def wrap(body):
    if body.startswith('#'):
        return HEAD + body + '\n'
    return HEAD + 'static void m_x(void) {\n    ' + body + '\n}\n'


def main():
    failures = 0
    try:
        check_c.check(GOOD)
    except check_c.Reject as r:
        print('FAIL good program rejected: %s at %d:%d (%s)' % (r.rule, r.tok.line, r.tok.col, r.tok.text))
        failures += 1
    try:
        check_c.check(wrap('int64_t v_my_t = 1; m_size_t(v_my_t);'))
    except check_c.Reject as r:
        print('FAIL a MotL name ending in _t was rejected: %s' % r.rule)
        failures += 1
    take = ('motl_region v_m = {0}; void *t_1 = 0; '
            'uint32_t t_2 = motl_region_take(&v_m, motl_add_u64(1, 2), sizeof(struct m_step), &t_1);')
    try:
        check_c.check(wrap(take))
    except check_c.Reject as r:
        print('FAIL sizeof as motl_region_take\'s size was rejected: %s' % r.rule)
        failures += 1
    create = 'motl_queue v_q = {0}; uint32_t t_2 = motl_queue_create(UINT64_C(4), sizeof(struct t_0a1), &v_q);'
    try:
        check_c.check(wrap(create))
    except check_c.Reject as r:
        print('FAIL sizeof as motl_queue_create\'s size was rejected: %s' % r.rule)
        failures += 1
    try:
        check_c.check(TASKS)
    except check_c.Reject as r:
        print('FAIL the C of a together block was rejected: %s at %d:%d (%s)' % (r.rule, r.tok.line, r.tok.col, r.tok.text))
        failures += 1
    try:
        check_c.check(AUDIO)
    except check_c.Reject as r:
        print('FAIL the C of the audio device and MIDI was rejected: %s at %d:%d (%s)' % (
            r.rule, r.tok.line, r.tok.col, r.tok.text))
        failures += 1
    for rule, body in BAD.items():
        rule = rule.strip()
        try:
            check_c.check(wrap(body))
            print('FAIL %s: accepted %r' % (rule, body))
            failures += 1
        except check_c.Reject as r:
            if r.rule != rule:
                print('FAIL %s: rejected as %s instead (%r)' % (rule, r.rule, body))
                failures += 1
    print('%d checks, %d failures' % (len(BAD) + 6, failures))
    return 1 if failures else 0


if __name__ == '__main__':
    sys.exit(main())
