/* Tests of the runtime's queues and threads (SPEC.md sections 8.7 and 9.7).
 *
 *     make threads         with AddressSanitizer and UBSan
 *     make threads-tsan    with ThreadSanitizer
 *
 * One thread: full, empty, order, wrapping around, and the limits. Then a
 * stress test on threads that motl_together starts: several senders and
 * receivers on one small queue, where every message must be received
 * exactly once, and each receiver must see each sender's messages in the
 * order they were sent. Prints one line per check and exits 1 if any
 * failed. */
#include "motl_rt.h"

#include <sched.h>
#include <stdio.h>
#include <stdlib.h>

static int failures = 0;

static void check(int ok, const char *what) {
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}

#define IS(err) ((err) + 1)

struct message {
    uint32_t sender;
    uint32_t spare;
    uint64_t number;
};

/* One thread (SPEC.md section 9.7). */
static void one_thread(void) {
    motl_queue q;
    uint64_t value = 0, got = 99;
    uint64_t i;
    int in_order = 1;
    check(motl_queue_create(0, 8, &q) == IS(MOTL_MEMORY_NO_ROOM), "capacity 0 is no_room");
    check(motl_queue_create(16777217, 8, &q) == IS(MOTL_MEMORY_NO_ROOM), "capacity 16777217 is no_room");
    check(motl_queue_create(4, (uint64_t)1 << 41, &q) == IS(MOTL_MEMORY_NO_MEMORY), "a message of 2 TiB is no_memory");

    /* 3 rounds up to 4 cells inside, but the queue holds 3 */
    check(motl_queue_create(3, sizeof value, &q) == 0, "queue_create capacity 3");
    check(motl_queue_receive(&q, &got) == false && got == 99, "a new queue is empty, and receive writes nothing");
    for (i = 1; i <= 3; i++) {
        value = i * 10;
        check(motl_queue_send(&q, &value) == 0, "send while there is room");
    }
    value = 40;
    check(motl_queue_send(&q, &value) == IS(MOTL_QUEUE_FULL), "the fourth send is full");
    check(motl_queue_receive(&q, &got) && got == 10, "receive gives the oldest");
    value = 40;
    check(motl_queue_send(&q, &value) == 0, "one received makes room for one");
    check(motl_queue_send(&q, &value) == IS(MOTL_QUEUE_FULL), "and only one");
    for (i = 2; i <= 4; i++) in_order &= motl_queue_receive(&q, &got) && got == i * 10;
    check(in_order, "the rest come out in order");
    check(motl_queue_receive(&q, &got) == false && got == 40, "then it is empty");

    /* many laps around the cells */
    in_order = 1;
    for (i = 0; i < 1000; i++) {
        value = i;
        in_order &= motl_queue_send(&q, &value) == 0;
        if (i % 2 == 1) {
            in_order &= motl_queue_receive(&q, &got) && got == i - 1;
            in_order &= motl_queue_receive(&q, &got) && got == i;
        }
    }
    check(in_order, "1000 messages through 3 places, in order");
    motl_queue_release(q);

    check(motl_queue_create(1, sizeof value, &q) == 0, "queue_create capacity 1");
    value = 7;
    check(motl_queue_send(&q, &value) == 0 && motl_queue_send(&q, &value) == IS(MOTL_QUEUE_FULL), "capacity 1 holds 1");
    motl_queue_release(q);

    {
        struct message m = {1, 2, 3}, back = {0, 0, 0};
        check(motl_queue_create(2, sizeof m, &q) == 0, "a queue of 16-byte messages");
        check(motl_queue_send(&q, &m) == 0 && motl_queue_receive(&q, &back), "a struct goes through");
        check(back.sender == 1 && back.spare == 2 && back.number == 3, "and comes out whole");
        motl_queue_release(q);
    }
}

/* The stress test: SENDERS threads each send COUNT numbered messages and
 * RECEIVERS threads take them, on a queue with room for 7. */
#define SENDERS 4
#define RECEIVERS 4
#define COUNT 50000

static motl_queue shared;
static uint64_t received = 0;
static uint8_t seen[SENDERS][COUNT];

struct sender_args {
    uint32_t id;
};

struct receiver_args {
    int out_of_order;
    int unknown;
    uint64_t taken;
};

static void send_all(void *p) {
    struct sender_args *a = p;
    uint64_t n;
    for (n = 0; n < COUNT; n++) {
        struct message m;
        m.sender = a->id;
        m.spare = 0;
        m.number = n;
        while (motl_queue_send(&shared, &m) != 0) sched_yield();
    }
}

