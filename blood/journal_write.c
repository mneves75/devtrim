#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#endif
#define _POSIX_C_SOURCE 200809L
#ifdef __APPLE__
#define _DARWIN_C_SOURCE
#else
#define _DEFAULT_SOURCE
#endif
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#ifdef __APPLE__
#include <sys/random.h>
#endif
#include <sys/stat.h>
#include <unistd.h>

extern int32_t devtrim_check_ownership(int32_t fd);
extern int32_t devtrim_config_acl(int32_t fd);

enum { GENERATIONS = 4, LOCK = 4, DIR_SLOT = 5, SLOTS = 6 };
enum { MAX_FILE = 10 * 1024 * 1024, MAX_LINE = 65536 + 1 };
static const char *const names[] = {
    "journal.jsonl", "journal.jsonl.1", "journal.jsonl.2", "journal.jsonl.3", "journal.lock"
};
static const int dir_flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;

static int sync_fd(int fd) {
    int rc;
    do { rc = fsync(fd); } while (rc < 0 && errno == EINTR);
    return rc;
}

static int trusted_directory(int fd, int final) {
    struct stat st;
    if (fstat(fd, &st) || !S_ISDIR(st.st_mode) || devtrim_check_ownership(fd) ||
        devtrim_config_acl(fd)) return 0;
    if (final) return st.st_uid == geteuid() && (st.st_mode & 0777) == 0700;
    if (st.st_uid != geteuid() && st.st_uid != 0) return 0;
    return !(st.st_mode & 0022) || (st.st_mode & 01000);
}

static int child_directory(int parent, const char *name, int create) {
    int child = openat(parent, name, dir_flags);
    if (child >= 0 || errno != ENOENT || !create) return child;
    if (mkdirat(parent, name, 0700) && errno != EEXIST) return -1;
    if (sync_fd(parent)) return -1;
    return openat(parent, name, dir_flags);
}

static int journal_directory(const char *path, int create) {
    if (*path != '/') return -1;
    int dir = open("/", dir_flags);
    while (dir >= 0) {
        path += strspn(path, "/");
        size_t len = strcspn(path, "/");
        if (!len && trusted_directory(dir, 1)) return dir;
        if (!len || len > NAME_MAX || (len == 1 && path[0] == '.') ||
            (len == 2 && !memcmp(path, "..", 2)) || !trusted_directory(dir, 0)) {
            close(dir);
            return -1;
        }
        char name[NAME_MAX + 1];
        memcpy(name, path, len);
        name[len] = 0;
        int next = child_directory(dir, name, create);
        close(dir);
        dir = next;
        path += len;
    }
    return -1;
}

static int private_file(const struct stat *st) {
    return S_ISREG(st->st_mode) && st->st_nlink == 1 && st->st_uid == geteuid() &&
           (st->st_mode & 07777) == 0600;
}

static int pinned(int dir, int fd, const char *name, struct stat *st) {
    struct stat named;
    return !fstat(fd, st) && private_file(st) && !devtrim_check_ownership(fd) &&
           !devtrim_config_acl(fd) && !fstatat(dir, name, &named, AT_SYMLINK_NOFOLLOW) &&
           named.st_dev == st->st_dev && named.st_ino == st->st_ino;
}

// Rust holds journal.lock shared for a whole apply and exclusive for rotation.
// An exclusive nonblocking writer cannot mistake a concurrent attempt for a crash.
static int pin_leaf(int dir, int index, int32_t *slot, uint64_t *size) {
    const int writable = index == LOCK || index == 0;
    const char *name = names[index];
    struct stat st;
    int flags = O_CLOEXEC | O_NONBLOCK | O_NOFOLLOW | (writable ? O_RDWR : O_RDONLY);
    if (index == 0) flags |= O_APPEND;
    if (fstatat(dir, name, &st, AT_SYMLINK_NOFOLLOW)) {
        if (errno != ENOENT) return -1;
        if (!writable) return 0;
        flags |= O_CREAT | O_EXCL;
    } else if (!private_file(&st)) return -1;
    *slot = openat(dir, name, flags, 0600);
    if (*slot < 0 || flock(*slot, (writable ? LOCK_EX : LOCK_SH) | LOCK_NB) ||
        !pinned(dir, *slot, name, &st)) return -1;
    if (index == LOCK) return 0;
    if (st.st_size < 0 || st.st_size > MAX_FILE + MAX_LINE) return -1;
    *size = (uint64_t)st.st_size;
    return 0;
}

void devtrim_journal_close(const int32_t *fds, size_t count) {
    if (count != SLOTS) return;
    for (int i = 0; i < SLOTS; ++i) if (fds[i] >= 0) close(fds[i]);
}

