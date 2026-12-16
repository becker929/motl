/* Tests of the runtime's kernel contracts (SPEC.md sections 9.1, 9.2, 9.3
 * and 9.6) against the real OS: file_open_under, file_size, file_remove,
 * folder_list, path_kind_of, conn_close, conn_abort, regions, file tables and read_standard_input.
 *
 *     make -C runtime/test kernel
 *
 * Builds with the fixed flags and the sanitizers, makes a scratch tree
 * under $TMPDIR, and forks real TCP clients. Prints one line per check
 * and exits 1 if any failed. */
#include "motl_rt.h"

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int failures = 0;

static void check(int ok, const char *what) {
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}

static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "wb");
    if (!f || fputs(text, f) < 0 || fclose(f) != 0) {
        perror(path);
        exit(2);
    }
}

static uint32_t open_under(const char *root, const char *path, size_t path_len) {
    motl_file f;
    uint32_t r = motl_file_open_under((const uint8_t *)root, strlen(root), (const uint8_t *)path, path_len, &f);
    if (r == 0) close(f.fd);
    return r;
}

#define OPEN(root, path) open_under(root, path, strlen(path))
#define REMOVE(path) motl_file_remove((const uint8_t *)(path), strlen(path))
#define IS(err) ((err) + 1)

static void files(void) {
    char base[] = "/tmp/motl-kernel-XXXXXX";
    char root[1100], p[1200];
    if (!mkdtemp(base)) {
        perror("mkdtemp");
        exit(2);
    }
    snprintf(root, sizeof root, "%s/root", base);
    mkdir(root, 0755);
    snprintf(p, sizeof p, "%s/a.txt", root), put(p, "hello");
    snprintf(p, sizeof p, "%s/Upper.txt", root), put(p, "upper");
    snprintf(p, sizeof p, "%s/caf\xc3\xa9.txt", root), put(p, "nfc");
    snprintf(p, sizeof p, "%s/sub", root), mkdir(p, 0755);
    snprintf(p, sizeof p, "%s/sub/b.txt", root), put(p, "bee");
    snprintf(p, sizeof p, "%s/outside.txt", base), put(p, "secret");
    snprintf(p, sizeof p, "%s/link.txt", root), symlink("a.txt", p);
    snprintf(p, sizeof p, "%s/linkdir", root), symlink("sub", p);
    snprintf(p, sizeof p, "%s/esc", root), symlink("../outside.txt", p);
    snprintf(p, sizeof p, "%s/fifo", root), mkfifo(p, 0644);

    motl_file f;
    uint64_t size = 0;
    uint32_t r = motl_file_open_under((const uint8_t *)root, strlen(root), (const uint8_t *)"a.txt", 5, &f);
    check(r == 0, "file_open_under opens a.txt");
    if (r == 0) {
        check(motl_file_size(&f, &size) == 0 && size == 5, "file_size of a.txt is 5");
        close(f.fd);
    }
    check(OPEN(root, "sub/b.txt") == 0, "opens sub/b.txt");
    check(OPEN(root, "caf\xc3\xa9.txt") == 0, "opens the NFC name it was created with");

    check(OPEN(root, "A.TXT") == IS(MOTL_FILE_NOT_FOUND), "A.TXT is not_found, though the volume may ignore case");
    check(OPEN(root, "upper.txt") == IS(MOTL_FILE_NOT_FOUND), "upper.txt is not_found (on disk: Upper.txt)");
    check(OPEN(root, "cafe\xcc\x81.txt") == IS(MOTL_FILE_NOT_FOUND), "the NFD spelling of the name is not_found");
    snprintf(p, sizeof p, "%s/A.TXT", root);
    int plain = open(p, O_RDONLY);
    printf("     (plain open(\"A.TXT\") %s on this volume)\n", plain >= 0 ? "succeeds" : "fails");
    if (plain >= 0) close(plain);

    check(OPEN(root, "link.txt") == IS(MOTL_FILE_IS_LINK), "a symlink to a file is is_link");
    check(OPEN(root, "linkdir/b.txt") == IS(MOTL_FILE_IS_LINK), "a symlink to a folder on the way is is_link");
    check(OPEN(root, "esc") == IS(MOTL_FILE_IS_LINK), "a symlink out of root is is_link");
    check(OPEN(root, "sub") == IS(MOTL_FILE_IS_DIRECTORY), "a folder is is_directory");
    check(OPEN(root, "a.txt/x") == IS(MOTL_FILE_NOT_DIRECTORY), "a file on the way is not_directory");
    check(OPEN(root, "fifo") == IS(MOTL_FILE_NOT_REGULAR), "a FIFO is not_regular, and opening it doesn't block");
    check(OPEN(root, "missing") == IS(MOTL_FILE_NOT_FOUND), "a missing name is not_found");

    const char *bad[] = {"/a.txt", "a.txt/", "sub//b.txt", "./a.txt", "../outside.txt", "sub/../a.txt", ".", "..",
                         "sub/.", NULL};
    for (int k = 0; bad[k]; k++) {
        char what[100];
        snprintf(what, sizeof what, "\"%s\" is bad_path", bad[k]);
        check(OPEN(root, bad[k]) == IS(MOTL_FILE_BAD_PATH), what);
    }
    check(open_under(root, "", 0) == IS(MOTL_FILE_BAD_PATH), "an empty path is bad_path");
    check(open_under(root, "a\0b", 3) == IS(MOTL_FILE_BAD_PATH), "a zero byte is bad_path");
    char long_name[300];
    memset(long_name, 'n', 256);
    long_name[256] = 0;
    check(OPEN(root, long_name) == IS(MOTL_FILE_BAD_PATH), "a 256-byte name is bad_path");
    snprintf(p, sizeof p, "%s/a.txt", root);
    check(OPEN(p, "x") == IS(MOTL_FILE_NOT_DIRECTORY), "a root that is a file is not_directory");
    snprintf(p, sizeof p, "%s/nope", base);
    check(OPEN(p, "x") == IS(MOTL_FILE_NOT_FOUND), "a missing root is not_found");

    /* file_remove: a file or a link itself, never a directory. */
    snprintf(p, sizeof p, "%s/link.txt", root);
    check(REMOVE(p) == 0, "file_remove removes a symlink");
    snprintf(p, sizeof p, "%s/a.txt", root);
    check(access(p, F_OK) == 0, "and leaves the file it pointed to");
    motl_file open_file;
    r = motl_file_open_read((const uint8_t *)p, strlen(p), &open_file);
    check(r == 0, "a.txt opens before it is removed");
    check(REMOVE(p) == 0, "file_remove removes a.txt while it is open");
    check(access(p, F_OK) != 0, "a.txt is gone");
    if (r == 0) {
        char got[8] = {0};
        check(read(open_file.fd, got, 5) == 5 && memcmp(got, "hello", 5) == 0, "and still reads through the open handle");
        close(open_file.fd);
    }
    check(REMOVE(p) == IS(MOTL_FILE_NOT_FOUND), "removing it again is not_found");
    snprintf(p, sizeof p, "%s/sub", root);
    check(REMOVE(p) == IS(MOTL_FILE_IS_DIRECTORY), "a folder is is_directory");
    check(access(p, F_OK) == 0, "and is still there");
    snprintf(p, sizeof p, "%s/linkdir", root);
    check(REMOVE(p) == 0, "a symlink to a folder is removed itself");
    snprintf(p, sizeof p, "%s/sub/b.txt", root);
    check(access(p, F_OK) == 0, "and the folder's file is still there");
    snprintf(p, sizeof p, "%s/Upper.txt/x", root);
    check(REMOVE(p) == IS(MOTL_FILE_NOT_DIRECTORY), "a file on the way is not_directory");
    check(motl_file_remove((const uint8_t *)"", 0) == IS(MOTL_FILE_BAD_PATH), "an empty path is bad_path");
    check(motl_file_remove((const uint8_t *)"a\0b", 3) == IS(MOTL_FILE_BAD_PATH), "a zero byte is bad_path");
    snprintf(p, sizeof p, "%s/fifo", root);
    check(REMOVE(p) == 0, "a FIFO is removed without being opened");

    char cmd[1200];
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", base);
    if (system(cmd) != 0) fprintf(stderr, "could not remove %s\n", base);
}