static void receive_all(void *p) {
    struct receiver_args *a = p;
    int64_t last[SENDERS];
    int i;
    for (i = 0; i < SENDERS; i++) last[i] = -1;
    while (__atomic_load_n(&received, __ATOMIC_RELAXED) < (uint64_t)SENDERS * COUNT) {
        struct message m;
        if (!motl_queue_receive(&shared, &m)) {
            sched_yield();
            continue;
        }
        if (m.sender >= SENDERS || m.number >= COUNT) {
            a->unknown++;
            continue;
        }
        if ((int64_t)m.number <= last[m.sender]) a->out_of_order++;
        last[m.sender] = (int64_t)m.number;
        __atomic_fetch_add(&seen[m.sender][m.number], 1, __ATOMIC_RELAXED);
        __atomic_fetch_add(&received, 1, __ATOMIC_RELAXED);
        a->taken++;
    }
}

static void stress(void) {
    struct sender_args senders[SENDERS];
    struct receiver_args receivers[RECEIVERS];
    motl_task tasks[SENDERS + RECEIVERS];
    uint64_t total = 0, once = 0;
    int i, j, out_of_order = 0, unknown = 0, every_receiver = 1;
    check(motl_queue_create(7, sizeof(struct message), &shared) == 0, "queue_create capacity 7 for the stress test");
    for (i = 0; i < SENDERS; i++) {
        senders[i].id = (uint32_t)i;
        tasks[i].run = send_all;
        tasks[i].args = &senders[i];
    }
    for (i = 0; i < RECEIVERS; i++) {
        receivers[i].out_of_order = 0;
        receivers[i].unknown = 0;
        receivers[i].taken = 0;
        tasks[SENDERS + i].run = receive_all;
        tasks[SENDERS + i].args = &receivers[i];
    }
    motl_together(tasks, SENDERS + RECEIVERS, 1048576 + 16384);
    for (i = 0; i < RECEIVERS; i++) {
        out_of_order += receivers[i].out_of_order;
        unknown += receivers[i].unknown;
        total += receivers[i].taken;
        every_receiver &= receivers[i].taken > 0;
    }
    for (i = 0; i < SENDERS; i++) {
        for (j = 0; j < COUNT; j++) once += seen[i][j] == 1;
    }
    printf("     %d senders, %d receivers, %d messages each; receivers took", SENDERS, RECEIVERS, COUNT);
    for (i = 0; i < RECEIVERS; i++) printf(" %llu", (unsigned long long)receivers[i].taken);
    printf("\n");
    check(total == (uint64_t)SENDERS * COUNT, "every message was received");
    check(once == (uint64_t)SENDERS * COUNT, "each exactly once");
    check(unknown == 0, "and nothing else was");
    check(out_of_order == 0, "each receiver saw each sender's messages in the order sent");
    check(every_receiver, "every receiver took some");
    {
        uint64_t extra = 0;
        check(motl_queue_receive(&shared, &extra) == false, "the queue is empty at the end");
    }
    motl_queue_release(shared);
}

/* motl_together runs every task, each on its own stack of the size asked. */
struct deep_args {
    uint64_t sum;
};

static void deep(void *p) {
    struct deep_args *a = p;
    /* most of a 1 MiB stack */
    volatile uint8_t big[900000];
    uint64_t i, sum = 0;
    for (i = 0; i < sizeof big; i += 4096) big[i] = (uint8_t)(i / 4096);
    for (i = 0; i < sizeof big; i += 4096) sum += big[i];
    a->sum = sum;
}

static void stacks(void) {
    struct deep_args args[3] = {{0}, {0}, {0}};
    motl_task tasks[3];
    int i, all = 1;
    for (i = 0; i < 3; i++) {
        tasks[i].run = deep;
        tasks[i].args = &args[i];
    }
    motl_together(tasks, 3, 1048576 + 16384);
    for (i = 0; i < 3; i++) all &= args[i].sum == 219 * 220 / 2;
    check(all, "three threads each use 900000 bytes of a 1 MiB stack");
    motl_together(tasks, 0, 1048576);
    check(1, "together with no tasks returns");
}

int main(void) {
    one_thread();
    stacks();
    stress();
    printf("%s\n", failures ? "FAIL" : "all passed");
    return failures ? 1 : 0;
}
