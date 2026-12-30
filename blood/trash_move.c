// The caller pins a reviewed directory through its journal attempt, this
// operation and the journal result. Never retry a lost or unverified result.
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif
#include <stdint.h>

enum { MOVE_OK, MOVE_REFUSED, MOVE_UNSUPPORTED, MOVE_UNKNOWN, MOVE_FAILED };

#ifdef __APPLE__
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <objc/message.h>
#include <objc/runtime.h>
#include <pwd.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <unistd.h>

extern int32_t devtrim_config_acl(int32_t fd);
extern int32_t devtrim_check_ownership(int32_t fd);

// Deliberately narrower than the inventory. No dynamic, project, pnpm or
// lock-dependent location can cross this boundary, even with a valid fd.
static int fixed_cache(const char *relative) {
    static const char *const allowed[] = {
        ".cache/huggingface/hub", ".cache/node/corepack", ".bun/install/cache",
        ".cache/gh", ".cargo/registry/cache", ".cargo/registry/src",
        "Library/Caches/pypoetry/cache/repositories", "Library/Caches/pypoetry/artifacts",
        "Library/Caches/ms-playwright", "Library/Caches/com.microsoft.VSCode.ShipIt",
        "Library/Caches/com.microsoft.VSCode", "Library/Caches/org.swift.swiftpm",
        "Library/Caches/pip", "Library/Caches/go-build", "Library/Caches/CocoaPods",
        "Library/Caches/typescript", "Library/Caches/mise", "Library/Caches/Yarn"
    };
    for (size_t i = 0; i < sizeof allowed / sizeof *allowed; ++i)
        if (!strcmp(relative, allowed[i])) return 1;
    return 0;
}

static int same_item(const struct stat *a, const struct stat *b) {
    return S_ISDIR(b->st_mode) && a->st_dev == b->st_dev && a->st_ino == b->st_ino &&
           a->st_gen == b->st_gen && a->st_uid == b->st_uid &&
           a->st_birthtimespec.tv_sec == b->st_birthtimespec.tv_sec &&
           a->st_birthtimespec.tv_nsec == b->st_birthtimespec.tv_nsec;
}

static int unchanged(const struct stat *a, const struct stat *b) {
    return same_item(a, b) && a->st_ctimespec.tv_sec == b->st_ctimespec.tv_sec &&
           a->st_ctimespec.tv_nsec == b->st_ctimespec.tv_nsec;
}

static int at_path(int fd, const char *expected) {
    char actual[PATH_MAX];
    return fcntl(fd, F_GETPATH, actual) == 0 && !strcmp(actual, expected);
}

// Only ancestors strictly above the home may be root-owned or sticky.
static int checked_dir(int fd, int above_home, struct stat *st) {
    struct statfs fs;
    struct stat before;
    if (fstat(fd, &before) || !S_ISDIR(before.st_mode) || fstatfs(fd, &fs) ||
        !(fs.f_flags & MNT_LOCAL) || strcmp(fs.f_fstypename, "apfs") ||
        devtrim_check_ownership(fd) || devtrim_config_acl(fd) ||
        fstat(fd, st) || !unchanged(&before, st)) return 0;
    if (st->st_uid != geteuid() && !(above_home && !st->st_uid)) return 0;
    return !(st->st_mode & 0022) || (above_home && (st->st_mode & S_ISVTX));
}

static const int dir_flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK;

// Recheck each name in its pinned parent after examining the opened fd.
// The sealed system root and /Users may be different APFS volumes. From
// /Users down, including the Trash, every component must be on one device.
static int walk_dirs(int start, const char *relative, dev_t device, int to_home) {
    int dir = start;
    while (dir >= 0) {
        const char *slash = strchr(relative, '/');
        size_t n = slash ? (size_t)(slash - relative) : strlen(relative);
        if (!n || n > NAME_MAX || (n == 1 && *relative == '.') ||
            (n == 2 && !memcmp(relative, "..", 2))) break;
        char name[NAME_MAX + 1];
        memcpy(name, relative, n);
        name[n] = '\0';
        int next = openat(dir, name, dir_flags);
        if (next < 0) break;
        int above_home = to_home && slash;
        struct stat st, named;
        if (!checked_dir(next, above_home, &st) || st.st_dev != device ||
            fstatat(dir, name, &named, AT_SYMLINK_NOFOLLOW) || !unchanged(&st, &named)) {
            close(next);
            break;
        }
        close(dir);
        dir = next;
        if (!slash) return dir;
        relative = slash + 1;
    }
    if (dir >= 0) close(dir);
    return -1;
}