#define LIST(path, buf, len, count) motl_folder_list((const uint8_t *)(path), strlen(path), buf, len, count)

/* folder_list: every name but . and .., in byte order, each ended by a zero
 * byte, whatever the volume's own order; no_room leaves the buffer. */
static void folders(void) {
    char base[] = "/tmp/motl-folders-XXXXXX";
    char p[1200];
    uint8_t buf[256];
    uint64_t count = 99;
    if (!mkdtemp(base)) {
        perror("mkdtemp");
        exit(2);
    }
    /* Made out of order, with a folder, a link, a FIFO and a name that is
     * the start of another. */
    const char *names[] = {"zeta", "b.txt", "B", "a.txt", "a", "caf\xc3\xa9", NULL};
    for (int k = 0; names[k]; k++) {
        snprintf(p, sizeof p, "%s/%s", base, names[k]);
        put(p, "x");
    }
    snprintf(p, sizeof p, "%s/sub", base), mkdir(p, 0755);
    snprintf(p, sizeof p, "%s/link", base), symlink("sub", p);
    snprintf(p, sizeof p, "%s/fifo", base), mkfifo(p, 0644);
    snprintf(p, sizeof p, "%s/empty", base), mkdir(p, 0755);

    static const char want[] = "B\0a\0a.txt\0b.txt\0caf\xc3\xa9\0empty\0fifo\0link\0sub\0zeta\0";
    uint64_t want_len = sizeof want - 1;
    memset(buf, 7, sizeof buf);
    uint32_t r = LIST(base, buf, sizeof buf, &count);
    check(r == 0 && count == want_len, "folder_list counts every name and its zero byte");
    check(r == 0 && memcmp(buf, want, (size_t)want_len) == 0, "in byte order: B, a, a.txt, ..., zeta");
    check(buf[want_len] == 7, "and writes nothing past the list");

    memset(buf, 7, sizeof buf);
    count = 99;
    check(LIST(base, buf, want_len - 1, &count) == IS(MOTL_FILE_NO_ROOM), "one byte short is no_room");
    check(buf[0] == 7 && buf[want_len - 2] == 7 && count == 99, "and the buffer is left as it was");
    check(LIST(base, buf, want_len, &count) == 0 && count == want_len, "exactly enough room fits");

    snprintf(p, sizeof p, "%s/empty", base);
    check(LIST(p, buf, 0, &count) == 0 && count == 0, "an empty folder gives 0, even with no room");
    snprintf(p, sizeof p, "%s/link", base);
    check(LIST(p, buf, sizeof buf, &count) == 0 && count == 0, "a link to a folder lists the folder");
    snprintf(p, sizeof p, "%s/a.txt", base);
    check(LIST(p, buf, sizeof buf, &count) == IS(MOTL_FILE_NOT_DIRECTORY), "a file is not_directory");
    snprintf(p, sizeof p, "%s/fifo", base);
    check(LIST(p, buf, sizeof buf, &count) == IS(MOTL_FILE_NOT_DIRECTORY), "a FIFO is not_directory, without blocking");
    snprintf(p, sizeof p, "%s/missing", base);
    check(LIST(p, buf, sizeof buf, &count) == IS(MOTL_FILE_NOT_FOUND), "a missing folder is not_found");
    check(motl_folder_list((const uint8_t *)"", 0, buf, sizeof buf, &count) == IS(MOTL_FILE_BAD_PATH),
          "an empty path is bad_path");
    check(motl_folder_list((const uint8_t *)"a\0b", 3, buf, sizeof buf, &count) == IS(MOTL_FILE_BAD_PATH),
          "a zero byte is bad_path");

    /* path_kind_of: what is at a path, links followed. */
    uint32_t kind = 99;
#define KIND(path) motl_path_kind_of((const uint8_t *)(path), strlen(path), &kind)
    snprintf(p, sizeof p, "%s/a.txt", base);
    check(KIND(p) == 0 && kind == MOTL_PATH_KIND_FILE, "path_kind_of: a regular file is file");
    snprintf(p, sizeof p, "%s/sub", base);
    check(KIND(p) == 0 && kind == MOTL_PATH_KIND_FOLDER, "a folder is folder");
    snprintf(p, sizeof p, "%s/link", base);
    check(KIND(p) == 0 && kind == MOTL_PATH_KIND_FOLDER, "a link to a folder is folder");
    snprintf(p, sizeof p, "%s/fifo", base);
    check(KIND(p) == 0 && kind == MOTL_PATH_KIND_FILE, "a FIFO is file, without blocking");
    snprintf(p, sizeof p, "%s/missing", base);
    check(KIND(p) == 0 && kind == MOTL_PATH_KIND_MISSING, "no such name is missing");
    snprintf(p, sizeof p, "%s/a.txt/below", base);
    check(KIND(p) == 0 && kind == MOTL_PATH_KIND_MISSING, "a name below a file is missing");
    snprintf(p, sizeof p, "%s/broken", base), symlink("nowhere", p);
    check(KIND(p) == 0 && kind == MOTL_PATH_KIND_MISSING, "a link to nothing is missing");
    snprintf(p, sizeof p, "%s/loop", base), symlink("loop", p);
    check(KIND(p) == IS(MOTL_FILE_UNEXPECTED), "a link to itself fails, not missing");
    snprintf(p, sizeof p, "%s/shut", base), mkdir(p, 0755);
    snprintf(p, sizeof p, "%s/shut/inside", base), put(p, "x");
    snprintf(p, sizeof p, "%s/shut", base), chmod(p, 0);
    snprintf(p, sizeof p, "%s/shut/inside", base);
    if (geteuid() != 0) {
        check(KIND(p) == IS(MOTL_FILE_PERMISSION_DENIED), "a folder that can't be searched is permission_denied");
    }
    snprintf(p, sizeof p, "%s/shut", base), chmod(p, 0755);
    check(motl_path_kind_of((const uint8_t *)"", 0, &kind) == IS(MOTL_FILE_BAD_PATH), "an empty path is bad_path");
#undef KIND

    char cmd[1200];
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", base);
    if (system(cmd) != 0) fprintf(stderr, "could not remove %s\n", base);
}

