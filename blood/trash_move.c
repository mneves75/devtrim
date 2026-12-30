// The caller pins a reviewed target through its journal attempt, this
// operation and the journal result. Never retry a lost or unverified result.
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif
#include <stdint.h>

enum { MOVE_OK, MOVE_REFUSED, MOVE_UNSUPPORTED, MOVE_UNKNOWN, MOVE_FAILED };

#ifdef __APPLE__
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <objc/message.h>
#include <objc/runtime.h>
#include <pwd.h>
#include <string.h>
#include <strings.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <unistd.h>

extern int32_t devtrim_config_acl(int32_t fd);
extern int32_t devtrim_check_ownership(int32_t fd);

// These are vetoes on the reviewed, pinned item. The caller independently
// checks the digest, fresh evidence, protection, activity and journal.
enum { FIXED_CACHE, PNPM_METADATA, INSTALLER, XCODE_OUTPUT, PROJECT_OUTPUT, AGENT_CACHE };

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

static int pnpm_metadata(const char *relative) {
    static const char base[] = "Library/Caches/pnpm/";
    if (strncmp(relative, base, sizeof base - 1)) return 0;
    const char *name = relative + sizeof base - 1;
    if (*name == 'v') {
        const char *digits = name + 1;
        size_t n = strspn(digits, "0123456789");
        if (!n || digits[n] != '/') return 0;
        name = digits + n + 1;
        return !strcmp(name, "metadata") || !strcmp(name, "metadata-full") ||
               !strcmp(name, "metadata-full-filtered");
    }
    static const char *const prefixes[] = {"metadata-v", "metadata-full-v", "metadata-ff-v"};
    for (size_t i = 0; i < sizeof prefixes / sizeof *prefixes; i++) {
        size_t n = strlen(prefixes[i]);
        if (strncmp(name, prefixes[i], n)) continue;
        const char *part = name + n;
        for (;;) {
            size_t digits = strspn(part, "0123456789");
            if (!digits) return 0;
            part += digits;
            if (!*part) return 1;
            if (*part++ != '.') return 0;
        }
    }
    return 0;
}

static int installer(const char *relative) {
    const char *name = strchr(relative, '/');
    if (!name || (strncmp(relative, "Desktop/", 8) && strncmp(relative, "Downloads/", 10)) ||
        strchr(++name, '/')) return 0;
    const char *dot = strrchr(name, '.');
    return dot && dot != name && (!strcasecmp(dot, ".dmg") || !strcasecmp(dot, ".pkg") ||
        !strcasecmp(dot, ".mpkg") || !strcasecmp(dot, ".iso") || !strcasecmp(dot, ".xip"));
}

// Keep the names and corroborating files in sync with project_evidence.
// No arbitrary CACHEDIR.TAG directory can reach this sink.
struct project_rule { const char *name; const char *files[7]; };
static const struct project_rule *project_rule(const char *leaf) {
    static const struct project_rule rules[] = {
        {"node_modules", {"package.json"}}, {".next", {"package.json"}}, {".nuxt", {"package.json"}},
        {".turbo", {"package.json"}}, {".parcel-cache", {"package.json"}}, {".svelte-kit", {"package.json"}},
        {".astro", {"package.json"}}, {".expo", {"package.json"}}, {".angular", {"package.json"}},
        {"target", {"Cargo.toml"}}, {".venv", {"pyvenv.cfg"}}, {"venv", {"pyvenv.cfg"}},
        {"__pycache__", {NULL}}, {".pytest_cache", {NULL}}, {".mypy_cache", {NULL}}, {".ruff_cache", {NULL}},
        {".tox", {"tox.ini", "setup.cfg", "pyproject.toml"}}, {".nox", {"noxfile.py"}},
        {"Pods", {"Podfile"}}, {".build", {"Package.swift"}}, {".dart_tool", {"pubspec.yaml"}},
        {".gradle", {"settings.gradle", "settings.gradle.kts", "build.gradle", "build.gradle.kts"}},
        {".zig-cache", {"build.zig"}}, {"zig-out", {"build.zig"}}, {".cxx", {"build.gradle", "build.gradle.kts"}},
        {".terragrunt-cache", {"terragrunt.hcl"}},
        {".output", {"nuxt.config.ts", "nuxt.config.js", "nuxt.config.mjs", "nuxt.config.mts", "nuxt.config.cjs", "nuxt.config.cts"}}
    };
    for (size_t i = 0; i < sizeof rules / sizeof *rules; i++)
        if (!strcmp(leaf, rules[i].name)) return &rules[i];
    return NULL;
}