// Caller closes all returned descriptors, including when opening failed.
int32_t devtrim_journal_open(const char *path, int32_t *fds, size_t count,
                             uint64_t *sizes, size_t lengths, uint8_t *id, size_t id_len) {
    if (count != SLOTS || lengths != GENERATIONS || id_len != 16 || getentropy(id, id_len)) return 1;
    int dir = fds[DIR_SLOT] = journal_directory(path, 1);
    if (dir < 0) return 2;
    if (pin_leaf(dir, LOCK, &fds[LOCK], NULL)) return 3;
    for (int i = GENERATIONS - 1; i >= 0; --i) {
        if (pin_leaf(dir, i, &fds[i], &sizes[i])) return 4;
        if (i < GENERATIONS - 1 && fds[i] < 0 && fds[i + 1] >= 0) return 4;
    }
    // 5 is a successful open that needs rotation after recovery validation.
    return sizes[0] > MAX_FILE - 2 * MAX_LINE ? 5 : 0;
}

static int still_current(const char *path, const int32_t *fds, uint64_t expected) {
    int dir = journal_directory(path, 0);
    if (dir < 0) return 0;
    struct stat a, b;
    int same = !fstat(dir, &a) && !fstat(fds[DIR_SLOT], &b) &&
               a.st_dev == b.st_dev && a.st_ino == b.st_ino &&
               pinned(dir, fds[LOCK], names[LOCK], &a) && pinned(dir, fds[0], names[0], &b) &&
               b.st_size >= 0 && (uint64_t)b.st_size == expected;
    close(dir);
    return same;
}

static int move_generation(int dir, const char *source, const char *destination) {
#ifdef __APPLE__
    return renameatx_np(dir, source, dir, destination, RENAME_EXCL);
#elif defined(__linux__)
    return renameat2(dir, source, dir, destination, RENAME_NOREPLACE);
#else
    (void)dir; (void)source; (void)destination;
    return -1;
#endif
}

// Never discard a retained generation. Every rename is exclusive and moves
// its associated lock with the descriptor. An interruption may leave a gap,
// which the next open refuses rather than guessing the missing history.
int32_t devtrim_journal_rotate(const char *path, int32_t *fds, size_t count,
                              uint64_t *sizes, size_t lengths) {
    if (count != SLOTS || lengths != GENERATIONS || fds[GENERATIONS - 1] >= 0 ||
        sizes[0] <= MAX_FILE - 2 * MAX_LINE || !still_current(path, fds, sizes[0])) return -1;
    const int dir = fds[DIR_SLOT];
    struct stat st;
    for (int i = GENERATIONS - 2; i >= 0; --i) {
        if (fds[i] < 0) continue;
        if (!pinned(dir, fds[i], names[i], &st) || (uint64_t)st.st_size != sizes[i] ||
            move_generation(dir, names[i], names[i + 1])) return -1;
        fds[i + 1] = fds[i];
        fds[i] = -1;
        sizes[i + 1] = sizes[i];
        sizes[i] = 0;
        if (!pinned(dir, fds[i + 1], names[i + 1], &st) || sync_fd(dir)) return -1;
    }
    fds[0] = openat(dir, names[0], O_CREAT | O_EXCL | O_RDWR | O_CLOEXEC |
                    O_NOFOLLOW | O_APPEND | O_NONBLOCK, 0600);
    if (fds[0] < 0 || flock(fds[0], LOCK_EX | LOCK_NB) || sync_fd(dir) ||
        !still_current(path, fds, 0)) return -1;
    return 0;
}

int32_t devtrim_journal_append(const char *path, const int32_t *fds, size_t count,
                               uint64_t expected, const uint8_t *line, size_t len) {
    if (count != SLOTS || len < 2 || len > MAX_LINE || expected > MAX_FILE - len ||
        line[len - 1] != '\n' || memchr(line, '\n', len - 1) ||
        !still_current(path, fds, expected)) return -1;
    size_t done = 0;
    while (done < len) {
        ssize_t n = write(fds[0], line + done, len - done);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return -1;
        done += (size_t)n;
    }
    // Sync the directory entries before the final drive-cache barrier on
    // the same volume. F_FULLFSYNC requires a regular file descriptor.
    if (sync_fd(fds[0]) || sync_fd(fds[DIR_SLOT])) return -1;
#ifdef __APPLE__
    int rc;
    do { rc = fcntl(fds[0], F_FULLFSYNC); } while (rc < 0 && errno == EINTR);
    if (rc < 0) return -1;
#endif
    return still_current(path, fds, expected + len) ? 0 : -1;
}
