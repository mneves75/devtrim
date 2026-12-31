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
#define CHAINS "Library/Developer/Toolchains"
#define OLD_CHAIN CHAINS "/old.xctoolchain"
#define NEW_CHAIN CHAINS "/new.xctoolchain"
#define LATEST_CHAIN CHAINS "/swift-latest.xctoolchain"
#define CHAIN_ALIAS CHAINS "/alias"
#define GRADLE_CACHES ".gradle/caches"
#define GRADLE_DISTS ".gradle/wrapper/dists"
#define NPM_DEFAULT ".npm/_cacache"
#define NPM_ALT ".cache/npm/_cacache"
#define BREW_ROOT "Library/Caches/Homebrew"
#define BREW_DIR BREW_ROOT "/downloads"
#define BREW_FILE BREW_ROOT "/formula.json"
#define BREW_CLONE BREW_ROOT "/formula--git"
#define WHEEL_DIR "wheels-v8/url/db0124ea25475e1c/trimfixture"
#define WHEEL WHEEL_DIR "/0.1-py3-none-any"
#define ARCHIVE_LINK "../../../../archive-v0/j8aa3przpo3ow7oh1pt910pw"
#define CODEX_STANDALONE ".codex/packages/standalone"
#define CODEX_RELEASES CODEX_STANDALONE "/releases"
#define CODEX_OLD_RELEASE "1.0.0-aarch64-apple-darwin"
#define CODEX_ACTIVE_RELEASE "2.0.0-aarch64-apple-darwin"
#define CODEX_REVIEWED CODEX_RELEASES "/" CODEX_OLD_RELEASE
#define CODEX_ACTIVE CODEX_RELEASES "/" CODEX_ACTIVE_RELEASE
#define CODEX_RECEIVED ".Trash/" CODEX_OLD_RELEASE
static const char *const trash_only_dirs[] = {
    ".codex", ".codex/sessions", ".codex/sessions/2025", ".codex/sessions/2025/01",
    ".codex/sessions/2025/01/11", ".codex/shell_snapshots",
    ".codex/packages", CODEX_STANDALONE, CODEX_RELEASES, CODEX_ACTIVE, CODEX_REVIEWED, CODEX_REVIEWED "/bin",
    ".claude", ".claude/cache", ".claude/projects", "Downloads", "Downloads/folder.pkg",
    "Library/Developer", XCODE, XCODE "/iOS DeviceSupport", XCODE "/iOS DeviceSupport/18.1",
    XCODE "/Archives", XCODE "/Archives/Example", XCODE "/DerivedData", BUILD_ROOT, BUILD_ROOT "/Build",
    CHAINS, OLD_CHAIN, NEW_CHAIN, CHAINS "/.hidden.xctoolchain", OLD_CHAIN "/nested.xctoolchain"
};

