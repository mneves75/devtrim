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

#define XCODE "Library/Developer/Xcode"
#define BUILD_ROOT XCODE "/DerivedData/Example"
static const char *const trash_only_dirs[] = {
    ".claude", ".claude/cache", ".claude/projects", "Downloads", "Downloads/folder.pkg",
    "Library/Developer", XCODE, XCODE "/iOS DeviceSupport", XCODE "/iOS DeviceSupport/18.1",
    XCODE "/Archives", XCODE "/Archives/Example", XCODE "/DerivedData", BUILD_ROOT, BUILD_ROOT "/Build"
};

static void fixture_cleanup(void) {
    if (target_fd >= 0) close(target_fd);
    if (home_fd >= 0) {
        // Only the known empty directories created here. Remove the test link
        // first if a failed assertion interrupted the parent replacement.
        unlinkat(home_fd, ".cache", 0);
        const char *files[] = {
            ".claude/cache/DISK_SPACE_KEEP", "Downloads/tool.dmg", "Downloads/link.dmg",
            "Downloads/review.txt",
            ".Trash/first", ".Trash/gh/caf\xc3\xa9",
            ".cache/gh/nested/link", ".cache/gh/nested/data", ".Trash/document",
            "sample/.git/HEAD", "sample/.git/config", "sample/.git/index",
            "sample/Cargo.toml",
            "sample/package.json", "sample/DISK_SPACE_KEEP", "sample/target/CACHEDIR.TAG"
        };
        for (size_t i = 0; i < sizeof files / sizeof files[0]; ++i)
            unlinkat(home_fd, files[i], 0);
        unlinkat(home_fd, BUILD_ROOT "/SourcePackages/checkouts/example", AT_REMOVEDIR);
        unlinkat(home_fd, BUILD_ROOT "/SourcePackages/checkouts", AT_REMOVEDIR);
        unlinkat(home_fd, BUILD_ROOT "/SourcePackages", AT_REMOVEDIR);
        for (size_t i = sizeof trash_only_dirs / sizeof *trash_only_dirs; i; --i)
            unlinkat(home_fd, trash_only_dirs[i - 1], AT_REMOVEDIR);
        const char *dirs[] = {
            ".cache/gh/nested",
            "sample/.git", "sample/target", "sample/node_modules", "sample",
            "Library/Caches/pnpm/v10/metadata", "Library/Caches/pnpm/v10/dlx",
            "Library/Caches/pnpm/v10", "Library/Caches/pnpm", "Library/Caches", "Library",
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
                           plan->st_ino, plan->st_gen, FIXED_CACHE, -1, &secs, &nanos, TO_TRASH, fake_dispatch);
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

static int count_dispatch(const char *path, char receipt[PATH_MAX], const struct stat *expected) {
    (void)path; (void)receipt; (void)expected;
    ++calls;
    return MOVE_REFUSED;
}

static void check_scope(const char *relative, enum TrashAuthority authority, int checkout, unsigned allowed) {
    char path[PATH_MAX];
    fixture_path(path, relative);
    int fd = openat(home_fd, relative, authority == INSTALLER ? dir_flags & ~O_DIRECTORY : dir_flags);
    struct stat plan;
    CHECK(fd >= 0 && fstat(fd, &plan) == 0);
    calls = 0;
    int64_t secs = -1, nanos = -1;
    CHECK(move_in_home(fd, test_home, path, (uint32_t)plan.st_dev, plan.st_ino, plan.st_gen,
                       authority, checkout, &secs, &nanos, TO_TRASH, count_dispatch) == MOVE_REFUSED);
    CHECK(calls == allowed && secs == -1 && nanos == -1);
    if (allowed && (authority == AGENT_CACHE || authority == XCODE_DIRECTORY || authority == INSTALLER))
        CHECK(move_in_home(fd, test_home, path, (uint32_t)plan.st_dev, plan.st_ino, plan.st_gen,
                           authority, checkout, &secs, &nanos, PERMANENT, NULL) == MOVE_REFUSED);
    CHECK(close(fd) == 0);
}

static void create_proof(const char *relative, const char *content) {
    int fd = openat(home_fd, relative, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    CHECK(fd >= 0 && write(fd, content, strlen(content)) == (ssize_t)strlen(content));
    CHECK(close(fd) == 0);
}

static void check_trash_only_scopes(void) {
    for (size_t i = 0; i < sizeof trash_only_dirs / sizeof *trash_only_dirs; ++i)
        CHECK(!mkdirat(home_fd, trash_only_dirs[i], 0700));
    check_scope(".claude/cache", AGENT_CACHE, -1, 1);
    check_scope(".claude/cache", FIXED_CACHE, -1, 0);
    check_scope(".claude/projects", AGENT_CACHE, -1, 0);
    create_proof(".claude/cache/DISK_SPACE_KEEP", "paused");
    check_scope(".claude/cache", AGENT_CACHE, -1, 0);

    check_scope(XCODE "/iOS DeviceSupport/18.1", XCODE_DIRECTORY, -1, 1);
    check_scope(XCODE "/Archives/Example", XCODE_DIRECTORY, -1, 0);
    check_scope(BUILD_ROOT, XCODE_DIRECTORY, -1, 1);
    check_scope(BUILD_ROOT "/Build", XCODE_DIRECTORY, -1, 0);
    CHECK(!mkdirat(home_fd, BUILD_ROOT "/SourcePackages", 0700));
    CHECK(!mkdirat(home_fd, BUILD_ROOT "/SourcePackages/checkouts", 0700));
    check_scope(BUILD_ROOT "/Build", XCODE_DIRECTORY, -1, 0);
    CHECK(!mkdirat(home_fd, BUILD_ROOT "/SourcePackages/checkouts/example", 0700));
    check_scope(BUILD_ROOT, XCODE_DIRECTORY, -1, 0);
    check_scope(BUILD_ROOT "/SourcePackages", XCODE_DIRECTORY, -1, 0);
    check_scope(BUILD_ROOT "/Build", XCODE_DIRECTORY, -1, 1);

    create_proof("Downloads/tool.dmg", "fixture");
    create_proof("Downloads/review.txt", "keep");
    check_scope("Downloads/tool.dmg", INSTALLER, -1, 1);
    check_scope("Downloads/folder.pkg", INSTALLER, -1, 0);
    check_scope("Downloads/review.txt", INSTALLER, -1, 0);
    CHECK(!linkat(home_fd, "Downloads/tool.dmg", home_fd, "Downloads/link.dmg", 0));
    check_scope("Downloads/tool.dmg", INSTALLER, -1, 0);
}

static void check_scopes(void) {
    const char *dirs[] = {
        "Library", "Library/Caches", "Library/Caches/pnpm", "Library/Caches/pnpm/v10",
        "Library/Caches/pnpm/v10/metadata", "Library/Caches/pnpm/v10/dlx",
        "sample", "sample/.git", "sample/target", "sample/node_modules"
    };
    for (size_t i = 0; i < sizeof dirs / sizeof dirs[0]; ++i)
        CHECK(mkdirat(home_fd, dirs[i], 0700) == 0);
    check_scope("Library/Caches/pnpm/v10/metadata", PNPM_METADATA, -1, 1);
    check_scope("Library/Caches/pnpm/v10/metadata", FIXED_CACHE, -1, 0);
    check_scope("Library/Caches/pnpm/v10/dlx", PNPM_METADATA, -1, 0);
    int project = openat(home_fd, "sample", dir_flags);
    CHECK(project >= 0);
    create_proof("sample/.git/HEAD", "ref: refs/heads/main\n");
    create_proof("sample/.git/config", "[core]\n");
    create_proof("sample/package.json", "{}");
    check_scope("sample/node_modules", NODE_MODULES, project, 0);
    create_proof("sample/.git/index", "DIRC");
    check_scope("sample/node_modules", NODE_MODULES, project, 1);
    check_scope("sample/node_modules", NAMED_OUTPUT, project, 0);
    check_scope("sample/node_modules", NODE_MODULES, home_fd, 0);
    check_scope("sample/target", TAGGED_OUTPUT, project, 0);
    create_proof("sample/target/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55\n");
    check_scope("sample/target", TAGGED_OUTPUT, project, 1);
    check_scope("sample/target", NAMED_OUTPUT, project, 0);
    create_proof("sample/Cargo.toml", "[package]\n");
    check_scope("sample/target", TAGGED_OUTPUT, project, 0);
    check_scope("sample/target", NAMED_OUTPUT, project, 1);
    create_proof("sample/DISK_SPACE_KEEP", "paused");
    check_scope("sample/target", NAMED_OUTPUT, project, 0);
    check_scope("sample/node_modules", NODE_MODULES, project, 0);
    CHECK(close(project) == 0);
}

static int permanent_attempt(void) {
    int64_t secs = -1, nanos = -1;
    return move_in_home(target_fd, test_home, source_path, (uint32_t)original.st_dev,
                        original.st_ino, original.st_gen, FIXED_CACHE, -1,
                        &secs, &nanos, PERMANENT, NULL);
}

static void check_permanent(void) {
    CHECK(!mkdirat(target_fd, "nested", 0700));
    create_proof(".cache/gh/nested/data", "preserve on failed checks");
    CHECK(!symlinkat(decoy_path, target_fd, "nested/link"));
    CHECK(permanent_attempt() == MOVE_REFUSED);
    CHECK(!unlinkat(target_fd, "nested/link", 0));
    struct stat root, before, after;
    CHECK(!fstat(target_fd, &root));
    CHECK(!fstatat(target_fd, "nested/data", &before, AT_SYMLINK_NOFOLLOW));
    struct ShredNode *tree = NULL;
    unsigned remaining = 10;
    CHECK(snapshot_tree(target_fd, &root, &tree, 0, &remaining));
    // A descendant changes after inspection. The stale snapshot must
    // trigger exclusive restoration without removing any of its contents.
    CHECK(!fchmodat(target_fd, "nested/data", 0400, 0));
    char parent_path[PATH_MAX];
    fixture_path(parent_path, ".cache");
    int parent = openat(home_fd, ".cache", dir_flags);
    CHECK(parent >= 0);
    CHECK(quarantine_entry(parent, parent_path, "gh", target_fd, &root, tree) == MOVE_REFUSED);
    free_tree(tree);
    CHECK(still_named(parent, "gh", target_fd, &root));
    CHECK(!fstatat(target_fd, "nested/data", &after, AT_SYMLINK_NOFOLLOW));
    CHECK(same_item(&before, &after) && after.st_size == before.st_size);
    int nested = openat(target_fd, "nested", dir_flags);
    CHECK(nested >= 0);
    int data = openat(nested, "data", O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    CHECK(data >= 0);
    int result = permanent_attempt();
    if (result != MOVE_OK) {
        int failure = errno;
        struct stat file_stat, dir_stat, root_stat;
        fprintf(stderr, "permanent status=%d errno=%d absent(data,nested,root)=%d,%d,%d\n",
                result, failure, absent(nested, "data"), absent(target_fd, "nested"), absent(parent, "gh"));
        if (!fstat(data, &file_stat) && !fstat(nested, &dir_stat) && !fstat(target_fd, &root_stat))
            fprintf(stderr, "held links(data,nested,root)=%u,%u,%u\n", (unsigned)file_stat.st_nlink,
                    (unsigned)dir_stat.st_nlink, (unsigned)root_stat.st_nlink);
    }
    CHECK(!close(data) && !close(nested));
    CHECK(result == MOVE_OK);
    CHECK(absent(parent, "gh") && !close(parent));
    CHECK(!lstat(decoy_path, &after) && S_ISDIR(after.st_mode));
}

static void check_batch_preflight(void) {
    create_proof(".Trash/first", "unchanged");
    create_proof(".Trash/gh/caf\xc3\xa9", "unsupported name");
    int trash = openat(home_fd, ".Trash", dir_flags);
    int first = openat(trash, "first", O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    int second = openat(trash, "gh", dir_flags);
    CHECK(trash >= 0 && first >= 0 && second >= 0);
    struct stat bin, file, dir, child, now;
    CHECK(!fstat(trash, &bin) && !fstat(first, &file) && !fstat(second, &dir));
    CHECK(!fstatat(second, "caf\xc3\xa9", &child, AT_SYMLINK_NOFOLLOW));
    CHECK(devtrim_permanent_preflight(first, (uint32_t)file.st_dev, file.st_ino, file.st_gen) == 1);
    CHECK(devtrim_permanent_preflight(second, (uint32_t)dir.st_dev, dir.st_ino, dir.st_gen) == 0);
    // Compare the names and change times too. A rename followed by recovery
    // would preserve file contents but still mutate the batch.
    CHECK(!fstat(trash, &now) && unchanged(&bin, &now));
    CHECK(!fstatat(trash, "first", &now, AT_SYMLINK_NOFOLLOW) && unchanged(&file, &now));
    CHECK(!fstatat(trash, "gh", &now, AT_SYMLINK_NOFOLLOW) && unchanged(&dir, &now));
    CHECK(!fstatat(second, "caf\xc3\xa9", &now, AT_SYMLINK_NOFOLLOW) && unchanged(&child, &now));
    CHECK(!close(first) && !close(second) && !close(trash));
}

static void check_empty_entry(void) {
    int trash = openat(home_fd, ".Trash", dir_flags);
    CHECK(trash >= 0);
    create_proof(".Trash/document", "only this entry");
    int fd = openat(trash, "document", O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    struct stat st;
    CHECK(fd >= 0 && !fstat(fd, &st));
    char path[PATH_MAX];
    fixture_path(path, ".Trash/document");
    CHECK(empty_in_home(fd, test_home, path, (uint32_t)st.st_dev, st.st_ino, st.st_gen,
                        home_fd) == MOVE_REFUSED);
    CHECK(empty_in_home(fd, test_home, path, (uint32_t)st.st_dev, st.st_ino, st.st_gen ^ 1,
                        trash) == MOVE_REFUSED);
    CHECK(still_named(trash, "document", fd, &st));
    CHECK(empty_in_home(fd, test_home, path, (uint32_t)st.st_dev, st.st_ino, st.st_gen,
                        trash) == MOVE_OK);
    CHECK(absent(trash, "document") && !close(fd) && !close(trash));
}

int main(void) {
    fixture_setup();
    check_scopes();
    check_trash_only_scopes();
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
    check_permanent();
    check_empty_entry();
    check_batch_preflight();
    return EXIT_SUCCESS;
}
