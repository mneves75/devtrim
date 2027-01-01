// Descriptor operations unavailable in std.sys.Fs. No path is reopened for reads.
#define _POSIX_C_SOURCE 200809L
#ifdef __APPLE__
#define _DARWIN_C_SOURCE
#endif
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdint.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

enum { GENERATIONS = 4, LOCK_INDEX = GENERATIONS, SLOTS = GENERATIONS + 1 };
enum { OK, BAD_DIRECTORY, NOT_REGULAR, LINKED, FOREIGN, OPEN_FAILED, LOCK_FAILED, CHANGED, UNVERIFIED_VOLUME };
extern int32_t devtrim_check_ownership(int32_t fd);
static const int flags = O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC;

// Pin each component. Only absence is an empty journal.
static int open_directory(const char *path) {
    if (*path != '/') {
        errno = EINVAL;
        return -1;
    }
    int dir = open("/", flags | O_DIRECTORY);
    while (dir >= 0 && *path) {
        path += strspn(path, "/");
        size_t n = strcspn(path, "/");
        if (!n) break;
        if (n > NAME_MAX || (n == 2 && !memcmp(path, "..", 2))) {
            close(dir);
            errno = EINVAL;
            return -1;
        }
        char name[NAME_MAX + 1];
        memcpy(name, path, n);
        name[n] = '\0';
        int next = openat(dir, name, flags | O_DIRECTORY);
        int error = errno;
        close(dir);
        if (next < 0) {
            errno = error;
            return -1;
        }
        dir = next;
        path += n;
    }
    return dir;
}

static int lock_until(int fd, int lock, const struct timespec *deadline) {
    for (;;) {
        struct timespec now;
        if (clock_gettime(CLOCK_MONOTONIC, &now)) return LOCK_FAILED;
        if (now.tv_sec > deadline->tv_sec ||
            (now.tv_sec == deadline->tv_sec && now.tv_nsec >= deadline->tv_nsec))
            return LOCK_FAILED;
        if (!flock(fd, lock | LOCK_NB)) return OK;
        if (errno == EINTR) continue;
        if (errno != EWOULDBLOCK && errno != EAGAIN) return LOCK_FAILED;

        long remaining = (deadline->tv_sec - now.tv_sec) * 1000000000L +
                         deadline->tv_nsec - now.tv_nsec;
        struct timespec delay = { .tv_nsec = remaining < 10000000L ? remaining : 10000000L };
        if (nanosleep(&delay, NULL) && errno != EINTR) return LOCK_FAILED;
    }
}

static int open_leaf(int dir, const char *leaf, int32_t *fd, int lock,
                     const struct timespec *deadline, uint64_t *size) {
    *fd = openat(dir, leaf, flags);
    if (*fd < 0) return errno == ENOENT ? OK : OPEN_FAILED;
    struct stat st;
    if (fstat(*fd, &st)) return OPEN_FAILED;
    if (!S_ISREG(st.st_mode)) return NOT_REGULAR;
    if (st.st_nlink != 1) return LINKED;
    if (st.st_uid != geteuid()) return FOREIGN;
    if (devtrim_check_ownership(*fd)) return UNVERIFIED_VOLUME;
    if (lock_until(*fd, lock, deadline) != OK) return LOCK_FAILED;
    if (size) {
        if (fstat(*fd, &st) || st.st_size < 0) return OPEN_FAILED;
        *size = (uint64_t)st.st_size;
    }
    return OK;
}

void devtrim_history_close(const int32_t *fds, size_t count) {
    for (size_t i = 0; i < count; ++i)
        if (fds[i] >= 0) close(fds[i]);
}

// The caller owns all returned descriptors, including on partial failure.
int32_t devtrim_history_open(const char *path, int32_t *fds, size_t count,
                             uint64_t *sizes, size_t lengths, uint64_t *index) {
    static const char *const names[] = {
        "journal.jsonl", "journal.jsonl.1", "journal.jsonl.2", "journal.jsonl.3", "journal.lock"
    };
    if (count != SLOTS || lengths != GENERATIONS) return BAD_DIRECTORY;
    int dir = open_directory(path);
    if (dir < 0) return errno == ENOENT ? OK : BAD_DIRECTORY;
    if (devtrim_check_ownership(dir)) {
        close(dir);
        return UNVERIFIED_VOLUME;
    }
    // Share one second across the history lock, all generations and any snapshot retries.
    struct timespec deadline;
    if (clock_gettime(CLOCK_MONOTONIC, &deadline)) {
        *index = LOCK_INDEX;
        close(dir);
        return LOCK_FAILED;
    }
    deadline.tv_sec++;
    int result;
    for (int attempt = 0; ; ++attempt) {
        *index = LOCK_INDEX;
        result = open_leaf(dir, names[LOCK_INDEX], &fds[LOCK_INDEX], LOCK_EX, &deadline, NULL);
        if (result) break;
        for (*index = 0; *index < GENERATIONS; ++*index) {
            result = open_leaf(dir, names[*index], &fds[*index], LOCK_SH, &deadline, &sizes[*index]);
            if (result) break;
        }
        if (result || fds[LOCK_INDEX] >= 0) break;

        // An apply may have created its lock while we opened the generations.
        // Release their shared locks before retrying to avoid a lock inversion.
        int probe = openat(dir, names[LOCK_INDEX], flags);
        if (probe < 0) {
            result = errno == ENOENT ? OK : OPEN_FAILED;
            break;
        }
        close(probe);
        if (attempt == 3) {
            result = CHANGED;
            break;
        }
        devtrim_history_close(fds, count);
        for (size_t i = 0; i < count; ++i) fds[i] = -1;
    }
    close(dir);
    return result;
}

int32_t devtrim_history_read(int32_t fd, uint64_t offset, uint8_t *bytes, size_t len) {
    while (len) {
        ssize_t n = pread(fd, bytes, len, (off_t)offset);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return -1;
        bytes += n;
        len -= (size_t)n;
        offset += (size_t)n;
    }
    return 0;
}