static void fixture_cleanup(void) {
    if (target_fd >= 0) close(target_fd);
    if (home_fd >= 0) {
        // Only the known empty directories created here. Remove the test link
        // first if a failed assertion interrupted the parent replacement.
        unlinkat(home_fd, ".cache", 0);
        const char *files[] = {
            ".npm/.git", ".npm/team/DISK_SPACE_KEEP", ".cache/npm/DISK_SPACE_KEEP", NPM_DEFAULT "/content/link",
            NPM_DEFAULT "/content/HEAD", NPM_DEFAULT "/content/.git",
            "Library/Caches/.git", BREW_ROOT "/DISK_SPACE_KEEP", BREW_DIR "/nested/DISK_SPACE_KEEP",
            BREW_CLONE "/.git", BREW_FILE, BREW_ROOT "/second", BREW_ROOT "/alias",
            ".cache/uv/" WHEEL, ".cache/uv/" WHEEL ".lock", ".cache/uv/link",
            ".cache/uv/" WHEEL_DIR "/.lock",
            ".cache/uv/sdists-v9/link", ".cache/uv/tag-saved",
            LATEST_CHAIN, CHAIN_ALIAS, OLD_CHAIN "/DISK_SPACE_KEEP", OLD_CHAIN "/external", OLD_CHAIN "/pending",
            ".git", "DISK_SPACE_KEEP", ".gradle/.git", ".gradle/DISK_SPACE_KEEP",
            ".gradle/wrapper/.git", ".gradle/wrapper/DISK_SPACE_KEEP",
            GRADLE_CACHES "/modules-2", GRADLE_DISTS "/gradle-9-bin",
            ".cache/uv/.lock", ".cache/uv/saved", ".cache/uv/CACHEDIR.TAG",
            ".cache/uv/sdists-v9/.git", ".cache/uv/sdists-v9/nested/.git",
            ".Trash/uv/.lock", ".Trash/uv/saved", ".Trash/uv/CACHEDIR.TAG", ".Trash/uv/sdists-v9/.git",
            ".codex/sessions/2025/01/11/rollout.jsonl", ".codex/shell_snapshots/fixture.sh",
            CODEX_STANDALONE "/current", CODEX_STANDALONE "/install.lock", CODEX_STANDALONE "/other.lock",
            CODEX_ACTIVE "/codex-package.json", CODEX_REVIEWED "/codex-package.json", CODEX_REVIEWED "/bin/codex",
            CODEX_REVIEWED "/codex", CODEX_REVIEWED "/unexpected", CODEX_REVIEWED "/nested/codex",
            CODEX_RECEIVED "/codex-package.json", CODEX_RECEIVED "/bin/codex", CODEX_RECEIVED "/codex",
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
        unlinkat(home_fd, CODEX_STANDALONE "/install.lock.d", AT_REMOVEDIR);
        unlinkat(home_fd, CODEX_REVIEWED "/nested", AT_REMOVEDIR);
        unlinkat(home_fd, CODEX_RECEIVED "/bin", AT_REMOVEDIR);
        unlinkat(home_fd, CODEX_RECEIVED, AT_REMOVEDIR);
        for (size_t i = sizeof trash_only_dirs / sizeof *trash_only_dirs; i; --i)
            unlinkat(home_fd, trash_only_dirs[i - 1], AT_REMOVEDIR);
        const char *dirs[] = {
            "go/pkg/mod/cache/download", "go/pkg/mod/cache", "go/pkg/mod", "go/pkg", "go",
            NPM_DEFAULT "/content/objects", NPM_DEFAULT "/content/refs", NPM_DEFAULT "/content/_npx",
            ".npm/team/test/_cacache", ".npm/team/test", ".npm/team", ".npm/_npx/_cacache",
            ".cache/npm/dev/_cacache", ".cache/npm/dev", ".npm/.hidden/_cacache", ".npm/.hidden",
            ".npm/team.TFSTATE/_cacache", ".npm/team.TFSTATE",
            NPM_DEFAULT "/content", NPM_DEFAULT, ".npm/_npx", ".npm", NPM_ALT, ".cache/npm",
            BREW_CLONE "/.git", BREW_CLONE, BREW_DIR "/nested", BREW_DIR, BREW_ROOT,
            ".cache/uv/" WHEEL_DIR, ".cache/uv/wheels-v8/url/db0124ea25475e1c",
            ".cache/uv/wheels-v8/url", ".cache/uv/wheels-v8",
            GRADLE_DISTS "/gradle-9-all", GRADLE_DISTS "/gradle-9-bin", GRADLE_DISTS "/gradle-9-src",
            GRADLE_DISTS, ".gradle/wrapper", GRADLE_CACHES "/modules-2", GRADLE_CACHES, ".gradle",
            ".cache/uv/sdists-v9/nested", ".cache/uv/sdists-v9", ".cache/uv",
            ".Trash/uv/sdists-v9", ".Trash/uv",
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
                           plan->st_ino, plan->st_gen, FIXED_CACHE, -1, 0, &secs, &nanos, TO_TRASH, fake_dispatch);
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
    int fd = openat(home_fd, relative, (authority == INSTALLER || authority == HISTORY_FILE || authority == BREW_ENTRY)
                    ? dir_flags & ~O_DIRECTORY : dir_flags);
    struct stat plan;
    CHECK(fd >= 0 && fstat(fd, &plan) == 0);
    calls = 0;
    int64_t secs = -1, nanos = -1;
    CHECK(move_in_home(fd, test_home, path, (uint32_t)plan.st_dev, plan.st_ino, plan.st_gen,
                       authority, checkout, 60, &secs, &nanos, TO_TRASH, count_dispatch) == MOVE_REFUSED);
    CHECK(calls == allowed && secs == -1 && nanos == -1);
    if (allowed && (authority == AGENT_CACHE || authority == HISTORY_FILE || authority == SESSION_DAY ||
                    authority == CODEX_RELEASE || authority == GO_MODULES))
        CHECK(move_in_home(fd, test_home, path, (uint32_t)plan.st_dev, plan.st_ino, plan.st_gen,
                           authority, checkout, 0, &secs, &nanos, PERMANENT, NULL) == MOVE_REFUSED);
    CHECK(close(fd) == 0);
}

static void create_proof(const char *relative, const char *content) {
    int fd = openat(home_fd, relative, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    CHECK(fd >= 0 && write(fd, content, strlen(content)) == (ssize_t)strlen(content));
    CHECK(close(fd) == 0);
}

static void check_lock_held(const char *relative) {
    int other = openat(home_fd, relative, O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    CHECK(other >= 0 && flock(other, LOCK_SH | LOCK_NB) == -1 && errno == EWOULDBLOCK);
    CHECK(!close(other));
}

static int uv_dispatch(const char *path, char receipt[PATH_MAX], const struct stat *expected) {
    struct stat st;
    ++calls;
    CHECK(!lstat(path, &st) && unchanged(expected, &st));
    check_lock_held(".cache/uv/.lock");
    if (behavior == REFUSE) return MOVE_REFUSED;
    CHECK(!renameatx_np(home_fd, ".cache/uv", home_fd, ".Trash/uv", RENAME_EXCL));
    check_lock_held(".Trash/uv/.lock");
    if (behavior == WRONG_ITEM) {
        CHECK(!renameatx_np(home_fd, ".Trash/uv/.lock", home_fd, ".Trash/uv/saved", RENAME_EXCL));
        create_proof(".Trash/uv/.lock", "");
    }
    fixture_path(receipt, ".Trash/uv");
    return MOVE_OK;
}

static void uv_attempt(int fd, enum Disposition disposition, int status, unsigned dispatches) {
    struct stat plan;
    char path[PATH_MAX];
    fixture_path(path, ".cache/uv");
    CHECK(!fstat(fd, &plan));
    calls = 0;
    int64_t secs = -1, nanos = -1;
    CHECK(move_in_home(fd, test_home, path, (uint32_t)plan.st_dev, plan.st_ino, plan.st_gen,
                       UV_CACHE, -1, 0, &secs, &nanos, disposition, uv_dispatch) == status);
    CHECK(calls == dispatches);
    if (status != MOVE_OK) CHECK(secs == -1 && nanos == -1);
}

static void uv_trash_only(int uv, int allowed) {
    struct stat st;
    CHECK(!fstat(uv, &st));
    CHECK(devtrim_uv_trash_preflight(uv, (uint32_t)st.st_dev, st.st_ino, st.st_gen) == allowed);
    CHECK(!devtrim_uv_permanent_preflight(uv, (uint32_t)st.st_dev, st.st_ino, st.st_gen));
    uv_attempt(uv, TO_TRASH, MOVE_REFUSED, allowed);
    uv_attempt(uv, PERMANENT, MOVE_REFUSED, 0);
}

// Model the locks and archive references emitted by uv 0.14.0.
static void check_uv_wheels(int uv) {
    int root = openat(uv, ".lock", O_RDWR | O_NOFOLLOW | O_CLOEXEC);
    CHECK(root >= 0 && !fchmod(root, 0666));
    uv_trash_only(uv, 1);
    CHECK(write(root, "x", 1) == 1);
    uv_trash_only(uv, 0);
    CHECK(!ftruncate(root, 0));
    CHECK(!fchmod(root, 0664));
    uv_trash_only(uv, 0);
    CHECK(!fchmod(root, 0666));
    CHECK(!renameatx_np(uv, "CACHEDIR.TAG", uv, "tag-saved", RENAME_EXCL));
    uv_trash_only(uv, 0);
    CHECK(!renameatx_np(uv, "tag-saved", uv, "CACHEDIR.TAG", RENAME_EXCL));
    CHECK(!fchmod(root, 0600) && !close(root));

    const char *dirs[] = { "wheels-v8", "wheels-v8/url", "wheels-v8/url/db0124ea25475e1c", WHEEL_DIR };
    for (size_t i = 0; i < sizeof dirs / sizeof *dirs; ++i) CHECK(!mkdirat(uv, dirs[i], 0700));
    int wheel = openat(uv, WHEEL ".lock", O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW, 0600);
    CHECK(wheel >= 0 && !fchmod(wheel, 0666));
    uv_trash_only(uv, 1);
    // Only the cache root has an unnamed shared lock. A wheel lock needs a stem.
    CHECK(!renameatx_np(uv, WHEEL ".lock", uv, WHEEL_DIR "/.lock", RENAME_EXCL));
    uv_trash_only(uv, 0);
    CHECK(!renameatx_np(uv, WHEEL_DIR "/.lock", uv, WHEEL ".lock", RENAME_EXCL));
    CHECK(write(wheel, "x", 1) == 1);
    uv_trash_only(uv, 0);
    CHECK(!ftruncate(wheel, 0) && !close(wheel));
    CHECK(!symlinkat(ARCHIVE_LINK, uv, WHEEL));
    uv_trash_only(uv, 1);
    CHECK(!unlinkat(uv, WHEEL ".lock", 0));
    uv_trash_only(uv, 1);
    CHECK(!symlinkat(ARCHIVE_LINK, uv, WHEEL ".lock"));
    uv_trash_only(uv, 0);
    CHECK(!unlinkat(uv, WHEEL ".lock", 0));
    CHECK(!symlinkat(ARCHIVE_LINK, uv, WHEEL_DIR "/.lock"));
    uv_trash_only(uv, 0);
    CHECK(!unlinkat(uv, WHEEL_DIR "/.lock", 0));
    CHECK(!symlinkat("archive-v0/leaf", uv, "link"));
    uv_trash_only(uv, 0);
    CHECK(!unlinkat(uv, "link", 0));
    CHECK(!symlinkat("../archive-v0/leaf", uv, "sdists-v9/link"));
    uv_trash_only(uv, 0);
    CHECK(!unlinkat(uv, "sdists-v9/link", 0));
    CHECK(!unlinkat(uv, WHEEL, 0));
    const char *bad[] = {
        "../../../archive-v0/leaf", "../" ARCHIVE_LINK, ARCHIVE_LINK "/extra",
        "../../../../archive-v0/..", "../../../../archive-vX/leaf", "../../../../archive-v0/leaf.txt"
    };
    for (size_t i = 0; i < sizeof bad / sizeof *bad; ++i) {
        CHECK(!symlinkat(bad[i], uv, WHEEL));
        uv_trash_only(uv, 0);
        CHECK(!unlinkat(uv, WHEEL, 0));
    }
    for (size_t i = sizeof dirs / sizeof *dirs; i; --i) CHECK(!unlinkat(uv, dirs[i - 1], AT_REMOVEDIR));
}

static void check_uv(void) {
    CHECK(!mkdirat(home_fd, ".cache/uv", 0700));
    int uv = openat(home_fd, ".cache/uv", dir_flags);
    CHECK(uv >= 0 && !mkdirat(uv, "sdists-v9", 0700));
    create_proof(".cache/uv/sdists-v9/.git", "");
    check_scope(".cache/uv", FIXED_CACHE, -1, 0);
    check_scope(".cache/gh", UV_CACHE, -1, 0);
    struct stat st;
    CHECK(!fstat(uv, &st));
    CHECK(!devtrim_uv_permanent_preflight(uv, (uint32_t)st.st_dev, st.st_ino, st.st_gen));
    create_proof(".cache/uv/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55\n");
    CHECK(!fstat(uv, &st));
    CHECK(!devtrim_permanent_preflight(uv, (uint32_t)st.st_dev, st.st_ino, st.st_gen));
    CHECK(devtrim_uv_permanent_preflight(uv, (uint32_t)st.st_dev, st.st_ino, st.st_gen));
    CHECK(absent(uv, ".lock"));
    CHECK(!symlinkat("CACHEDIR.TAG", uv, ".lock"));
    uv_attempt(uv, TO_TRASH, MOVE_REFUSED, 0);
    CHECK(!unlinkat(uv, ".lock", 0));
    char lock_path[PATH_MAX];
    fixture_path(lock_path, ".cache/uv/.lock");
    CHECK(!mkfifo(lock_path, 0600));
    uv_attempt(uv, PERMANENT, MOVE_REFUSED, 0);
    CHECK(!unlinkat(uv, ".lock", 0));

    behavior = REFUSE;
    uv_attempt(uv, TO_TRASH, MOVE_REFUSED, 1);
    int running = openat(uv, ".lock", O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    CHECK(running >= 0 && !flock(running, LOCK_SH | LOCK_NB));
    uv_attempt(uv, TO_TRASH, MOVE_BUSY, 0);
    uv_attempt(uv, PERMANENT, MOVE_BUSY, 0);
    CHECK(!flock(running, LOCK_UN) && !close(running));
    CHECK(!linkat(uv, ".lock", uv, "saved", 0));
    uv_attempt(uv, TO_TRASH, MOVE_REFUSED, 0);
    CHECK(!unlinkat(uv, "saved", 0));
    check_uv_wheels(uv);

    CHECK(!mkdirat(uv, "sdists-v9/nested", 0700));
    create_proof(".cache/uv/sdists-v9/nested/.git", "");
    uv_attempt(uv, TO_TRASH, MOVE_REFUSED, 0);
    CHECK(!unlinkat(uv, "sdists-v9/nested/.git", 0));
    CHECK(!unlinkat(uv, "sdists-v9/nested", AT_REMOVEDIR));
    CHECK(!unlinkat(uv, "sdists-v9/.git", 0));
    create_proof(".cache/uv/sdists-v9/.git", "gitdir: elsewhere\n");
    uv_attempt(uv, PERMANENT, MOVE_REFUSED, 0);
    CHECK(!unlinkat(uv, "sdists-v9/.git", 0));
    create_proof(".cache/uv/sdists-v9/.git", "");

    behavior = VERIFIED;
    uv_attempt(uv, TO_TRASH, MOVE_OK, 1);
    CHECK(!renameatx_np(home_fd, ".Trash/uv", home_fd, ".cache/uv", RENAME_EXCL));
    uv_attempt(uv, PERMANENT, MOVE_OK, 0);
    CHECK(absent(home_fd, ".cache/uv") && !close(uv));

    // Replacing the lock after dispatch invalidates an otherwise valid receipt.
    CHECK(!mkdirat(home_fd, ".cache/uv", 0700));
    uv = openat(home_fd, ".cache/uv", dir_flags);
    CHECK(uv >= 0);
    behavior = WRONG_ITEM;
    uv_attempt(uv, TO_TRASH, MOVE_UNKNOWN, 1);
    CHECK(absent(home_fd, ".cache/uv") && !close(uv));
}

static void check_permanent_scope(const char *relative, enum TrashAuthority authority, int status) {
    char path[PATH_MAX];
    fixture_path(path, relative);
    int fd = openat(home_fd, relative, (authority == BREW_ENTRY || authority == INSTALLER)
                    ? dir_flags & ~O_DIRECTORY : dir_flags);
    struct stat st;
    CHECK(fd >= 0 && !fstat(fd, &st));
    int64_t secs = -1, nanos = -1;
    CHECK(move_in_home(fd, test_home, path, (uint32_t)st.st_dev, st.st_ino, st.st_gen,
                       authority, -1, 0, &secs, &nanos, PERMANENT, NULL) == status);
    if (status == MOVE_OK) CHECK(absent(home_fd, relative));
    else CHECK(still_named(home_fd, relative, fd, &st));
    CHECK(!close(fd));
}

// Exercise the final check separately from the earlier move_in_home
// preflight. Lost sibling evidence must still stop an otherwise valid tree.
static void check_late_refusal(const char *base, const char *leaf, enum TrashAuthority authority) {
    char path[PATH_MAX], relative[PATH_MAX];
    fixture_path(path, base);
    CHECK(snprintf(relative, sizeof relative, "%s/%s", base, leaf) < (int)sizeof relative);
    int parent = openat(home_fd, base, dir_flags);
    int fd = openat(parent, leaf, dir_flags);
    struct stat st;
    CHECK(parent >= 0 && fd >= 0 && !fstat(fd, &st));
    CHECK(devtrim_permanent_preflight(fd, (uint32_t)st.st_dev, st.st_ino, st.st_gen) == 1);
    CHECK(shred_entry(parent, path, leaf, fd, &st, authority, -1, NULL, -1, relative) == MOVE_REFUSED);
    CHECK(still_named(parent, leaf, fd, &st));
    CHECK(!close(fd) && !close(parent));
}

static void check_gradle(void) {
    CHECK(!mkdirat(home_fd, ".gradle", 0700));
    CHECK(!mkdirat(home_fd, GRADLE_CACHES, 0700));
    CHECK(!mkdirat(home_fd, ".gradle/wrapper", 0700));
    CHECK(!mkdirat(home_fd, GRADLE_DISTS, 0700));
    check_scope(".cache/gh", GRADLE_CACHE, -1, 0);
    check_scope(".gradle/wrapper", GRADLE_CACHE, -1, 0);
    check_scope(GRADLE_CACHES, GRADLE_CACHE, -1, 0);
    check_permanent_scope(GRADLE_DISTS, GRADLE_CACHE, MOVE_REFUSED);
    create_proof(GRADLE_CACHES "/modules-2", "");
    check_scope(GRADLE_CACHES, GRADLE_CACHE, -1, 0);
    CHECK(!unlinkat(home_fd, GRADLE_CACHES "/modules-2", 0));
    CHECK(!symlinkat("../wrapper", home_fd, GRADLE_CACHES "/modules-2"));
    check_scope(GRADLE_CACHES, GRADLE_CACHE, -1, 0);
    CHECK(!unlinkat(home_fd, GRADLE_CACHES "/modules-2", 0));
    CHECK(!mkdirat(home_fd, GRADLE_CACHES "/modules-2", 0700));
    CHECK(!mkdirat(home_fd, GRADLE_DISTS "/gradle-9-src", 0700));
    check_scope(GRADLE_DISTS, GRADLE_CACHE, -1, 0);
    CHECK(!symlinkat("gradle-9-src", home_fd, GRADLE_DISTS "/gradle-9-bin"));
    check_scope(GRADLE_DISTS, GRADLE_CACHE, -1, 0);
    CHECK(!unlinkat(home_fd, GRADLE_DISTS "/gradle-9-bin", 0));
    CHECK(!mkdirat(home_fd, GRADLE_DISTS "/gradle-9-bin", 0700));
    check_scope(GRADLE_CACHES, FIXED_CACHE, -1, 0);
    check_scope(GRADLE_DISTS, FIXED_CACHE, -1, 0);
    check_scope(GRADLE_CACHES, GRADLE_CACHE, -1, 1);
    check_scope(GRADLE_DISTS, GRADLE_CACHE, -1, 1);
    CHECK(!renameatx_np(home_fd, GRADLE_DISTS "/gradle-9-bin", home_fd,
                        GRADLE_DISTS "/gradle-9-all", RENAME_EXCL));
    check_scope(GRADLE_DISTS, GRADLE_CACHE, -1, 1);
    const char *markers[] = {".git", "DISK_SPACE_KEEP", ".gradle/.git", ".gradle/DISK_SPACE_KEEP",
                             ".gradle/wrapper/.git", ".gradle/wrapper/DISK_SPACE_KEEP"};
    for (size_t i = 0; i < sizeof markers / sizeof *markers; ++i) {
        create_proof(markers[i], "");
        check_scope(GRADLE_DISTS, GRADLE_CACHE, -1, 0);
        check_permanent_scope(GRADLE_DISTS, GRADLE_CACHE, MOVE_REFUSED);
        check_scope(GRADLE_CACHES, GRADLE_CACHE, -1, i < 4 ? 0 : 1);
        CHECK(!unlinkat(home_fd, markers[i], 0));
    }
    check_permanent_scope(GRADLE_CACHES, GRADLE_CACHE, MOVE_OK);
    check_permanent_scope(GRADLE_DISTS, GRADLE_CACHE, MOVE_OK);
}

static void check_package_caches(void) {
    const char *dirs[] = {
        "go", "go/pkg", "go/pkg/mod", "go/pkg/mod/cache",
        ".npm", ".npm/_npx", NPM_DEFAULT, NPM_DEFAULT "/content", ".cache/npm", NPM_ALT,
        ".npm/_npx/_cacache", ".npm/team", ".npm/team/test", ".npm/team/test/_cacache",
        ".cache/npm/dev", ".cache/npm/dev/_cacache", ".npm/.hidden", ".npm/.hidden/_cacache",
        ".npm/team.TFSTATE", ".npm/team.TFSTATE/_cacache",
        BREW_ROOT, BREW_DIR, BREW_DIR "/nested", BREW_CLONE
    };
    for (size_t i = 0; i < sizeof dirs / sizeof *dirs; ++i)
        CHECK(!mkdirat(home_fd, dirs[i], 0700));
    check_scope(".npm/_npx", NPM_STORE, -1, 0);
    check_scope(".npm/_npx/_cacache", NPM_STORE, -1, 0);
    check_scope(".npm/.hidden/_cacache", NPM_STORE, -1, 0);
    check_scope(".cache/npm/dev/_cacache", NPM_STORE, -1, 1);
    check_scope(".npm/team.TFSTATE/_cacache", NPM_STORE, -1, 0);
    check_scope(".npm/team/test/_cacache", NPM_STORE, -1, 1);
    create_proof(".npm/team/DISK_SPACE_KEEP", "");
    check_scope(".npm/team/test/_cacache", NPM_STORE, -1, 0);
    CHECK(!unlinkat(home_fd, ".npm/team/DISK_SPACE_KEEP", 0));
    check_scope("go/pkg/mod", GO_MODULES, -1, 0);
    CHECK(!mkdirat(home_fd, "go/pkg/mod/cache/download", 0700));
    check_scope("go/pkg/mod", GO_MODULES, -1, 1);
    check_scope("go/pkg", GO_MODULES, -1, 0);
    create_proof("go/pkg/DISK_SPACE_KEEP", "");
    check_scope("go/pkg/mod", GO_MODULES, -1, 0);
    CHECK(!unlinkat(home_fd, "go/pkg/DISK_SPACE_KEEP", 0));
    check_scope(NPM_DEFAULT, FIXED_CACHE, -1, 0);
    check_scope(NPM_DEFAULT, NPM_STORE, -1, 1);
    check_scope(NPM_ALT, NPM_STORE, -1, 1);
    create_proof(".git", "");
    check_scope(NPM_DEFAULT, NPM_STORE, -1, 0);
    check_scope(BREW_ROOT, BREW_CACHE, -1, 0);
    CHECK(!unlinkat(home_fd, ".git", 0));
    create_proof(".npm/.git", "");
    create_proof(".cache/npm/DISK_SPACE_KEEP", "");
    check_scope(NPM_DEFAULT, NPM_STORE, -1, 0);
    check_permanent_scope(NPM_ALT, NPM_STORE, MOVE_REFUSED);
    CHECK(!unlinkat(home_fd, ".npm/.git", 0));
    CHECK(!unlinkat(home_fd, ".cache/npm/DISK_SPACE_KEEP", 0));
    CHECK(!mkdirat(home_fd, NPM_DEFAULT "/content/_npx", 0700));
    check_scope(NPM_DEFAULT, NPM_STORE, -1, 0);
    check_permanent_scope(NPM_DEFAULT, NPM_STORE, MOVE_REFUSED);
    CHECK(!unlinkat(home_fd, NPM_DEFAULT "/content/_npx", AT_REMOVEDIR));
    CHECK(!symlinkat("../../_npx", home_fd, NPM_DEFAULT "/content/link"));
    check_scope(NPM_DEFAULT, NPM_STORE, -1, 0);
    CHECK(!unlinkat(home_fd, NPM_DEFAULT "/content/link", 0));
    create_proof(NPM_DEFAULT "/content/.git", "");
    check_scope(NPM_DEFAULT, NPM_STORE, -1, 0);
    CHECK(!unlinkat(home_fd, NPM_DEFAULT "/content/.git", 0));
    create_proof(NPM_DEFAULT "/content/HEAD", "");
    CHECK(!mkdirat(home_fd, NPM_DEFAULT "/content/refs", 0700));
    CHECK(!mkdirat(home_fd, NPM_DEFAULT "/content/objects", 0700));
    check_scope(NPM_DEFAULT, NPM_STORE, -1, 0);
    check_permanent_scope(NPM_DEFAULT, NPM_STORE, MOVE_REFUSED);
    CHECK(!unlinkat(home_fd, NPM_DEFAULT "/content/HEAD", 0));
    check_permanent_scope(NPM_DEFAULT, NPM_STORE, MOVE_OK);
    check_permanent_scope(NPM_ALT, NPM_STORE, MOVE_OK);
    CHECK(!absent(home_fd, ".npm/_npx"));

    create_proof(BREW_FILE, "{}");
    check_scope(BREW_ROOT, FIXED_CACHE, -1, 0);
    check_scope(BREW_ROOT, BREW_CACHE, -1, 1);
    CHECK(!symlinkat("downloads/archive", home_fd, BREW_ROOT "/bottle"));
    check_scope(BREW_ROOT, BREW_CACHE, -1, 1);
    check_permanent_scope(BREW_ROOT, BREW_CACHE, MOVE_REFUSED);
    CHECK(!unlinkat(home_fd, BREW_ROOT "/bottle", 0));
    CHECK(!symlinkat("../archive", home_fd, BREW_ROOT "/bottle"));
    check_scope(BREW_ROOT, BREW_CACHE, -1, 0);
    CHECK(!unlinkat(home_fd, BREW_ROOT "/bottle", 0));
    check_scope(BREW_DIR, BREW_ENTRY, -1, 0);
    check_permanent_scope(BREW_FILE, BREW_ENTRY, MOVE_REFUSED);
    CHECK(!symlinkat("../downloads", home_fd, BREW_CLONE "/.git"));
    check_scope(BREW_DIR, BREW_ENTRY, -1, 0);
    CHECK(!unlinkat(home_fd, BREW_CLONE "/.git", 0));
    CHECK(!mkdirat(home_fd, BREW_CLONE "/.git", 0700));
    check_scope(BREW_ROOT, BREW_CACHE, -1, 0);
    check_permanent_scope(BREW_ROOT, BREW_CACHE, MOVE_REFUSED);
    CHECK(!symlinkat("downloads", home_fd, BREW_ROOT "/alias"));
    int redirect = openat(home_fd, BREW_DIR, dir_flags);
    struct stat st;
    CHECK(redirect >= 0 && !fstat(redirect, &st));
    char alias[PATH_MAX];
    fixture_path(alias, BREW_ROOT "/alias");
    int64_t secs = -1, nanos = -1;
    calls = 0;
    CHECK(move_in_home(redirect, test_home, alias, (uint32_t)st.st_dev, st.st_ino, st.st_gen,
                       BREW_ENTRY, -1, 0, &secs, &nanos, TO_TRASH, count_dispatch) == MOVE_REFUSED);
    CHECK(!calls && !close(redirect));
    check_scope(BREW_CLONE, BREW_ENTRY, -1, 0);
    check_scope(BREW_DIR "/nested", BREW_ENTRY, -1, 0);
    check_scope(BREW_DIR, BREW_CACHE, -1, 0);
    check_scope(BREW_DIR, BREW_ENTRY, -1, 1);
    check_scope(BREW_FILE, BREW_ENTRY, -1, 1);
    CHECK(!linkat(home_fd, BREW_FILE, home_fd, BREW_ROOT "/second", 0));
    check_scope(BREW_FILE, BREW_ENTRY, -1, 0);
    CHECK(!unlinkat(home_fd, BREW_ROOT "/second", 0));
    const char *guards[] = {"Library/Caches/.git", BREW_ROOT "/DISK_SPACE_KEEP", BREW_DIR "/nested/DISK_SPACE_KEEP"};
    for (size_t i = 0; i < sizeof guards / sizeof *guards; ++i) {
        create_proof(guards[i], "");
        check_scope(BREW_DIR, BREW_ENTRY, -1, 0);
        check_permanent_scope(BREW_DIR, BREW_ENTRY, MOVE_REFUSED);
        CHECK(!unlinkat(home_fd, guards[i], 0));
    }
    check_permanent_scope(BREW_FILE, BREW_ENTRY, MOVE_OK);
    check_permanent_scope(BREW_DIR, BREW_ENTRY, MOVE_OK);
    CHECK(!absent(home_fd, BREW_CLONE "/.git"));
    CHECK(!unlinkat(home_fd, BREW_ROOT "/alias", 0));
    CHECK(!unlinkat(home_fd, BREW_CLONE "/.git", AT_REMOVEDIR));
    check_permanent_scope(BREW_ROOT, BREW_CACHE, MOVE_OK);
}

static void check_trash_only_scopes(void) {
    for (size_t i = 0; i < sizeof trash_only_dirs / sizeof *trash_only_dirs; ++i)
        CHECK(!mkdirat(home_fd, trash_only_dirs[i], 0700));
    const char *day = ".codex/sessions/2025/01/11";
    const char *transcript = ".codex/sessions/2025/01/11/rollout.jsonl";
    const char *shell = ".codex/shell_snapshots/fixture.sh";
    create_proof(transcript, "sample");
    create_proof(shell, "text");
    check_scope(day, SESSION_DAY, -1, 0);
    check_scope(shell, HISTORY_FILE, -1, 0);
    const struct timespec old[2] = {{1, 0}, {1, 0}};
    CHECK(!utimensat(home_fd, transcript, old, AT_SYMLINK_NOFOLLOW));
    CHECK(!utimensat(home_fd, shell, old, AT_SYMLINK_NOFOLLOW));
    check_scope(day, SESSION_DAY, -1, 1);
    check_scope(shell, HISTORY_FILE, -1, 1);
    CHECK(!utimensat(home_fd, transcript, NULL, AT_SYMLINK_NOFOLLOW));
    check_scope(day, SESSION_DAY, -1, 0);
    check_scope(".claude/cache", AGENT_CACHE, -1, 1);
    CHECK(non_project_shape(AGENT_CACHE, ".codex-work/cache", 1));
    CHECK(!non_project_shape(AGENT_CACHE, ".codex-work/cache", 0));
    CHECK(!non_project_shape(AGENT_CACHE, "checkout/cache", 1));
    CHECK(!non_project_shape(HISTORY_FILE, ".claude/projects/old.jsonl", 1));
    CHECK(!non_project_shape(HISTORY_FILE, ".codex/shell_snapshots/session.sh", 0));
    CHECK(!non_project_shape(HISTORY_FILE, ".codex/archived_sessions/archive/nested.jsonl", 1));
    CHECK(!non_project_shape(SESSION_DAY, ".codex/sessions/2025/01/20", 0));
    CHECK(!non_project_shape(SESSION_DAY, ".codex/sessions/2025/01", 1));
    CHECK(!non_project_shape(SESSION_DAY, ".codex/sessions/2025/01/..", 1));
    check_scope(".claude/cache", FIXED_CACHE, -1, 0);
    check_scope(".claude/projects", AGENT_CACHE, -1, 0);
    create_proof(".claude/cache/DISK_SPACE_KEEP", "paused");
    check_scope(".claude/cache", AGENT_CACHE, -1, 0);

    check_scope(XCODE "/iOS DeviceSupport/18.1", XCODE_DIRECTORY, -1, 1);
    check_scope(XCODE "/Archives/Example", XCODE_DIRECTORY, -1, 0);
    check_scope(BUILD_ROOT, XCODE_DIRECTORY, -1, 1);
    check_scope(BUILD_ROOT "/Build", XCODE_DIRECTORY, -1, 0);
    check_permanent_scope(BUILD_ROOT "/Build", XCODE_DIRECTORY, MOVE_REFUSED);
    check_late_refusal(BUILD_ROOT, "Build", XCODE_DIRECTORY);
    CHECK(!mkdirat(home_fd, BUILD_ROOT "/SourcePackages", 0700));
    CHECK(!mkdirat(home_fd, BUILD_ROOT "/SourcePackages/checkouts", 0700));
    check_scope(BUILD_ROOT "/Build", XCODE_DIRECTORY, -1, 0);
    CHECK(!mkdirat(home_fd, BUILD_ROOT "/SourcePackages/checkouts/example", 0700));
    check_scope(BUILD_ROOT, XCODE_DIRECTORY, -1, 0);
    check_scope(BUILD_ROOT "/SourcePackages", XCODE_DIRECTORY, -1, 0);
    check_scope(BUILD_ROOT "/Build", XCODE_DIRECTORY, -1, 1);
    check_permanent_scope(BUILD_ROOT, XCODE_DIRECTORY, MOVE_REFUSED);
    check_permanent_scope(XCODE "/Archives/Example", XCODE_DIRECTORY, MOVE_REFUSED);
    check_permanent_scope(BUILD_ROOT "/Build", XCODE_DIRECTORY, MOVE_OK);
    CHECK(!absent(home_fd, BUILD_ROOT "/SourcePackages/checkouts/example"));

    create_proof("Downloads/tool.dmg", "fixture");
    create_proof("Downloads/review.txt", "keep");
    check_scope("Downloads/tool.dmg", INSTALLER, -1, 1);
    check_scope("Downloads/folder.pkg", INSTALLER, -1, 0);
    check_scope("Downloads/review.txt", INSTALLER, -1, 0);
    CHECK(!linkat(home_fd, "Downloads/tool.dmg", home_fd, "Downloads/link.dmg", 0));
    check_scope("Downloads/tool.dmg", INSTALLER, -1, 0);
    check_permanent_scope("Downloads/folder.pkg", INSTALLER, MOVE_REFUSED);
    check_permanent_scope("Downloads/tool.dmg", INSTALLER, MOVE_REFUSED);
    CHECK(!unlinkat(home_fd, "Downloads/link.dmg", 0));
    check_permanent_scope("Downloads/tool.dmg", INSTALLER, MOVE_OK);
}

static int release_dispatch(const char *path, char receipt[PATH_MAX], const struct stat *expected) {
    struct stat named;
    CHECK(++calls == 1 && !lstat(path, &named) && unchanged(expected, &named));
    int other = openat(home_fd, CODEX_STANDALONE "/install.lock", O_RDWR | O_NOFOLLOW | O_CLOEXEC);
    CHECK(other >= 0 && flock(other, LOCK_EX | LOCK_NB) == -1 && errno == EWOULDBLOCK);
    CHECK(!close(other));
    CHECK(!renameatx_np(home_fd, CODEX_REVIEWED, home_fd, CODEX_RECEIVED, RENAME_EXCL));
    fixture_path(receipt, CODEX_RECEIVED);
    return MOVE_OK;
}

static void check_codex_release(void) {
    CHECK(codex_release_name("1.2.3-alpha.1.2-x86_64-apple-darwin"));
    CHECK(!codex_release_name("1-user-data-aarch64-apple-darwin"));
    CHECK(!codex_release_name("1.2.03-aarch64-apple-darwin"));
    CHECK(!codex_release_name("1.2.3-beta.2.1-aarch64-apple-darwin"));
    CHECK(!codex_release_name("18446744073709551616.2.3-aarch64-apple-darwin"));
    create_proof(CODEX_STANDALONE "/install.lock", "");
    create_proof(CODEX_STANDALONE "/other.lock", "");
    create_proof(CODEX_ACTIVE "/codex-package.json", "{}");
    create_proof(CODEX_REVIEWED "/codex-package.json", "{}");
    create_proof(CODEX_REVIEWED "/bin/codex", "fixture");
    CHECK(!symlinkat("releases/" CODEX_ACTIVE_RELEASE, home_fd, CODEX_STANDALONE "/current"));
    int lock = openat(home_fd, CODEX_STANDALONE "/install.lock", O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    int wrong = openat(home_fd, CODEX_STANDALONE "/other.lock", O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    CHECK(lock >= 0 && wrong >= 0 && !flock(lock, LOCK_SH | LOCK_NB));
    check_scope(CODEX_REVIEWED, CODEX_RELEASE, -1, 0);
    CHECK(!flock(wrong, LOCK_SH | LOCK_NB));
    check_scope(CODEX_REVIEWED, CODEX_RELEASE, wrong, 0);
    CHECK(!close(wrong));
    CHECK(!mkdirat(home_fd, CODEX_STANDALONE "/install.lock.d", 0700));
    check_scope(CODEX_REVIEWED, CODEX_RELEASE, lock, 0);
    CHECK(!unlinkat(home_fd, CODEX_STANDALONE "/install.lock.d", AT_REMOVEDIR));
    CHECK(!unlinkat(home_fd, CODEX_STANDALONE "/current", 0));
    CHECK(!symlinkat("releases/" CODEX_OLD_RELEASE, home_fd, CODEX_STANDALONE "/current"));
    check_scope(CODEX_REVIEWED, CODEX_RELEASE, lock, 0);
    CHECK(!unlinkat(home_fd, CODEX_STANDALONE "/current", 0));
    CHECK(!symlinkat("releases/" CODEX_ACTIVE_RELEASE, home_fd, CODEX_STANDALONE "/current"));

    // Permanent refusal must hold even before the permitted launcher link exists.
    check_scope(CODEX_REVIEWED, CODEX_RELEASE, lock, 1);
    CHECK(!symlinkat("bin/codex", home_fd, CODEX_REVIEWED "/unexpected"));
    check_scope(CODEX_REVIEWED, CODEX_RELEASE, lock, 0);
    CHECK(!unlinkat(home_fd, CODEX_REVIEWED "/unexpected", 0));
    CHECK(!mkdirat(home_fd, CODEX_REVIEWED "/nested", 0700));
    CHECK(!symlinkat("bin/codex", home_fd, CODEX_REVIEWED "/nested/codex"));
    check_scope(CODEX_REVIEWED, CODEX_RELEASE, lock, 0);
    CHECK(!unlinkat(home_fd, CODEX_REVIEWED "/nested/codex", 0));
    CHECK(!unlinkat(home_fd, CODEX_REVIEWED "/nested", AT_REMOVEDIR));
    CHECK(!symlinkat("codex-package.json", home_fd, CODEX_REVIEWED "/codex"));
    check_scope(CODEX_REVIEWED, CODEX_RELEASE, lock, 0);
    CHECK(!unlinkat(home_fd, CODEX_REVIEWED "/codex", 0));
    CHECK(!symlinkat("bin/codex", home_fd, CODEX_REVIEWED "/codex"));

    char path[PATH_MAX];
    fixture_path(path, CODEX_REVIEWED);
    int fd = openat(home_fd, CODEX_REVIEWED, dir_flags);
    struct stat plan, moved;
    CHECK(fd >= 0 && !fstat(fd, &plan));
    int64_t secs = -1, nanos = -1;
    calls = 0;
    CHECK(move_in_home(fd, test_home, path, (uint32_t)plan.st_dev, plan.st_ino, plan.st_gen,
                       CODEX_RELEASE, lock, 0, &secs, &nanos, TO_TRASH, release_dispatch) == MOVE_OK);
    CHECK(calls == 1 && absent(home_fd, CODEX_REVIEWED) && !fstatat(home_fd, CODEX_RECEIVED, &moved, AT_SYMLINK_NOFOLLOW));
    CHECK(same_item(&plan, &moved) && secs == moved.st_ctimespec.tv_sec && nanos == moved.st_ctimespec.tv_nsec);
    CHECK(!close(fd) && !close(lock));
}

static void check_toolchains(void) {
    CHECK(!non_project_shape(TOOLCHAIN, CHAINS "/Swift-Latest.xctoolchain", 1));
    CHECK(!non_project_shape(TOOLCHAIN, CHAINS "/caf\xc3\xa9.xctoolchain", 1));
    CHECK(!non_project_shape(TOOLCHAIN, CHAINS "/old.XCTOOLCHAIN", 1));
    CHECK(!non_project_shape(TOOLCHAIN, "Downloads/old.xctoolchain", 1));
    check_scope(OLD_CHAIN, TOOLCHAIN, -1, 0);
    CHECK(!symlinkat("./new.xctoolchain", home_fd, LATEST_CHAIN));
    check_scope(OLD_CHAIN, TOOLCHAIN, -1, 1);
    check_scope(NEW_CHAIN, TOOLCHAIN, -1, 0);
    check_permanent_scope(NEW_CHAIN, TOOLCHAIN, MOVE_REFUSED);
    check_scope(CHAINS "/.hidden.xctoolchain", TOOLCHAIN, -1, 0);
    check_scope(OLD_CHAIN "/nested.xctoolchain", TOOLCHAIN, -1, 0);
    check_scope(OLD_CHAIN, FIXED_CACHE, -1, 0);
    char absolute[PATH_MAX];
    fixture_path(absolute, OLD_CHAIN);
    CHECK(!symlinkat(absolute, home_fd, CHAIN_ALIAS));
    check_scope(OLD_CHAIN, TOOLCHAIN, -1, 0);
    check_permanent_scope(OLD_CHAIN, TOOLCHAIN, MOVE_REFUSED);
    check_late_refusal(CHAINS, "old.xctoolchain", TOOLCHAIN);
    CHECK(!unlinkat(home_fd, CHAIN_ALIAS, 0));
    CHECK(!unlinkat(home_fd, LATEST_CHAIN, 0));
    CHECK(!symlinkat("alias", home_fd, LATEST_CHAIN));
    check_scope(OLD_CHAIN, TOOLCHAIN, -1, 0);
    CHECK(!symlinkat("../Xcode", home_fd, CHAIN_ALIAS));
    check_scope(OLD_CHAIN, TOOLCHAIN, -1, 0);
    CHECK(!unlinkat(home_fd, CHAIN_ALIAS, 0));
    fixture_path(absolute, NEW_CHAIN);
    CHECK(!symlinkat(absolute, home_fd, CHAIN_ALIAS));
    check_scope(OLD_CHAIN, TOOLCHAIN, -1, 1);
    check_scope(NEW_CHAIN, TOOLCHAIN, -1, 0);
    create_proof(OLD_CHAIN "/DISK_SPACE_KEEP", "paused");
    check_scope(OLD_CHAIN, TOOLCHAIN, -1, 0);
    check_permanent_scope(OLD_CHAIN, TOOLCHAIN, MOVE_REFUSED);
    CHECK(!unlinkat(home_fd, OLD_CHAIN "/DISK_SPACE_KEEP", 0));
    // Replacing a link with another pointing to the same destination
    // must restore the bundle before a destructive pass starts.
    int parent = openat(home_fd, CHAINS, dir_flags);
    int old = openat(parent, "old.xctoolchain", dir_flags);
    CHECK(parent >= 0 && old >= 0 && !symlinkat(absolute, old, "external"));
    struct stat bundle, replaced, after;
    CHECK(!linkat(old, "external", old, "pending", 0));
    CHECK(!fstatat(old, "external", &after, AT_SYMLINK_NOFOLLOW) && S_ISLNK(after.st_mode) && after.st_nlink == 2);
    check_permanent_scope(OLD_CHAIN, TOOLCHAIN, MOVE_REFUSED);
    CHECK(!unlinkat(old, "pending", 0));
    struct ShredNode *tree = NULL;
    CHECK(!fstat(old, &bundle) && permanent_snapshot(old, NULL, &bundle, &tree, OUTPUT_TREE));
    CHECK(!symlinkat(absolute, old, "pending") && !renameat(old, "pending", old, "external"));
    CHECK(!fstatat(old, "external", &replaced, AT_SYMLINK_NOFOLLOW) && !fstat(old, &bundle));
    fixture_path(absolute, CHAINS);
    CHECK(quarantine_entry(parent, absolute, "old.xctoolchain", old, &bundle, tree) == MOVE_REFUSED);
    free_tree(tree);
    CHECK(still_named(parent, "old.xctoolchain", old, &bundle));
    CHECK(!fstatat(old, "external", &after, AT_SYMLINK_NOFOLLOW) && unchanged(&replaced, &after));
    CHECK(!close(old) && !close(parent));
    check_permanent_scope(OLD_CHAIN, TOOLCHAIN, MOVE_OK);
    CHECK(!absent(home_fd, NEW_CHAIN));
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
                        0, &secs, &nanos, PERMANENT, NULL);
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
    CHECK(snapshot_tree(target_fd, &root, &tree, 0, &remaining, STRICT_MARKERS, NULL));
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
    check_uv();
    check_gradle();
    check_scopes();
    check_package_caches();
    check_trash_only_scopes();
    check_codex_release();
    check_toolchains();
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