// Limit variable directory components to printable ASCII. This also
// excludes full-casefold aliases of SourcePackages and node_modules.
static int safe_component(const char *name, size_t n) {
    if (!n || n > NAME_MAX || (n == 1 && *name == '.') ||
        (n == 2 && !memcmp(name, "..", 2))) return 0;
    for (size_t i = 0; i < n; i++)
        if ((unsigned char)name[i] < 32 || (unsigned char)name[i] >= 127) return 0;
    static const char *const denied[] = {".git", ".Trash", "SourcePackages", "Archives",
                                        "DISK_SPACE_KEEP", "node_modules"};
    for (size_t i = 0; i < sizeof denied / sizeof *denied; i++)
        if (n == strlen(denied[i]) && !strncasecmp(name, denied[i], n)) return 0;
    return 1;
}

static int project_output(const char *relative) {
    if (*relative == '.' || !strncasecmp(relative, "Library/", 8) || !strchr(relative, '/')) return 0;
    const char *slash;
    while ((slash = strchr(relative, '/'))) {
        if (!safe_component(relative, (size_t)(slash - relative))) return 0;
        relative = slash + 1;
    }
    return project_rule(relative) != NULL;
}

// 1 = whole support tree, 2 = one child of a SwiftPM build folder.
static int xcode_output(const char *relative) {
    static const char base[] = "Library/Developer/Xcode/";
    if (strncmp(relative, base, sizeof base - 1)) return 0;
    const char *group = relative + sizeof base - 1;
    int derived = !strncmp(group, "DerivedData/", 12);
    if (!derived && strncmp(group, "iOS DeviceSupport/", 18) &&
        strncmp(group, "watchOS DeviceSupport/", 22) && strncmp(group, "tvOS DeviceSupport/", 19) &&
        strncmp(group, "visionOS DeviceSupport/", 23)) return 0;
    const char *folder = strchr(group, '/') + 1;
    const char *slash = strchr(folder, '/');
    if (!slash) return safe_component(folder, strlen(folder));
    if (!derived || !safe_component(folder, (size_t)(slash - folder)) ||
        strchr(slash + 1, '/') || !safe_component(slash + 1, strlen(slash + 1))) return 0;
    return 2;
}

static int allowed_shape(int32_t kind, const char *relative) {
    switch (kind) {
        case FIXED_CACHE: return fixed_cache(relative);
        case PNPM_METADATA: return pnpm_metadata(relative);
        case INSTALLER: return installer(relative);
        case XCODE_OUTPUT: return xcode_output(relative);
        case PROJECT_OUTPUT: return project_output(relative);
        case AGENT_CACHE:
            return !strcmp(relative, ".claude/cache") || !strcmp(relative, ".codex/cache") ||
                   !strcmp(relative, ".pi/web-search-cache") || !strcmp(relative, ".cache/opencode");
        default: return 0;
    }
}

