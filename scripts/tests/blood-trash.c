// Exercise the production guard with a local rename in place of NSFileManager.
// Link this translation unit with blood/volume.c -lobjc -framework Foundation.
#include "../../blood/trash_move.c"

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(expr) do { \
    if (!(expr)) { \
        fprintf(stderr, "%s:%d: failed: %s\n", __FILE__, __LINE__, #expr); \
        exit(EXIT_FAILURE); \
    } \
} while (0)

static char test_home[] = "/private/tmp/devtrim-trash.XXXXXX";
static char source_path[PATH_MAX], moved_path[PATH_MAX], decoy_path[PATH_MAX];
static int home_fd = -1, target_fd = -1;
static struct stat original;
static unsigned calls;
static enum { REFUSE, INTACT_FAILURE, LOST_RESULT, MOVED_FAILURE, EMPTY_RECEIPT, WRONG_ITEM, VERIFIED } behavior;

static void fixture_cleanup(void) {
    if (target_fd >= 0) close(target_fd);
    if (home_fd >= 0) {
        // Only the known empty directories created here. Remove the test link
        // first if a failed assertion interrupted the parent replacement.
        unlinkat(home_fd, ".cache", 0);
        const char *dirs[] = {
            ".cache/gh", ".cache/stale", ".cache", "original/gh", "original",
            ".Trash/gh", ".Trash/gh 2", ".Trash"
        };
        for (size_t i = 0; i < sizeof dirs / sizeof dirs[0]; ++i)
            unlinkat(home_fd, dirs[i], AT_REMOVEDIR);
        close(home_fd);
    }
    if (rmdir(test_home) != 0) {
        perror("removing isolated Trash fixture");
        _Exit(EXIT_FAILURE);
    }
}

static void fixture_path(char out[PATH_MAX], const char *leaf) {
    int n = snprintf(out, PATH_MAX, "%s/%s", test_home, leaf);
    CHECK(n > 0 && n < PATH_MAX);
}

static void fixture_setup(void) {
    CHECK(mkdtemp(test_home) != NULL);
    CHECK(atexit(fixture_cleanup) == 0);
    char resolved[PATH_MAX];
    CHECK(realpath(test_home, resolved) && strcmp(resolved, test_home) == 0);
    home_fd = open(test_home, O_DIRECTORY | O_NOFOLLOW | O_RDONLY | O_CLOEXEC);
    CHECK(home_fd >= 0);
    struct statfs volume;
    CHECK(fstatfs(home_fd, &volume) == 0 && strcmp(volume.f_fstypename, "apfs") == 0);
    struct stat home_stat, trash_stat;
    CHECK(fstat(home_fd, &home_stat) == 0 && home_stat.st_uid == geteuid());
    CHECK((home_stat.st_mode & 0777) == 0700);
    CHECK(mkdirat(home_fd, ".Trash", 0700) == 0);
    CHECK(mkdirat(home_fd, ".Trash/gh", 0700) == 0);
    CHECK(mkdirat(home_fd, ".cache", 0700) == 0);
    CHECK(mkdirat(home_fd, ".cache/gh", 0700) == 0);
    CHECK(fstatat(home_fd, ".Trash", &trash_stat, AT_SYMLINK_NOFOLLOW) == 0);
    CHECK(trash_stat.st_uid == geteuid() && (trash_stat.st_mode & 0777) == 0700);
    target_fd = openat(home_fd, ".cache/gh", O_DIRECTORY | O_NOFOLLOW | O_RDONLY | O_CLOEXEC);
    CHECK(target_fd >= 0 && fstat(target_fd, &original) == 0);
    CHECK(original.st_dev == home_stat.st_dev && original.st_dev == trash_stat.st_dev);
    fixture_path(source_path, ".cache/gh");
    fixture_path(moved_path, ".Trash/gh 2");
    fixture_path(decoy_path, ".Trash/gh");
}

static int fake_dispatch(const char *path, char receipt[PATH_MAX], const struct stat *expected) {
    CHECK(++calls == 1);
    CHECK(strcmp(path, source_path) == 0);
    CHECK(expected->st_dev == original.st_dev && expected->st_ino == original.st_ino);
    CHECK(expected->st_gen == original.st_gen);
    if (behavior == REFUSE) return MOVE_REFUSED;
    if (behavior == INTACT_FAILURE) return MOVE_FAILED;
    CHECK(renameatx_np(home_fd, ".cache/gh", home_fd, ".Trash/gh 2", RENAME_EXCL) == 0);
    if (behavior == LOST_RESULT) return MOVE_UNKNOWN;
    if (behavior == MOVED_FAILURE) return MOVE_FAILED;
    const char *result = behavior == WRONG_ITEM ? decoy_path : moved_path;
    if (behavior == EMPTY_RECEIPT) result = "";
    CHECK(strlcpy(receipt, result, PATH_MAX) < PATH_MAX);
    return MOVE_OK;
}

static void attempt(const struct stat *plan, int status, unsigned dispatches) {
    calls = 0;
    int64_t secs = -1, nanos = -1;
    int got = move_in_home(target_fd, test_home, source_path, (uint32_t)plan->st_dev,
                           plan->st_ino, plan->st_gen, &secs, &nanos, fake_dispatch);
    if (got != status || calls != dispatches) {
        fprintf(stderr, "expected status %d and %u calls, got %d and %u\n",
                status, dispatches, got, calls);
        exit(EXIT_FAILURE);
    }
    if (status == MOVE_OK) {
        struct stat moved;
        CHECK(lstat(moved_path, &moved) == 0);
        CHECK(moved.st_dev == original.st_dev && moved.st_ino == original.st_ino);
        CHECK(secs == moved.st_ctimespec.tv_sec && nanos == moved.st_ctimespec.tv_nsec);
    } else CHECK(secs == -1 && nanos == -1);
}

static void check_preflight(void) {
    struct stat stale = original;
    stale.st_gen ^= 1;
    attempt(&stale, MOVE_REFUSED, 0);
    fixture_path(source_path, ".cache/../.cache/gh");
    attempt(&original, MOVE_REFUSED, 0);

    CHECK(renameat(home_fd, ".cache/gh", home_fd, ".cache/stale") == 0);
    fixture_path(source_path, ".cache/stale");
    attempt(&original, MOVE_REFUSED, 0); // same object outside the allowlist
    fixture_path(source_path, ".cache/gh");
    CHECK(mkdirat(home_fd, ".cache/gh", 0700) == 0);
    struct stat replacement;
    CHECK(lstat(source_path, &replacement) == 0 && replacement.st_ino != original.st_ino);
    attempt(&original, MOVE_REFUSED, 0);     // descriptor matches, path does not
    attempt(&replacement, MOVE_REFUSED, 0);  // path matches, descriptor does not
    CHECK(unlinkat(home_fd, ".cache/gh", AT_REMOVEDIR) == 0);
    CHECK(renameat(home_fd, ".cache/stale", home_fd, ".cache/gh") == 0);

    CHECK(renameat(home_fd, ".cache", home_fd, "original") == 0);
    CHECK(symlinkat("original", home_fd, ".cache") == 0);
    CHECK(lstat(source_path, &replacement) == 0 && replacement.st_ino == original.st_ino);
    attempt(&original, MOVE_REFUSED, 0);
    CHECK(unlinkat(home_fd, ".cache", 0) == 0);
    CHECK(renameat(home_fd, "original", home_fd, ".cache") == 0);

    CHECK(fchmodat(home_fd, ".Trash", 0755, 0) == 0);
    attempt(&original, MOVE_REFUSED, 0);
    CHECK(fchmodat(home_fd, ".Trash", 0700, 0) == 0);
}

int main(void) {
    fixture_setup();
    check_preflight();
    behavior = REFUSE;
    attempt(&original, MOVE_REFUSED, 1);
    behavior = INTACT_FAILURE;
    attempt(&original, MOVE_REFUSED, 1);
    for (behavior = LOST_RESULT; behavior <= VERIFIED; ++behavior) {
        attempt(&original, behavior == VERIFIED ? MOVE_OK : MOVE_UNKNOWN, 1);
        struct stat item;
        CHECK(lstat(source_path, &item) == -1 && errno == ENOENT);
        CHECK(lstat(moved_path, &item) == 0 && item.st_ino == original.st_ino);
        CHECK(lstat(decoy_path, &item) == 0 && item.st_ino != original.st_ino);
        CHECK(renameatx_np(home_fd, ".Trash/gh 2", home_fd, ".cache/gh", RENAME_EXCL) == 0);
    }
    return EXIT_SUCCESS;
}