static id send_id(id object, const char *selector) {
    return ((id (*)(id, SEL))objc_msgSend)(object, sel_registerName(selector));
}

// A directory URL can include a trailing slash. Do not canonicalize any
// other spelling, or trust Foundation to move a differently spelled path.
static int url_path(id url, char path[PATH_MAX]) {
    const char *value = ((const char *(*)(id, SEL))objc_msgSend)(
        url, sel_registerName("fileSystemRepresentation"));
    if (!value || *value != '/') return 0;
    size_t n = strlen(value);
    if (value[n - 1] == '/') --n;
    if (!n || n >= PATH_MAX) return 0;
    memcpy(path, value, n);
    path[n] = '\0';
    return 1;
}

static int foundation_move(const char *path, char receipt[PATH_MAX], const struct stat *expected) {
    id pool = send_id((id)objc_getClass("NSAutoreleasePool"), "new");
    if (!pool) return MOVE_REFUSED;
    int result = MOVE_REFUSED;
    id manager = send_id((id)objc_getClass("NSFileManager"), "defaultManager");
    id url = ((id (*)(id, SEL, const char *, BOOL, id))objc_msgSend)(
        (id)objc_getClass("NSURL"), sel_registerName("fileURLWithFileSystemRepresentation:isDirectory:relativeToURL:"),
        path, YES, nil);
    char source[PATH_MAX], foundation_home[PATH_MAX];
    struct stat named;
    SEL trash = sel_registerName("trashItemAtURL:resultingItemURL:error:");
    // The account database and Foundation must agree on the home. A sandbox
    // or redirected Foundation home would invalidate our .Trash preflight.
    const char *end = strchr(path + sizeof "/Users/" - 1, '/');
    if (manager && end && url_path(send_id(manager, "homeDirectoryForCurrentUser"), foundation_home) &&
        strlen(foundation_home) == (size_t)(end - path) && !memcmp(foundation_home, path, (size_t)(end - path)) &&
        url && url_path(url, source) && !strcmp(source, path) &&
        !lstat(path, &named) && unchanged(expected, &named)) {
        id moved = nil;
        BOOL success = ((BOOL (*)(id, SEL, id, id *, id *))objc_msgSend)(
            manager, trash, url, &moved, NULL);
        if (!success) result = MOVE_FAILED;
        else result = moved && url_path(moved, receipt) ? MOVE_OK : MOVE_UNKNOWN;
    }
    ((void (*)(id, SEL))objc_msgSend)(pool, sel_registerName("drain"));
    return result;
}

typedef int (*TrashDispatch)(const char *, char *, const struct stat *);