static int same_item(const struct stat *a, const struct stat *b) {
    int shape = S_ISDIR(a->st_mode) ? S_ISDIR(b->st_mode) :
        S_ISREG(a->st_mode) && S_ISREG(b->st_mode) && a->st_nlink == 1 && b->st_nlink == 1;
    return shape && a->st_dev == b->st_dev && a->st_ino == b->st_ino &&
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
static int checked_item(int fd, int above_home, int file, struct stat *st) {
    struct statfs fs;
    struct stat before;
    if (fstat(fd, &before) || (file ? !S_ISREG(before.st_mode) : !S_ISDIR(before.st_mode)) ||
        fstatfs(fd, &fs) ||
        !(fs.f_flags & MNT_LOCAL) || strcmp(fs.f_fstypename, "apfs") ||
        devtrim_check_ownership(fd) || devtrim_config_acl(fd) ||
        fstat(fd, st) || !unchanged(&before, st)) return 0;
    if (st->st_uid != geteuid() && !(above_home && !st->st_uid)) return 0;
    return !(st->st_mode & 0022) || (above_home && (st->st_mode & S_ISVTX));
}

static const int dir_flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK;

static int absent(int dir, const char *name) {
    struct stat st;
    return fstatat(dir, name, &st, AT_SYMLINK_NOFOLLOW) < 0 && errno == ENOENT;
}

static int checked_child(int parent, const char *name, dev_t device) {
    int child = openat(parent, name, dir_flags);
    if (child < 0) return -1;
    struct stat st, named;
    if (!checked_item(child, 0, 0, &st) || st.st_dev != device ||
        fstatat(parent, name, &named, AT_SYMLINK_NOFOLLOW) || !unchanged(&st, &named)) {
        close(child);
        return -1;
    }
    return child;
}

static int project_evidence(int parent, int fd, const char *leaf, dev_t device) {
    const struct project_rule *rule = project_rule(leaf);
    if (!rule || !absent(parent, "DISK_SPACE_KEEP")) return 0;
    int git = checked_child(parent, ".git", device);
    if (git < 0) return 0;
    close(git);
    if (!rule->files[0]) return 1;
    int base = !strcmp(rule->files[0], "pyvenv.cfg") ? fd : parent;
    for (size_t i = 0; rule->files[i]; i++) {
        struct stat st;
        if (fstatat(base, rule->files[i], &st, AT_SYMLINK_NOFOLLOW)) {
            if (errno == ENOENT) continue;
            return 0;
        }
        if (S_ISREG(st.st_mode) && st.st_uid == geteuid() && st.st_dev == device &&
            st.st_nlink == 1 && !(st.st_mode & 0022)) return 1;
    }
    return 0;
}

// A split target requires a sibling checkout tree right now. A plain
// DerivedData directory cannot lend its authority to arbitrary children.
static int swiftpm_sibling(int parent, dev_t device) {
    if (!absent(parent, ".git") || !absent(parent, "DISK_SPACE_KEEP")) return 0;
    int packages = checked_child(parent, "SourcePackages", device);
    if (packages < 0) return 0;
    int checkouts = checked_child(packages, "checkouts", device);
    close(packages);
    if (checkouts < 0) return 0;
    DIR *dir = fdopendir(checkouts);
    if (!dir) { close(checkouts); return 0; }
    struct dirent *entry;
    int found = 0;
    while ((entry = readdir(dir))) {
        if (strcmp(entry->d_name, ".") && strcmp(entry->d_name, "..")) { found = 1; break; }
    }
    return closedir(dir) == 0 && found;
}

static int target_evidence(int32_t kind, int fd, int parent, const char *relative,
                           const char *leaf, dev_t device) {
    if (kind == INSTALLER) return 1;
    if (!absent(fd, ".git") || !absent(fd, "DISK_SPACE_KEEP")) return 0;
    if (kind == PROJECT_OUTPUT) return project_evidence(parent, fd, leaf, device);
    if (kind == XCODE_OUTPUT) {
        if (!absent(fd, "SourcePackages")) return 0;
        if (xcode_output(relative) == 2) return swiftpm_sibling(parent, device);
    }
    return 1;
}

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
        if (!checked_item(next, above_home, 0, &st) || st.st_dev != device ||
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
        path, S_ISDIR(expected->st_mode) ? YES : NO, nil);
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
                        int32_t kind, TrashDispatch dispatch) {
    if (!home || !path || !changed_secs || !changed_nanos || *home != '/' ||
        strlen(path) >= PATH_MAX) return MOVE_REFUSED;
    size_t n = strlen(home);
    if (n <= 1 || n + sizeof "/.Trash" > PATH_MAX || strncmp(path, home, n) ||
        path[n] != '/' || !allowed_shape(kind, path + n + 1)) return MOVE_REFUSED;
    struct stat expected, st, named;
    if (!checked_item(fd, 0, kind == INSTALLER, &expected) || (uint32_t)expected.st_dev != dev ||
        expected.st_ino != ino || expected.st_gen != generation) return MOVE_REFUSED;

    int result = MOVE_REFUSED;
    int root = open("/", dir_flags);
    if (root < 0) return result;
    if (!checked_item(root, 1, 0, &st)) { close(root); return result; }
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
        !target_evidence(kind, fd, parent, path + n + 1, leaf, expected.st_dev) ||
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
                           int64_t *changed_nanos, int32_t kind) {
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
                        kind, foundation_move);
#else
    (void)fd; (void)home; (void)path; (void)dev; (void)ino; (void)generation;
    (void)changed_secs; (void)changed_nanos; (void)kind;
    return MOVE_UNSUPPORTED;
#endif
}