/* A listener on an ephemeral port; returns its fd and sets *port. */
static int listen_any(uint16_t *port) {
    struct sockaddr_in a;
    socklen_t n = sizeof a;
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (fd < 0 || bind(fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(fd, 4) != 0 ||
        getsockname(fd, (struct sockaddr *)&a, &n) != 0) {
        perror("listen");
        exit(2);
    }
    *port = ntohs(a.sin_port);
    return fd;
}

static int dial(uint16_t port) {
    struct sockaddr_in a;
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons(port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (fd < 0 || connect(fd, (struct sockaddr *)&a, sizeof a) != 0) {
        perror("connect");
        _exit(2);
    }
    return fd;
}

static double now_s(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}

/* Client behaviours, run in a child. Exit status 0 means it saw what the
 * contract promises. */
enum { SEND_THEN_READ, SILENT_HOLD, EXPECT_RESET };

static void client(uint16_t port, int how, size_t reply_len) {
    static uint8_t junk[20000];
    uint8_t buf[65536];
    size_t got = 0;
    int fd = dial(port);
    if (how == SEND_THEN_READ) {
        /* Send more than the server will read, then read the reply to the end. */
        if (send(fd, junk, sizeof junk, 0) < 0) _exit(3);
        for (;;) {
            ssize_t n = recv(fd, buf, sizeof buf, 0);
            if (n == 0) break;
            if (n < 0) _exit(errno == ECONNRESET ? 4 : 5);
            got += (size_t)n;
        }
        close(fd);
        _exit(got == reply_len ? 0 : 6);
    }
    if (how == SILENT_HOLD) {
        sleep(2);
        close(fd);
        _exit(0);
    }
    for (;;) {
        ssize_t n = recv(fd, buf, sizeof buf, 0);
        if (n < 0) _exit(errno == ECONNRESET ? 0 : 5);
        if (n == 0) _exit(7); /* a clean end: not a reset */
    }
}

static int run(int how, size_t reply_len, uint32_t (*server)(motl_conn, void *), void *arg, uint32_t *result) {
    uint16_t port;
    int lfd = listen_any(&port);
    pid_t pid = fork();
    if (pid == 0) {
        close(lfd);
        client(port, how, reply_len);
    }
    motl_conn c;
    c.fd = accept(lfd, NULL, NULL);
    int one = 1;
    setsockopt(c.fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
    *result = server(c, arg);
    close(lfd);
    int status = 0;
    waitpid(pid, &status, 0);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 99;
}

static uint8_t reply[50000];

static void read_some(motl_conn *c) {
    uint8_t buf[100];
    uint64_t n;
    if (motl_conn_read(c, buf, sizeof buf, 1000, &n) != 0) fprintf(stderr, "read failed\n");
}

static uint32_t reply_then_close(motl_conn c, void *arg) {
    uint64_t n;
    read_some(&c);
    if (motl_conn_write(&c, reply, sizeof reply, 1000, &n) != 0) return 1000;
    return motl_conn_close(c, *(uint32_t *)arg);
}

static uint32_t reply_then_plain_close(motl_conn c, void *arg) {
    uint64_t n;
    (void)arg;
    read_some(&c);
    if (motl_conn_write(&c, reply, sizeof reply, 1000, &n) != 0) return 1000;
    close(c.fd);
    return 0;
}

static uint32_t close_silent(motl_conn c, void *arg) {
    double t = now_s();
    uint32_t r = motl_conn_close(c, 300);
    *(double *)arg = now_s() - t;
    return r;
}

static uint32_t abort_now(motl_conn c, void *arg) {
    (void)arg;
    motl_conn_abort(c);
    return 0;
}

static void sockets(void) {
    uint32_t r, linger = 2000;
    int s = run(SEND_THEN_READ, sizeof reply, reply_then_close, &linger, &r);
    check(s == 0 && r == 0, "conn_close: a client with unread bytes gets the whole reply, no reset");
    int resets = 0;
    for (int k = 0; k < 5; k++) {
        if (run(SEND_THEN_READ, sizeof reply, reply_then_plain_close, NULL, &r) != 0) resets++;
    }
    printf("     (control: a plain close() lost the reply in %d of 5 runs)\n", resets);
    linger = 0;
    s = run(SEND_THEN_READ, sizeof reply, reply_then_close, &linger, &r);
    check(s == 0 && r == 0, "conn_close with linger 0 waits for the peer without limit");
    double took = 0;
    s = run(SILENT_HOLD, 0, close_silent, &took, &r);
    check(r == MOTL_NET_TIMED_OUT + 1 && took >= 0.25 && took < 1.0, "conn_close: a peer that stays open is timed_out at the limit");
    s = run(EXPECT_RESET, 0, abort_now, NULL, &r);
    check(s == 0, "conn_abort: the peer sees a reset");
}

/* Regions (SPEC.md section 9.6): zeroed, aligned to 16, and growing by a
 * block at least as big as the first; no_room takes nothing. */
static void regions(void) {
    motl_region r;
    void *a = NULL, *b = NULL, *c = NULL, *d = NULL;
    uint8_t *first;
    uint64_t i, zero = 1;
    const uint64_t most = (uint64_t)1 << 40;
    check(motl_region_create(100, &r) == 0 && r.size == 100 && r.total == 100, "region_create 100 bytes");
    first = r.block;
    check(motl_region_take(&r, 3, 1, &a) == 0 && a == r.block + MOTL_REGION_HEADER, "a first take starts the block");
    check(motl_region_take(&r, 2, 8, &b) == 0 && (uint8_t *)b == r.block + MOTL_REGION_HEADER + 16,
          "the next take is aligned to 16");
    for (i = 0; i < 16; i++) zero &= ((uint8_t *)b)[i] == 0;
    check(zero == 1, "taken memory is zero");
    memset(a, 7, 3);
    check(motl_region_take(&r, 100, 1, &c) == 0 && r.block != first && c == r.block + MOTL_REGION_HEADER,
          "a take that doesn't fit starts a new block");
    check(r.size == 100 && r.used == 100 && r.total == 200, "  as big as the first, which is as big as the take");
    zero = 1;
    for (i = 0; i < 100; i++) zero &= ((uint8_t *)c)[i] == 0;
    check(zero == 1 && ((uint8_t *)a)[2] == 7, "  zero, and the first block's memory stays");
    check(motl_region_take(&r, 300, 1, &d) == 0 && r.size == 300 && r.used == 300 && r.total == 500,
          "a take bigger than the first block gets a block its size");
    check(motl_region_take(&r, 1, 1, &d) == 0 && r.size == 100 && r.used == 1 && r.total == 600,
          "then a small one gets a block as big as the first");
    first = r.block;
    c = NULL;
    check(motl_region_take(&r, UINT64_MAX, 8, &c) == IS(MOTL_MEMORY_NO_ROOM) && c == NULL,
          "a size that overflows is no_room");
    check(motl_region_take(&r, most - 600 + 1, 1, &c) == IS(MOTL_MEMORY_NO_ROOM) && c == NULL,
          "more than 2^40 bytes in all is no_room");
    check(r.block == first && r.used == 1 && r.total == 600, "  no_room takes nothing");
    check(motl_region_take(&r, 0, 4, &c) == 0 && c == NULL && r.used == 1, "an empty take gives nothing");
    check(motl_region_take(&r, 84, 1, &c) == 0 && r.used == 100 && r.total == 600, "  the last bytes can be taken");
    motl_region_release(r);
    check(motl_region_create(0, &r) == 0 && r.block == NULL, "a region of 0 bytes has no block");
    check(motl_region_take(&r, 1, 1, &c) == 0 && r.block != NULL && r.size == 1 && r.total == 1,
          "  a take gets a block just its size");
    motl_region_release(r);
    check(motl_region_create(UINT64_MAX, &r) == IS(MOTL_MEMORY_NO_MEMORY), "an impossible size is no_memory");
    check(motl_region_create(most + 1, &r) == IS(MOTL_MEMORY_NO_MEMORY), "more than 2^40 bytes is no_memory");
}

/* Lists (SPEC.md section 9.11): room for 8, then twice as many each time
 * the list is full, the values copied along; no_room changes nothing. */
static void lists(void) {
    motl_region r;
    uint64_t *p = NULL, n = 0, room = 0, value, i, same = 1;
    void *out = NULL, *before;
    check(motl_region_create(64, &r) == 0, "region_create for a list");
    for (value = 0; value < 20; value++) {
        check(motl_list_add(&r, p, &n, &room, &value, sizeof value, &out) == 0, "list_add");
        p = out;
    }
    check(n == 20 && room == 32, "20 values take room for 8, 16, then 32");
    for (i = 0; i < n; i++) same &= p[i] == i;
    check(same == 1, "  the values are copied when they move");
    check(r.total == 64 + 128 + 256, "  each piece is taken from the region");
    before = p;
    r.total = ((uint64_t)1 << 40) - 8;
    n = room;
    value = 99;
    check(motl_list_add(&r, p, &n, &room, &value, sizeof value, &out) == IS(MOTL_MEMORY_NO_ROOM),
          "a piece the region can't give is no_room");
    check(out == before && n == 32 && room == 32, "  and the list is as it was");
    check(motl_list_shorten(3, n) == 3, "list_shorten keeps the first values");
    motl_region_release(r);
}

/* File tables (SPEC.md section 9.2): places in order, a full table opens
 * nothing, a failed open takes no place, close closes every file. */
static void file_tables(void) {
    char base[] = "/tmp/motl-table-XXXXXX";
    char a[1100], b[1100], c[1100];
    motl_file_table t;
    uint64_t place = 99, count = 0;
    uint8_t buf[8];
    int fd_a, fd_b;
    struct stat st;
    if (!mkdtemp(base)) {
        perror("mkdtemp");
        exit(2);
    }
    snprintf(a, sizeof a, "%s/a", base);
    snprintf(b, sizeof b, "%s/b", base);
    snprintf(c, sizeof c, "%s/c", base);
    check(motl_file_table_create(0, &t) == IS(MOTL_MEMORY_NO_ROOM), "file_table_create 0 is no_room");
    check(motl_file_table_create(65537, &t) == IS(MOTL_MEMORY_NO_ROOM), "more than 65536 is no_room");
    check(motl_file_table_create(2, &t) == 0 && t.count == 0, "file_table_create 2 holds nothing");
    check(motl_file_table_create_file(&t, (const uint8_t *)a, strlen(a), &place) == 0 && place == 0,
          "the first file is in place 0");
    check(motl_file_table_create_file(&t, (const uint8_t *)a, strlen(a), &place) == IS(MOTL_FILE_ALREADY_EXISTS) &&
              t.count == 1, "a file that fails to open takes no place");
    check(motl_file_table_create_file(&t, (const uint8_t *)b, strlen(b), &place) == 0 && place == 1,
          "the next is in place 1");
    check(motl_file_table_create_file(&t, (const uint8_t *)c, strlen(c), &place) == IS(MOTL_FILE_TOO_MANY_OPEN),
          "a full table is too_many_open");
    check(stat(c, &st) != 0 && errno == ENOENT, "  and creates nothing");
    check(motl_file_table_write(&t, 1, (const uint8_t *)"bee", 3, &count) == 0 && count == 3, "write to place 1");
    check(motl_file_table_write(&t, 0, (const uint8_t *)"ay", 2, &count) == 0 && count == 2, "write to place 0");
    fd_a = t.files[0].fd;
    fd_b = t.files[1].fd;
    check(motl_file_table_close(t) == 0, "file_table_close");
    check(fcntl(fd_a, F_GETFD) == -1 && fcntl(fd_b, F_GETFD) == -1, "  closes every file");
    check(stat(a, &st) == 0 && st.st_size == 2 && stat(b, &st) == 0 && st.st_size == 3, "  each got its bytes");
    check(motl_file_table_create(1, &t) == 0, "a table to read with");
    check(motl_file_table_open_read(&t, (const uint8_t *)b, strlen(b), &place) == 0 && place == 0, "open_read b");
    check(motl_file_table_read(&t, 0, buf, sizeof buf, &count) == 0 && count == 3 && memcmp(buf, "bee", 3) == 0,
          "  reads what was written");
    check(motl_file_table_close(t) == 0, "  and closes");
    unlink(a);
    unlink(b);
    rmdir(base);
}

/* Standard input (SPEC.md section 9.1), through a pipe put on fd 0: a
 * timeout, what was typed, a buffer too small for it, the end. */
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

/* main's thread (SPEC.md section 14.2): motl_together with one task and a
 * stack of the largest budget plus the reserve. The task recurses about
 * 16 MiB deep, twice the 8 MiB the system gives its own main thread, and
 * each frame's bytes are read back, so none can be left out. */
static uint64_t deep(uint64_t left) {
    volatile uint8_t room[4096];
    uint64_t i, below;
    for (i = 0; i < sizeof room; i++) room[i] = (uint8_t)(left + i);
    if (left == 0) return 0;
    below = deep(left - 1);
    return below + room[left % sizeof room];
}

static void deep_task(void *args) {
    uint64_t *out = args;
    *out = deep(4000);
}

static void main_thread(void) {
    uint64_t got = 0, want = 0, left;
    motl_task task[1] = {{deep_task, &got}};
    for (left = 1; left <= 4000; left++) want += (uint8_t)(left + left % 4096);
    motl_together(task, 1, ((uint64_t)64 << 20) + 16384);
    check(got == want, "main's thread: 64 MiB of stack backs 16 MiB of frames");
}

int main(void) {
    main_thread();
    files();
    folders();
    sockets();
    regions();
    lists();
    file_tables();
    standard_input();
    printf("%s\n", failures ? "FAIL" : "all passed");
    return failures ? 1 : 0;
}