static int move_in_home(int fd, const char *home, const char *path, uint64_t dev, uint64_t ino,
                        uint32_t generation, int64_t *changed_secs, int64_t *changed_nanos,
                        TrashDispatch dispatch) {
    if (!home || !path || !changed_secs || !changed_nanos || *home != '/' ||
        strlen(path) >= PATH_MAX) return MOVE_REFUSED;
    size_t n = strlen(home);
    if (n <= 1 || n + sizeof "/.Trash" > PATH_MAX || strncmp(path, home, n) ||
        path[n] != '/' || !fixed_cache(path + n + 1)) return MOVE_REFUSED;
    struct stat expected, st, named;
    if (!checked_dir(fd, 0, &expected) || (uint32_t)expected.st_dev != dev ||
        expected.st_ino != ino || expected.st_gen != generation) return MOVE_REFUSED;

    int result = MOVE_REFUSED;
    int root = open("/", dir_flags);
    if (root < 0) return result;
    if (!checked_dir(root, 1, &st)) { close(root); return result; }
    int user = walk_dirs(root, home + 1, expected.st_dev, 1);
    if (user < 0) return result;
    char trash_path[PATH_MAX];
    memcpy(trash_path, home, n);
    memcpy(trash_path + n, "/.Trash", sizeof "/.Trash");
    int trash = walk_dirs(fcntl(user, F_DUPFD_CLOEXEC, 0), ".Trash", expected.st_dev, 0);
    char parent_path[PATH_MAX];
    const char *leaf = strrchr(path, '/') + 1;
    size_t parent_len = (size_t)(leaf - path - 1);
    memcpy(parent_path, path, parent_len);
    parent_path[parent_len] = '\0';
    int parent = walk_dirs(user, parent_path + n + 1, expected.st_dev, 0);
    if (trash < 0 || parent < 0 || fstat(trash, &st) || (st.st_mode & 0777) != 0700 ||
        !at_path(trash, trash_path) || !at_path(parent, parent_path) || !at_path(fd, path) ||
        fstatat(parent, leaf, &named, AT_SYMLINK_NOFOLLOW) || !unchanged(&expected, &named)) goto done;

    // NSFileManager resolves the path again. A same-account process can race
    // that lookup. Only accept a receipt matching the held object in .Trash.
    char receipt[PATH_MAX] = {0};
    int status = dispatch(path, receipt, &expected);
    if (status == MOVE_REFUSED) goto done;
    result = MOVE_UNKNOWN;
    if (status == MOVE_FAILED) {
        if (at_path(fd, path) && at_path(parent, parent_path) &&
            !fstatat(parent, leaf, &named, AT_SYMLINK_NOFOLLOW) &&
            !fstat(fd, &st) && unchanged(&expected, &st) && unchanged(&expected, &named))
            result = MOVE_REFUSED;
        goto done;
    }
    size_t prefix = strlen(trash_path);
    if (status != MOVE_OK || !memchr(receipt, '\0', sizeof receipt) ||
        strncmp(receipt, trash_path, prefix) || receipt[prefix] != '/' ||
        !receipt[prefix + 1] || strchr(receipt + prefix + 1, '/') ||
        fstatat(parent, leaf, &named, AT_SYMLINK_NOFOLLOW) == 0 || errno != ENOENT ||
        !at_path(trash, trash_path) || !at_path(fd, receipt) ||
        fstatat(trash, receipt + prefix + 1, &named, AT_SYMLINK_NOFOLLOW) ||
        fstat(fd, &st) || !same_item(&expected, &st) || !unchanged(&st, &named)) goto done;
    *changed_secs = st.st_ctimespec.tv_sec;
    *changed_nanos = st.st_ctimespec.tv_nsec;
    result = MOVE_OK;
done:
    if (parent >= 0) close(parent);
    if (trash >= 0) close(trash);
    return result;
}
#endif

int32_t devtrim_trash_move(int32_t fd, const char *home, const char *path, uint64_t dev,
                           uint64_t ino, uint32_t generation, int64_t *changed_secs,
                           int64_t *changed_nanos) {
#ifdef __APPLE__
    // Do not let an environment override turn a different tree into HOME.
    struct passwd account, *found = NULL;
    char buffer[16384];
    uid_t uid = getuid();
    if (!uid || uid != geteuid() || !home || strncmp(home, "/Users/", 7) ||
        !home[7] || strchr(home + 7, '/') ||
        getpwuid_r(uid, &account, buffer, sizeof buffer, &found) || !found ||
        !found->pw_dir || strcmp(found->pw_dir, home)) return MOVE_REFUSED;
    return move_in_home(fd, home, path, dev, ino, generation, changed_secs, changed_nanos,
                        foundation_move);
#else
    (void)fd; (void)home; (void)path; (void)dev; (void)ino; (void)generation;
    (void)changed_secs; (void)changed_nanos;
    return MOVE_UNSUPPORTED;
#endif
}
