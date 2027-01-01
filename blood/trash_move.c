// The caller pins a reviewed directory through its journal attempt, this
// operation and the journal result. Never retry a lost or unverified result.
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif
#include <stdint.h>

enum { MOVE_OK, MOVE_REFUSED, MOVE_UNSUPPORTED, MOVE_UNKNOWN, MOVE_FAILED, MOVE_BUSY = 5 };
enum SnapshotPolicy { STANDARD_TREE, OUTPUT_TREE, UV_PERMANENT_TREE, UV_TRASH_TREE, PACKAGE_TREE, BREW_TRASH_TREE, CODEX_TREE };

#ifdef __APPLE__
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <objc/message.h>
#include <objc/runtime.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/file.h>
#include <time.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <unistd.h>

extern int32_t devtrim_account_home(const char *home);
extern int32_t devtrim_config_acl(int32_t fd);
extern int32_t devtrim_check_ownership(int32_t fd);

// Static caches have an independent allowlist.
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
    return ((S_ISDIR(a->st_mode) && S_ISDIR(b->st_mode)) ||
            (S_ISREG(a->st_mode) && S_ISREG(b->st_mode)) ||
            (S_ISLNK(a->st_mode) && S_ISLNK(b->st_mode))) &&
           a->st_dev == b->st_dev && a->st_ino == b->st_ino &&
           a->st_gen == b->st_gen && a->st_uid == b->st_uid &&
           a->st_birthtimespec.tv_sec == b->st_birthtimespec.tv_sec &&
           a->st_birthtimespec.tv_nsec == b->st_birthtimespec.tv_nsec;
}

static int unchanged(const struct stat *a, const struct stat *b) {
    return same_item(a, b) && a->st_mode == b->st_mode && a->st_nlink == b->st_nlink &&
           a->st_flags == b->st_flags && a->st_size == b->st_size &&
           a->st_ctimespec.tv_sec == b->st_ctimespec.tv_sec &&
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
    if (fstat(fd, &before) || (file ? (!S_ISREG(before.st_mode) || before.st_nlink != 1)
                                   : !S_ISDIR(before.st_mode)) || fstatfs(fd, &fs) ||
        !(fs.f_flags & MNT_LOCAL) || strcmp(fs.f_fstypename, "apfs") ||
        devtrim_check_ownership(fd) || devtrim_config_acl(fd) ||
        fstat(fd, st) || !unchanged(&before, st)) return 0;
    if (st->st_uid != geteuid() && !(above_home && !st->st_uid)) return 0;
    return !(st->st_mode & 0022) || (above_home && (st->st_mode & S_ISVTX));
}

static int checked_dir(int fd, int above_home, struct stat *st) {
    return checked_item(fd, above_home, 0, st);
}

static const int dir_flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK;

// These discriminants are shared with the Blood dispatcher. A descriptor
// for the reviewed checkout is mandatory only for project authorities.
enum TrashAuthority { FIXED_CACHE, PNPM_METADATA, NAMED_OUTPUT, NODE_MODULES, TAGGED_OUTPUT,
                      AGENT_CACHE = 5, XCODE_DIRECTORY = 6, UV_CACHE = 7, GRADLE_CACHE = 8, INSTALLER = 9,
                      TRASH_CHILD = 10, /* internal only, never accepted by move_in_home */
                      TOOLCHAIN = 11, NPM_STORE = 12, BREW_CACHE = 13, BREW_ENTRY = 14, GO_MODULES = 15,
                      HISTORY_FILE = 16, SESSION_DAY = 17, CODEX_RELEASE = 18 };

static int package_cache(enum TrashAuthority authority) {
    return authority == NPM_STORE || authority == BREW_CACHE || authority == BREW_ENTRY ||
           authority == GO_MODULES;
}

static int project_output(enum TrashAuthority authority) {
    return authority == NAMED_OUTPUT || authority == NODE_MODULES || authority == TAGGED_OUTPUT;
}

static int pnpm_metadata(const char *relative) {
    static const char prefix[] = "Library/Caches/pnpm/";
    if (strncmp(relative, prefix, sizeof prefix - 1)) return 0;
    const char *name = relative + sizeof prefix - 1;
    if (*name == 'v') {
        const char *part = name + 1;
        name = part + strspn(part, "0123456789");
        if (name == part || *name != '/') return 0;
        ++name;
        return !strcmp(name, "metadata") || !strcmp(name, "metadata-full") ||
               !strcmp(name, "metadata-full-filtered");
    }
    const char *const legacy[] = {"metadata-v", "metadata-full-v", "metadata-ff-v"};
    for (size_t i = 0; i < sizeof legacy / sizeof *legacy; ++i) {
        size_t len = strlen(legacy[i]);
        if (strncmp(name, legacy[i], len)) continue;
        const char *version = name + len;
        for (;;) {
            size_t digits = strspn(version, "0123456789");
            if (!digits) return 0;
            version += digits;
            if (!*version) return 1;
            if (*version++ != '.') return 0;
        }
    }
    return 0;
}

static int absent(int dir, const char *name) {
    struct stat st;
    return fstatat(dir, name, &st, AT_SYMLINK_NOFOLLOW) < 0 && errno == ENOENT;
}

static int installer(const char *relative) {
    const char *name = strchr(relative, '/');
    if (!name || (strncmp(relative, "Desktop/", 8) && strncmp(relative, "Downloads/", 10)) ||
        strchr(++name, '/')) return 0;
    const char *dot = strrchr(name, '.');
    return dot && dot != name && (!strcasecmp(dot, ".dmg") || !strcasecmp(dot, ".pkg") ||
        !strcasecmp(dot, ".mpkg") || !strcasecmp(dot, ".iso") || !strcasecmp(dot, ".xip"));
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

static int checked_child(int parent, const char *name, dev_t device) {
    int child = openat(parent, name, dir_flags);
    if (child < 0) return -1;
    struct stat st, named;
    if (!checked_dir(child, 0, &st) || st.st_dev != device ||
        fstatat(parent, name, &named, AT_SYMLINK_NOFOLLOW) || !unchanged(&st, &named)) {
        close(child);
        return -1;
    }
    return child;
}

// A split target requires a sibling checkout tree right now. A plain
// DerivedData directory cannot lend its authority to arbitrary children.
static int swiftpm_sibling(int parent, dev_t device) {
    if (!absent(parent, ".git") || !absent(parent, "DISK_SPACE_KEEP")) return 0;
    int packages = checked_child(parent, "SourcePackages", device);
    if (packages < 0) return 0;
    int checkouts = checked_child(packages, "checkouts", device);
    if (checkouts < 0) { close(packages); return 0; }
    DIR *dir = fdopendir(checkouts);
    if (!dir) { close(checkouts); close(packages); return 0; }
    int found = 0;
    for (;;) {
        errno = 0;
        struct dirent *entry = readdir(dir);
        if (!entry) { if (errno) found = 0; break; }
        if (!strcmp(entry->d_name, ".") || !strcmp(entry->d_name, "..")) continue;
        int checkout = checked_child(dirfd(dir), entry->d_name, device);
        if (checkout < 0 || close(checkout)) { found = 0; break; }
        found = 1;
    }
    struct stat held, named;
    int ok = found && !fstat(dirfd(dir), &held) &&
             !fstatat(packages, "checkouts", &named, AT_SYMLINK_NOFOLLOW) && unchanged(&held, &named) &&
             !fstat(packages, &held) &&
             !fstatat(parent, "SourcePackages", &named, AT_SYMLINK_NOFOLLOW) && unchanged(&held, &named);
    if (closedir(dir)) ok = 0;
    return !close(packages) && ok;
}

// Read the pinned target itself. A similarly named file, symlink or nested
// distribution cannot establish the Gradle layout.
static int gradle_layout(int fd, int distributions, dev_t device) {
    int listing = openat(fd, ".", dir_flags);
    if (listing < 0) return 0;
    DIR *stream = fdopendir(listing);
    if (!stream) { close(listing); return 0; }
    int found = 0;
    for (;;) {
        errno = 0;
        struct dirent *entry = readdir(stream);
        if (!entry) { if (errno) found = 0; break; }
        const char *name = entry->d_name;
        if (distributions) {
            size_t n = strlen(name);
            if (n <= strlen("gradle--bin") || strncmp(name, "gradle-", 7) ||
                (strcmp(name + n - 4, "-bin") && strcmp(name + n - 4, "-all"))) continue;
        } else if (strcmp(name, "modules-2")) continue;
        int proof = checked_child(fd, name, device);
        if (proof < 0) { found = 0; break; }
        int clean = absent(proof, ".git") && absent(proof, "DISK_SPACE_KEEP");
        if (close(proof) || !clean) { found = 0; break; }
        found = 1;
    }
    return !closedir(stream) && found;
}

// Reopen from the held HOME and bind the checked parent to the actual
// parent of the target. Repeat after the permanent snapshot, before rename.
static int gradle_evidence(int home, int parent, int fd, const char *leaf, dev_t device) {
    int distributions = !strcmp(leaf, "dists");
    if (home < 0 || (!distributions && strcmp(leaf, "caches")) ||
        !gradle_layout(fd, distributions, device)) return 0;
    int gradle = checked_child(home, ".gradle", device);
    if (gradle < 0) return 0;
    int base = distributions ? checked_child(gradle, "wrapper", device) : gradle;
    struct stat held, current;
    int ok = base >= 0 && !fstat(base, &current) && !fstat(parent, &held) && unchanged(&held, &current) &&
             absent(home, ".git") && absent(home, "DISK_SPACE_KEEP") &&
             absent(gradle, ".git") && absent(gradle, "DISK_SPACE_KEEP") &&
             absent(parent, ".git") && absent(parent, "DISK_SPACE_KEEP");
    if (distributions && base >= 0 && close(base)) ok = 0;
    return !close(gradle) && ok;
}

static const char toolchain_root[] = "Library/Developer/Toolchains/";
static const char latest_toolchain[] = "swift-latest.xctoolchain";

static int toolchain_leaf(const char *name) {
    static const char suffix[] = ".xctoolchain";
    size_t n = strlen(name);
    return n > sizeof suffix - 1 && *name != '.' && !strchr(name, '/') && safe_component(name, n) &&
           !strcmp(name + n - (sizeof suffix - 1), suffix) && strcasecmp(name, latest_toolchain);
}

// Decode one sibling at a time. Never pass a multi-component link target to
// the kernel, even when an absolute spelling appears to stay in Toolchains.
static int other_toolchain(int parent, const char *base, const char *name, const struct stat *target) {
    char link[PATH_MAX], sibling[NAME_MAX + 1];
    size_t prefix = strlen(base);
    for (unsigned depth = 0; depth <= 40; ++depth) {
        struct stat st, after;
        if (fstatat(parent, name, &st, AT_SYMLINK_NOFOLLOW) || st.st_dev != target->st_dev ||
            st.st_ino == target->st_ino) return 0;
        if (S_ISDIR(st.st_mode)) {
            if (!depth || !toolchain_leaf(name)) return 0;
            int dir = checked_child(parent, name, target->st_dev);
            if (dir < 0) return 0;
            int ok = !fstat(dir, &after) && unchanged(&st, &after);
            return !close(dir) && ok;
        }
        if (!S_ISLNK(st.st_mode) || depth == 40 || st.st_nlink != 1 || st.st_uid != geteuid()) return 0;
        ssize_t n = readlinkat(parent, name, link, sizeof link);
        if (n <= 0 || (size_t)n >= sizeof link || fstatat(parent, name, &after, AT_SYMLINK_NOFOLLOW) ||
            !S_ISLNK(after.st_mode) || st.st_dev != after.st_dev || st.st_ino != after.st_ino ||
            st.st_gen != after.st_gen || st.st_ctimespec.tv_sec != after.st_ctimespec.tv_sec ||
            st.st_ctimespec.tv_nsec != after.st_ctimespec.tv_nsec) return 0;
        link[n] = '\0';
        const char *part = link;
        if (*part == '/') {
            if (strncmp(part, base, prefix) || part[prefix] != '/') return 0;
            part += prefix + 1;
        }
        if (!strncmp(part, "./", 2)) part += 2;
        size_t len = strlen(part);
        if (strchr(part, '/') || !safe_component(part, len)) return 0;
        memcpy(sibling, part, len + 1);
        name = sibling;
    }
    return 0;
}

static int toolchain_unreferenced(int parent, int fd) {
    struct stat before, target, after;
    char base[PATH_MAX];
    if (!checked_dir(parent, 0, &before) || !checked_dir(fd, 0, &target) ||
        before.st_dev != target.st_dev || fcntl(parent, F_GETPATH, base) ||
        !absent(parent, ".git") || !absent(parent, "DISK_SPACE_KEEP")) return 0;
    int listing = openat(parent, ".", dir_flags);
    if (listing < 0) return 0;
    DIR *stream = fdopendir(listing);
    if (!stream) { close(listing); return 0; }
    int latest = 0, complete = 0;
    for (;;) {
        errno = 0;
        struct dirent *entry = readdir(stream);
        if (!entry) { complete = !errno; break; }
        const char *name = entry->d_name;
        if (!strcmp(name, ".") || !strcmp(name, "..")) continue;
        struct stat st;
        if (fstatat(parent, name, &st, AT_SYMLINK_NOFOLLOW)) break;
        if (!strcasecmp(name, latest_toolchain)) {
            if (strcmp(name, latest_toolchain) || !S_ISLNK(st.st_mode)) break;
            latest = 1;
        }
        if (S_ISLNK(st.st_mode) && !other_toolchain(parent, base, name, &target)) break;
    }
    return !closedir(stream) && complete && latest && !fstat(parent, &after) && unchanged(&before, &after);
}

// This narrows the native namespace. The Blood witness independently
// requires a configured profile and re-measures retention under the journal.
static const char *codex_store(const char *path) {
    const char *slash = strchr(path, '/');
    if (!slash || !safe_component(path, (size_t)(slash - path))) return NULL;
    if (slash - path == 6 && !memcmp(path, ".codex", 6)) return slash + 1;
    if (slash - path <= 7 || memcmp(path, ".codex-", 7)) return NULL;
    for (const char *p = path + 7; p < slash; ++p)
        if (!(*p >= '0' && *p <= '9') && !(*p >= 'a' && *p <= 'z') &&
            !(*p >= 'A' && *p <= 'Z') && *p != '-' && *p != '_') return NULL;
    return slash + 1;
}

static int codex_number(const char **cursor, int core) {
    const char *s = *cursor;
    size_t n = strspn(s, "0123456789");
    if (!n || (n > 1 && *s == '0')) return 0;
    if (core && (n > 20 || (n == 20 && strncmp(s, "18446744073709551615", n) > 0))) return 0;
    *cursor += n;
    return 1;
}

// Match codex_core, including its bounded numeric core and optional
// prerelease identifiers. A platform suffix alone is insufficient.
static int codex_release_name(const char *name) {
    if (!safe_component(name, strlen(name))) return 0;
    for (int part = 0; part < 3; ++part) {
        if (!codex_number(&name, 1) || *name++ != (part == 2 ? '-' : '.')) return 0;
    }
    int alpha = !strncmp(name, "alpha", 5);
    if (alpha || !strncmp(name, "beta", 4)) {
        name += alpha ? 5 : 4;
        for (int i = 0; i < 1 + alpha && *name == '.'; ++i) {
            ++name;
            if (!codex_number(&name, 0)) return 0;
        }
        if (*name++ != '-') return 0;
    }
    return !strcmp(name, "aarch64-apple-darwin") || !strcmp(name, "x86_64-apple-darwin");
}

static int history_shape(enum TrashAuthority authority, const char *path) {
    const char *store = codex_store(path);
    if (authority == SESSION_DAY) {
        if (!store || strncmp(store, "sessions/", 9)) return 0;
        const char *date = store + 9;
        return strlen(date) == 10 && date[4] == '/' && date[7] == '/' &&
               strspn(date, "0123456789") == 4 && strspn(date + 5, "0123456789") == 2 &&
               strspn(date + 8, "0123456789") == 2;
    }
    static const char claude[] = ".claude/shell-snapshots/";
    static const char shell[] = "shell_snapshots/";
    static const char archive[] = "archived_sessions/";
    const char *leaf, *extension = ".sh";
    if (!strncmp(path, claude, sizeof claude - 1)) leaf = path + sizeof claude - 1;
    else if (store && !strncmp(store, shell, sizeof shell - 1)) leaf = store + sizeof shell - 1;
    else if (store && !strncmp(store, archive, sizeof archive - 1)) {
        leaf = store + sizeof archive - 1;
        extension = ".jsonl";
    } else return 0;
    size_t n = strlen(leaf), suffix = strlen(extension);
    return *leaf != '.' && !strchr(leaf, '/') && safe_component(leaf, n) &&
           n > suffix && !strcmp(leaf + n - suffix, extension);
}

static int non_project_shape(enum TrashAuthority authority, const char *relative, int to_trash) {
    switch (authority) {
    case NPM_STORE: {
        const char *leaf = strrchr(relative, '/');
        return leaf && !strcmp(leaf, "/_cacache") &&
               (!strncmp(relative, ".npm/", 5) || !strncmp(relative, ".cache/npm/", 11));
    }
    case BREW_CACHE: return !strcmp(relative, "Library/Caches/Homebrew");
    case BREW_ENTRY: {
        static const char prefix[] = "Library/Caches/Homebrew/";
        if (strncmp(relative, prefix, sizeof prefix - 1)) return 0;
        const char *name = relative + sizeof prefix - 1;
        return *name != '.' && !strchr(name, '/') && strcasecmp(name, "_npx") &&
               safe_component(name, strlen(name));
    }
    case FIXED_CACHE: return fixed_cache(relative);
    case GO_MODULES: return to_trash && !strcmp(relative, "go/pkg/mod");
    case UV_CACHE: return !strcmp(relative, ".cache/uv");
    case GRADLE_CACHE: return !strcmp(relative, ".gradle/caches") || !strcmp(relative, ".gradle/wrapper/dists");
    case PNPM_METADATA: return pnpm_metadata(relative);
    case INSTALLER: return installer(relative);
    case TOOLCHAIN:
        return !strncmp(relative, toolchain_root, sizeof toolchain_root - 1) &&
               toolchain_leaf(relative + sizeof toolchain_root - 1);
    case XCODE_DIRECTORY: return xcode_output(relative);
    case HISTORY_FILE:
    case SESSION_DAY: return to_trash && history_shape(authority, relative);
    case CODEX_RELEASE: {
        static const char prefix[] = "packages/standalone/releases/";
        const char *store = codex_store(relative);
        return to_trash && store && !strncmp(store, prefix, sizeof prefix - 1) &&
               codex_release_name(store + sizeof prefix - 1);
    }
    case AGENT_CACHE: {
        const char *store = codex_store(relative);
        return to_trash && (!strcmp(relative, ".claude/cache") || (store && !strcmp(store, "cache")) ||
                            !strcmp(relative, ".pi/web-search-cache") || !strcmp(relative, ".cache/opencode"));
    }
    default: return 0;
    }
}

static int directory_evidence(enum TrashAuthority authority, int fd, int parent,
                              const char *relative, dev_t device) {
    if (!absent(fd, ".git") || !absent(fd, "DISK_SPACE_KEEP") || !absent(fd, "SourcePackages")) return 0;
    if (authority == TOOLCHAIN) return toolchain_unreferenced(parent, fd);
    if (authority == GO_MODULES) {
        struct stat root;
        if (fstat(fd, &root) || (root.st_mode & 0300) != 0300) return 0;
        int cache = checked_child(fd, "cache", device);
        if (cache < 0) return 0;
        int download = checked_child(cache, "download", device);
        int ok = close(cache) == 0;
        return download >= 0 && !close(download) && ok;
    }
    return authority != XCODE_DIRECTORY || xcode_output(relative) != 2 || swiftpm_sibling(parent, device);
}

static int marker(int dir, const char *name, dev_t dev) {
    struct stat st;
    return !fstatat(dir, name, &st, AT_SYMLINK_NOFOLLOW) && S_ISREG(st.st_mode) &&
           st.st_dev == dev && st.st_nlink == 1 && st.st_uid == geteuid() && !(st.st_mode & 0022);
}

static int tagged_output(int fd, const char *leaf, dev_t dev) {
    static const char *const excluded[] = {
        "build", "dist", "out", "vendor", "bin", "obj", "coverage", "node_modules", "deriveddata",
        ".git", "DISK_SPACE_KEEP", "SourcePackages", ".", ".."
    };
    for (size_t i = 0; i < sizeof excluded / sizeof *excluded; ++i)
        if (!strcasecmp(leaf, excluded[i])) return 0;
    for (const unsigned char *p = (const unsigned char *)leaf; *p; ++p)
        if (*p < 32 || *p >= 127) return 0;
    const char *tag = "CACHEDIR.TAG";
    static const char signature[] = "Signature: 8a477f597d28d172789f06886806bc55";
    if (!marker(fd, tag, dev)) return 0;
    int proof = openat(fd, tag, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
    if (proof < 0) return 0;
    char bytes[sizeof signature - 1];
    struct stat st, now;
    int ok = !fstat(proof, &st) && S_ISREG(st.st_mode) && st.st_dev == dev &&
             st.st_nlink == 1 && st.st_uid == geteuid() && !(st.st_mode & 0022) &&
             pread(proof, bytes, sizeof bytes, 0) == (ssize_t)sizeof bytes &&
             !memcmp(bytes, signature, sizeof bytes) &&
             !fstatat(fd, tag, &now, AT_SYMLINK_NOFOLLOW) && st.st_dev == now.st_dev &&
             st.st_ino == now.st_ino && st.st_ctimespec.tv_sec == now.st_ctimespec.tv_sec &&
             st.st_ctimespec.tv_nsec == now.st_ctimespec.tv_nsec;
    close(proof);
    return ok;
}

static int named_output(int parent, int fd, const char *leaf, dev_t dev) {
    // Mirror project_evidence. No path fragments or arbitrary sibling names.
    static const struct { const char *name, *proof; } rules[] = {
        {".next","package.json"}, {".nuxt","package.json"}, {".turbo","package.json"},
        {".parcel-cache","package.json"}, {".svelte-kit","package.json"}, {".astro","package.json"},
        {".expo","package.json"}, {".angular","package.json"}, {"target","Cargo.toml"},
        {".tox","tox.ini"}, {".tox","setup.cfg"}, {".tox","pyproject.toml"}, {".nox","noxfile.py"},
        {"Pods","Podfile"}, {".gradle","settings.gradle"}, {".gradle","settings.gradle.kts"},
        {".gradle","build.gradle"}, {".gradle","build.gradle.kts"}, {".build","Package.swift"},
        {".dart_tool","pubspec.yaml"}, {".zig-cache","build.zig"}, {"zig-out","build.zig"},
        {".cxx","build.gradle"}, {".cxx","build.gradle.kts"}, {".terragrunt-cache","terragrunt.hcl"},
        {".output","nuxt.config.ts"}, {".output","nuxt.config.js"}, {".output","nuxt.config.mjs"},
        {".output","nuxt.config.mts"}, {".output","nuxt.config.cjs"}, {".output","nuxt.config.cts"}
    };
    if (!strcmp(leaf, "venv") || !strcmp(leaf, ".venv")) return marker(fd, "pyvenv.cfg", dev);
    if (!strcmp(leaf, "__pycache__") || !strcmp(leaf, ".pytest_cache") ||
        !strcmp(leaf, ".mypy_cache") || !strcmp(leaf, ".ruff_cache")) return 1;
    for (size_t i = 0; i < sizeof rules / sizeof *rules; ++i)
        if (!strcmp(leaf, rules[i].name) && marker(parent, rules[i].proof, dev)) return 1;
    return 0;
}

static int verified_output(enum TrashAuthority authority, int checkout, int parent, int fd,
                           const char *leaf, dev_t dev) {
    struct stat held, opened, st;
    if (!checked_dir(checkout, 0, &held) || !checked_dir(parent, 0, &opened) ||
        !unchanged(&held, &opened) || held.st_dev != dev || !absent(parent, "DISK_SPACE_KEEP") ||
        !absent(fd, ".git") || !absent(fd, "DISK_SPACE_KEEP") || !absent(fd, "SourcePackages")) return 0;
    int git = openat(parent, ".git", dir_flags);
    if (git < 0) return 0;
    int ok = checked_dir(git, 0, &st) && st.st_dev == dev &&
             marker(git, "HEAD", dev) && marker(git, "index", dev) && marker(git, "config", dev);
    close(git);
    if (!ok) return 0;
    switch (authority) {
    case NODE_MODULES:
        return !strcmp(leaf, "node_modules") && marker(parent, "package.json", dev);
    case NAMED_OUTPUT:
        return named_output(parent, fd, leaf, dev);
    case TAGGED_OUTPUT:
        return !named_output(parent, fd, leaf, dev) && tagged_output(fd, leaf, dev);
    default:
        return 0;
    }
}

// Recheck each name in its pinned parent after examining the opened fd.
// The sealed system root and /Users may be different APFS volumes. From
// /Users down, including the Trash, every component must be on one device.
static int walk_dirs(int start, const char *relative, dev_t device, int to_home, int project) {
    int dir = start;
    while (dir >= 0) {
        const char *slash = strchr(relative, '/');
        size_t n = slash ? (size_t)(slash - relative) : strlen(relative);
        if (!n || n > NAME_MAX || (n == 1 && *relative == '.') ||
            (n == 2 && !memcmp(relative, "..", 2))) break;
        char name[NAME_MAX + 1];
        memcpy(name, relative, n);
        name[n] = '\0';
        if (project && (!absent(dir, ".git") || !strcasecmp(name, ".git") ||
            !strcasecmp(name, "node_modules") || !strcasecmp(name, ".Trash") ||
            !strcasecmp(name, ".ssh") || !strcasecmp(name, ".gnupg") || !strcasecmp(name, "Library"))) break;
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

static int foundation_dispatch(id manager, id url, char receipt[PATH_MAX]) {
    SEL trash = sel_registerName("trashItemAtURL:resultingItemURL:error:");
    id moved = nil;
    BOOL success = ((BOOL (*)(id, SEL, id, id *, id *))objc_msgSend)(
        manager, trash, url, &moved, NULL);
    if (!success) return MOVE_FAILED;
    return moved && url_path(moved, receipt) ? MOVE_OK : MOVE_UNKNOWN;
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
    // The account database and Foundation must agree on the home. A sandbox
    // or redirected Foundation home would invalidate our .Trash preflight.
    const char *end = strchr(path + sizeof "/Users/" - 1, '/');
    if (manager && end && url_path(send_id(manager, "homeDirectoryForCurrentUser"), foundation_home) &&
        strlen(foundation_home) == (size_t)(end - path) && !memcmp(foundation_home, path, (size_t)(end - path)) &&
        url && url_path(url, source) && !strcmp(source, path) &&
        !lstat(path, &named) && unchanged(expected, &named)) {
        result = foundation_dispatch(manager, url, receipt);
    }
    ((void (*)(id, SEL))objc_msgSend)(pool, sel_registerName("drain"));
    return result;
}

// Freeze an exact, bounded tree before the first mutation. Neither a new
// child nor a replacement found during removal is eligible for deletion.
struct ShredNode {
    struct stat expected;
    struct ShredNode *child, *next;
    char name[];
};

static void free_tree(struct ShredNode *node) {
    while (node) {
        struct ShredNode *next = node->next;
        free_tree(node->child);
        free(node);
        node = next;
    }
}

#define QUARANTINE_PREFIX ".devtrim-quarantine-"

static int removable_name(const char *name) {
    if (!*name || !strcmp(name, ".") || !strcmp(name, "..") ||
        !strcasecmp(name, ".git") || !strcasecmp(name, "DISK_SPACE_KEEP") || !strcasecmp(name, "SourcePackages") ||
        !strncasecmp(name, QUARANTINE_PREFIX, sizeof QUARANTINE_PREFIX - 1)) return 0;
    for (const unsigned char *p = (const unsigned char *)name; *p; ++p)
        if (*p == '/' || *p < 32 || *p >= 127) return 0;
    static const char *const suffixes[] = {"-keypair.json", ".tfstate", ".tfstate.backup"};
    size_t len = strlen(name);
    for (size_t i = 0; i < sizeof suffixes / sizeof *suffixes; ++i) {
        size_t n = strlen(suffixes[i]);
        if (len >= n && !strcasecmp(name + len - n, suffixes[i])) return 0;
    }
    return 1;
}

static int removable_fd(int fd, const struct stat *expected) {
    struct stat st;
    if (expected->st_uid != geteuid() || (expected->st_mode & 0022) ||
        (expected->st_flags & (UF_IMMUTABLE | UF_APPEND | SF_IMMUTABLE | SF_APPEND))) return 0;
    if (S_ISDIR(expected->st_mode))
        return checked_dir(fd, 0, &st) && unchanged(expected, &st);
    return (S_ISREG(expected->st_mode) || S_ISLNK(expected->st_mode)) && expected->st_nlink == 1 &&
           !devtrim_check_ownership(fd) && !devtrim_config_acl(fd) &&
           !fstat(fd, &st) && unchanged(expected, &st);
}

// Never give a device or FIFO its ordinary open semantics.
static int open_removable(int parent, const char *name, const struct stat *expected) {
    int flags = dir_flags;
    if (S_ISREG(expected->st_mode)) flags &= ~O_DIRECTORY;
    // Darwin's O_SYMLINK opens the link itself. O_NOFOLLOW would reject it.
    else if (S_ISLNK(expected->st_mode)) flags = O_SYMLINK | O_EVTONLY | O_NONBLOCK | O_CLOEXEC;
    else if (!S_ISDIR(expected->st_mode)) return -1;
    int fd = openat(parent, name, flags);
    if (fd < 0) return -1;
    if (removable_fd(fd, expected)) return fd;
    close(fd);
    return -1;
}

enum MarkerPolicy { STRICT_MARKERS, OUTPUT_MARKERS, PACKAGE_MARKERS, BREW_MARKERS, CODEX_MARKERS, UV_TAGGED_ROOT, UV_SDIST_BUCKET,
                    UV_TRASH_UNTAGGED, UV_TRASH_ROOT, UV_WHEELS };

static int uv_bucket(const char *name, const char *prefix) {
    if (strncmp(name, prefix, strlen(prefix))) return 0;
    const char *digits = name + strlen(prefix);
    return *digits && strspn(digits, "0123456789") == strlen(digits);
}

// uv creates empty 0666 lock files. This exception never authorizes
// permanent removal, executable files or other writable cache contents.
static int uv_trash_lock(int fd, const struct stat *expected, int tagged) {
    struct stat now;
    if (!S_ISREG(expected->st_mode) || expected->st_nlink != 1 || expected->st_size ||
        expected->st_uid != geteuid() || (expected->st_mode & 07111) ||
        (expected->st_flags & (UF_IMMUTABLE | UF_APPEND | SF_IMMUTABLE | SF_APPEND))) return 0;
    if (!(expected->st_mode & 0022)) return removable_fd(fd, expected);
    return tagged && (expected->st_mode & 07777) == 0666 &&
           !devtrim_check_ownership(fd) && !devtrim_config_acl(fd) &&
           !fstat(fd, &now) && unchanged(expected, &now);
}

static int uv_lock_name(enum MarkerPolicy markers, const char *name) {
    if (markers != UV_WHEELS) return !strcmp(name, ".lock");
    size_t len = strlen(name);
    return len > 5 && !strcmp(name + len - 5, ".lock");
}

static int check_uv_lock_entry(int dir, const char *name, const struct stat *observed, int tagged) {
    if (!S_ISREG(observed->st_mode)) return 0;
    int fd = openat(dir, name, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return 0;
    struct stat named;
    int valid = uv_trash_lock(fd, observed, tagged) &&
                !fstatat(dir, name, &named, AT_SYMLINK_NOFOLLOW) && unchanged(observed, &named);
    return !close(fd) && valid;
}

static int unchanged_link(int dir, const char *name, const struct stat *expected) {
    struct stat now;
    return !fstatat(dir, name, &now, AT_SYMLINK_NOFOLLOW) && S_ISLNK(now.st_mode) &&
           now.st_uid == expected->st_uid && now.st_nlink == 1 &&
           now.st_dev == expected->st_dev && now.st_ino == expected->st_ino &&
           now.st_gen == expected->st_gen && now.st_size == expected->st_size &&
           now.st_ctimespec.tv_sec == expected->st_ctimespec.tv_sec &&
           now.st_ctimespec.tv_nsec == expected->st_ctimespec.tv_nsec;
}

static int cache_link(int dir, const char *name, const struct stat *expected,
                      unsigned depth, enum MarkerPolicy markers) {
    if (markers == UV_WHEELS && !strcmp(name, ".lock")) return 0;
    if (expected->st_uid != geteuid() || expected->st_nlink != 1 ||
        (expected->st_flags & (UF_IMMUTABLE | UF_APPEND | SF_IMMUTABLE | SF_APPEND))) return 0;
    char link[PATH_MAX];
    ssize_t n = readlinkat(dir, name, link, sizeof link);
    if (n <= 0 || (size_t)n >= sizeof link) return 0;
    link[n] = '\0';
    if (markers == CODEX_MARKERS) {
        if (depth || strcmp(name, "codex") || strcmp(link, "bin/codex")) return 0;
    } else if (markers == BREW_MARKERS) {
        const char *file = !strncmp(link, "downloads/", 10) ? link + 10 : link;
        if (*file == '.' || !strcasecmp(file, "_npx") || !safe_component(file, strlen(file)) ||
            !removable_name(file)) return 0;
    } else if (markers == UV_WHEELS) {
        char *bucket = link;
        for (unsigned i = 0; i < depth; ++i) {
            if (strncmp(bucket, "../", 3)) return 0;
            bucket += 3;
        }
        char *leaf = strchr(bucket, '/');
        if (!leaf) return 0;
        *leaf++ = '\0';
        static const char allowed[] = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
        if (!uv_bucket(bucket, "archive-v") || !*leaf || strlen(leaf) > 255 ||
            strspn(leaf, allowed) != strlen(leaf)) return 0;
    } else return 0;
    return unchanged_link(dir, name, expected);
}

static int snapshot_tree(int fd, const struct stat *expected, struct ShredNode **head,
                         unsigned depth, unsigned *remaining, enum MarkerPolicy markers,
                         const struct timespec *latest) {
    int uv_trash = markers == UV_TRASH_UNTAGGED || markers == UV_TRASH_ROOT || markers == UV_WHEELS;
    int package = markers == PACKAGE_MARKERS || markers == BREW_MARKERS;
    int allow_link = markers == UV_WHEELS || markers == BREW_MARKERS || markers == CODEX_MARKERS;
    if (depth > 64 || !removable_fd(fd, expected) || (head && (uv_trash || allow_link))) return 0;
    if (S_ISLNK(expected->st_mode)) return depth && markers == OUTPUT_MARKERS && !latest;
    if (S_ISREG(expected->st_mode)) {
        const struct timespec modified = expected->st_mtimespec;
        return !latest || modified.tv_sec < latest->tv_sec ||
               (modified.tv_sec == latest->tv_sec && modified.tv_nsec <= latest->tv_nsec);
    }
    int listing = openat(fd, ".", dir_flags);
    if (listing < 0) return 0;
    DIR *stream = fdopendir(listing);
    if (!stream) { close(listing); return 0; }
    int ok = 0;
    unsigned bare = 0;
    for (;;) {
        errno = 0;
        struct dirent *entry = readdir(stream);
        if (!entry) { ok = !errno && bare != 7; break; }
        const char *name = entry->d_name;
        if (!strcmp(name, ".") || !strcmp(name, "..")) continue;
        // uv writes an empty file (never a gitfile or directory) here to
        // prevent source builds from discovering an enclosing checkout.
        int sentinel = markers == UV_SDIST_BUCKET && depth == 1 && !strcmp(name, ".git");
        if (!*remaining || (!sentinel && !removable_name(name)) ||
            (package && !strcasecmp(name, "_npx"))) break;
        --*remaining;
        if (!strcasecmp(name, "HEAD")) bare |= 1;
        if (!strcasecmp(name, "objects")) bare |= 2;
        if (!strcasecmp(name, "refs")) bare |= 4;
        struct stat observed;
        if (fstatat(fd, name, &observed, AT_SYMLINK_NOFOLLOW) ||
            observed.st_dev != expected->st_dev ||
            (sentinel && (!S_ISREG(observed.st_mode) || observed.st_size != 0))) break;
        if (uv_trash && uv_lock_name(markers, name)) {
            if (depth >= 64 || !check_uv_lock_entry(fd, name, &observed, markers != UV_TRASH_UNTAGGED)) break;
            continue;
        }
        if (allow_link && S_ISLNK(observed.st_mode)) {
            if (depth >= 64 || !cache_link(fd, name, &observed, depth, markers)) break;
            continue;
        }
        // Only an approved output tree can retain a link for unlinkat.
        // The parent is pinned and the link gets the same name, identity,
        // quarantine and post-unlink checks as every other leaf.
        if (S_ISLNK(observed.st_mode) && markers != OUTPUT_MARKERS) break;
        // Only the destructive pass reuses this snapshot. Validation alone
        // needs the current ancestry, independent of the number of files.
        struct ShredNode **children = NULL;
        if (head) {
            size_t size = strlen(name) + 1;
            struct ShredNode *node = calloc(1, sizeof *node + size);
            if (!node) break;
            memcpy(node->name, name, size);
            node->expected = observed;
            node->next = *head;
            *head = node;
            children = &node->child;
        }
        int child = open_removable(fd, name, &observed);
        if (child < 0) break;
        enum MarkerPolicy next = (package || markers == OUTPUT_MARKERS) ? markers : STRICT_MARKERS;
        if (!depth && (markers == UV_TAGGED_ROOT || markers == UV_TRASH_ROOT) &&
            uv_bucket(name, "sdists-v")) next = UV_SDIST_BUCKET;
        if (markers == UV_WHEELS || (!depth && markers == UV_TRASH_ROOT &&
            uv_bucket(name, "wheels-v"))) next = UV_WHEELS;
        int safe = snapshot_tree(child, &observed, children, depth + 1, remaining, next, latest);
        if (close(child) || !safe) break;
    }
    struct stat now;
    return !closedir(stream) && ok && !fstat(fd, &now) && unchanged(expected, &now);
}

static int still_named(int parent, const char *name, int fd, const struct stat *expected) {
    struct stat held, named;
    return !fstat(fd, &held) && same_item(expected, &held) &&
           !fstatat(parent, name, &named, AT_SYMLINK_NOFOLLOW) && unchanged(&held, &named);
}

// Revalidate the complete snapshot in quarantine before the destructive
// pass. Recheck each held item's path and name immediately before unlinkat.
static int walk_snapshot(int parent, const char *name, int fd, const struct stat *expected,
                         const struct ShredNode *children, char path[PATH_MAX], int remove_items) {
    if (!at_path(fd, path) || !removable_fd(fd, expected) ||
        !still_named(parent, name, fd, expected)) return 0;
    size_t n = strlen(path);
    for (const struct ShredNode *node = children; node; node = node->next) {
        size_t len = strlen(node->name);
        if (n + len + 2 > PATH_MAX) return 0;
        path[n] = '/';
        memcpy(path + n + 1, node->name, len + 1);
        int child = open_removable(fd, node->name, &node->expected);
        if (child < 0) return 0;
        int ok = walk_snapshot(fd, node->name, child, &node->expected, node->child, path, remove_items);
        path[n] = '\0';
        if (close(child) || !ok) return 0;
    }
    if (!at_path(fd, path) || !still_named(parent, name, fd, expected)) return 0;
    if (!remove_items) return removable_fd(fd, expected);
    int flags = S_ISDIR(expected->st_mode) ? AT_REMOVEDIR : 0;
    if (!children && !removable_fd(fd, expected)) return 0;
    struct stat after;
    if (unlinkat(parent, name, flags) || !absent(parent, name) ||
        fstat(fd, &after) || !same_item(expected, &after)) return 0;
    if (!after.st_nlink) return 1;
    // APFS directories store a child count rather than a file link count.
    // A held directory may still report links after rmdir. Reject any live
    // alternate path, including a concurrently renamed original directory.
    if (!S_ISDIR(after.st_mode)) return 0;
    char actual[PATH_MAX];
    if (fcntl(fd, F_GETPATH, actual) < 0) return errno == ENOENT;
    return !strcmp(actual, path) && absent(parent, name);
}

static int quarantine_entry(int parent, const char *parent_path, const char *leaf, int fd,
                            const struct stat *expected, const struct ShredNode *children) {
    char quarantine[64], path[PATH_MAX];
    unsigned char token[16];
    arc4random_buf(token, sizeof token);
    memcpy(quarantine, QUARANTINE_PREFIX, sizeof QUARANTINE_PREFIX);
    for (size_t i = 0; i < sizeof token; ++i)
        snprintf(quarantine + sizeof QUARANTINE_PREFIX - 1 + 2 * i, 3, "%02x", (unsigned)token[i]);
    int len = snprintf(path, sizeof path, "%s/%s", parent_path, quarantine);
    struct stat before, held;
    if (len <= 0 || len >= PATH_MAX || !at_path(parent, parent_path) ||
        !removable_fd(fd, expected) || !still_named(parent, leaf, fd, expected) ||
        !checked_dir(parent, 0, &before) || before.st_dev != expected->st_dev) return MOVE_REFUSED;
    if (renameatx_np(parent, leaf, parent, quarantine, RENAME_EXCL)) {
        return still_named(parent, leaf, fd, expected) && removable_fd(fd, expected) &&
               absent(parent, quarantine) ? MOVE_REFUSED : MOVE_UNKNOWN;
    }
    // The top-level rename changes ctime. Bind the new timestamp only
    // after checking the original handle, its identity and its new name.
    int status = MOVE_REFUSED;
    if (at_path(parent, parent_path) && absent(parent, leaf) &&
        !fstat(fd, &held) && same_item(expected, &held) && expected->st_size == held.st_size &&
        expected->st_mode == held.st_mode && expected->st_nlink == held.st_nlink &&
        expected->st_flags == held.st_flags &&
        held.st_mtimespec.tv_sec == expected->st_mtimespec.tv_sec &&
        held.st_mtimespec.tv_nsec == expected->st_mtimespec.tv_nsec &&
        walk_snapshot(parent, quarantine, fd, &held, children, path, 0)) {
        status = MOVE_UNKNOWN;
        if (walk_snapshot(parent, quarantine, fd, &held, children, path, 1) &&
            at_path(parent, parent_path) && absent(parent, leaf)) return MOVE_OK;
    }
    // Never replace a recreated original or restore an unverified object.
    // A failed destructive pass stays unknown even if the remainder returns.
    if (!at_path(parent, parent_path) || !still_named(parent, quarantine, fd, expected) ||
        renameatx_np(parent, quarantine, parent, leaf, RENAME_EXCL) ||
        !still_named(parent, leaf, fd, expected) || !absent(parent, quarantine)) return MOVE_UNKNOWN;
    return status;
}

// Batch validation and the final sink use the same bounded snapshot.
// Nothing from the veto-only pass is reused as deletion authority.
static int permanent_snapshot(int fd, const char *leaf, const struct stat *expected,
                              struct ShredNode **children, enum SnapshotPolicy policy) {
    char path[PATH_MAX];
    struct statfs volume;
    if (fcntl(fd, F_GETPATH, path) || path[0] != '/' || fstatfs(fd, &volume) ||
        !(volume.f_flags & MNT_LOCAL) || strcmp(volume.f_fstypename, "apfs")) return 0;
    const char *name = strrchr(path, '/') + 1;
    if ((leaf && strcmp(leaf, name)) || !removable_name(name)) return 0;
    unsigned remaining = 250000;
    int tagged = (policy == UV_TRASH_TREE || policy == UV_PERMANENT_TREE) &&
                 tagged_output(fd, "uv", expected->st_dev);
    enum MarkerPolicy markers = policy == UV_TRASH_TREE ? UV_TRASH_UNTAGGED : STRICT_MARKERS;
    if (policy == OUTPUT_TREE) markers = OUTPUT_MARKERS;
    if (policy == PACKAGE_TREE) markers = PACKAGE_MARKERS;
    if (policy == BREW_TRASH_TREE) markers = BREW_MARKERS;
    if (policy == CODEX_TREE) markers = CODEX_MARKERS;
    if (tagged) markers = policy == UV_TRASH_TREE ? UV_TRASH_ROOT : UV_TAGGED_ROOT;
    return snapshot_tree(fd, expected, children, 0, &remaining, markers, NULL) && at_path(fd, path) &&
           (!tagged || tagged_output(fd, "uv", expected->st_dev));
}

struct UvLock {
    int fd;
    int to_trash;
    struct stat identity;
};

static int uv_lock_valid(int dir, int fd, const struct stat *identity, int to_trash) {
    if (to_trash) {
        int shared = (identity->st_mode & 0022) != 0;
        return (!shared || tagged_output(dir, "uv", identity->st_dev)) &&
               uv_trash_lock(fd, identity, shared);
    }
    struct stat st;
    return checked_item(fd, 0, 1, &st) && unchanged(identity, &st);
}

static int uv_lock_current(int dir, const struct UvLock *lock) {
    struct stat named;
    return uv_lock_valid(dir, lock->fd, &lock->identity, lock->to_trash) &&
           !fstatat(dir, ".lock", &named, AT_SYMLINK_NOFOLLOW) && unchanged(&lock->identity, &named);
}

// Called only in the journaled sink, after checking the exact root and
// parent. Never unlink a uv lock: a waiting uv may already hold its inode.
static int acquire_uv_lock(int dir, struct stat *expected, struct UvLock *lock) {
    struct stat named, root;
    int flags = O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW;
    int create = fstatat(dir, ".lock", &named, AT_SYMLINK_NOFOLLOW) != 0;
    if (create) {
        if (errno != ENOENT) return MOVE_REFUSED;
        flags |= O_CREAT | O_EXCL;
    } else if (!S_ISREG(named.st_mode) || named.st_nlink != 1 || named.st_dev != expected->st_dev) {
        return MOVE_REFUSED;
    }
    int fd = openat(dir, ".lock", flags, 0600);
    if (fd < 0) return MOVE_REFUSED;
    if (fstat(fd, &lock->identity) || lock->identity.st_dev != expected->st_dev ||
        !uv_lock_valid(dir, fd, &lock->identity, lock->to_trash) ||
        (!create && !unchanged(&named, &lock->identity))) {
        close(fd);
        return MOVE_REFUSED;
    }
    if (flock(fd, LOCK_EX | LOCK_NB)) {
        int result = errno == EWOULDBLOCK ? MOVE_BUSY : MOVE_REFUSED;
        close(fd);
        return result;
    }
    lock->fd = fd;
    if (!uv_lock_current(dir, lock) || !checked_dir(dir, 0, &root) || !same_item(expected, &root) ||
        expected->st_mode != root.st_mode || expected->st_flags != root.st_flags ||
        (!create && !unchanged(expected, &root))) return MOVE_REFUSED;
    // Creating .lock changed directory metadata. Only this pinned object
    // can supply the updated timestamp for the snapshot and receipt.
    *expected = root;
    return MOVE_OK;
}

// A split cache requires a separate, real checkout. A name ending in
// --git, a symlink or a gitfile alone cannot establish that authority.
static int brew_checkout_sibling(int parent, const struct stat *target) {
    int listing = openat(parent, ".", dir_flags);
    if (listing < 0) return 0;
    DIR *stream = fdopendir(listing);
    if (!stream) { close(listing); return 0; }
    int found = 0;
    unsigned remaining = 250000;
    while (remaining) {
        struct dirent *entry = readdir(stream);
        if (!entry) break;
        const char *name = entry->d_name;
        if (!strcmp(name, ".") || !strcmp(name, "..")) continue;
        --remaining;
        struct stat st;
        if (fstatat(parent, name, &st, AT_SYMLINK_NOFOLLOW)) break;
        if (!S_ISDIR(st.st_mode) || st.st_ino == target->st_ino || st.st_dev != target->st_dev) continue;
        int sibling = checked_child(parent, name, target->st_dev);
        if (sibling < 0) break;
        int git = checked_child(sibling, ".git", target->st_dev);
        if (git >= 0) {
            struct stat proof;
            found = !fstat(git, &proof) && still_named(sibling, ".git", git, &proof) &&
                    still_named(parent, name, sibling, &st);
            if (close(git)) found = 0;
        }
        if (close(sibling)) { found = 0; break; }
        if (found) break;
    }
    return !closedir(stream) && found;
}

static int package_parent_clear(int dir) {
    return absent(dir, ".git") && absent(dir, "DISK_SPACE_KEEP") &&
           (absent(dir, "HEAD") || absent(dir, "objects") || absent(dir, "refs"));
}

// Reopen the exact parent from the pinned home after scanning the target.
// _npx may be its sibling, never a target or a descendant of one.
static int package_evidence(int home, int parent, enum TrashAuthority authority,
                            const char *relative, const struct stat *target) {
    if (home < 0 || !package_parent_clear(home)) return 0;
    // non_project_shape checks the namespace and final component. Check
    // every intermediate directory again, including nested npm profiles.
    int base = home;
    const char *slash;
    for (const char *part = relative; (slash = strchr(part, '/')); part = slash + 1) {
        size_t n = (size_t)(slash - part);
        if (!safe_component(part, n)) {
            if (base != home) close(base);
            return 0;
        }
        char name[NAME_MAX + 1];
        memcpy(name, part, n);
        name[n] = '\0';
        if (authority == NPM_STORE && part != relative &&
            (*name == '.' || *name == '_' || !removable_name(name))) {
            if (base != home) close(base);
            return 0;
        }
        int next = checked_child(base, name, target->st_dev);
        if (base != home) close(base);
        if (next < 0) return 0;
        base = next;
        if (!package_parent_clear(base)) { close(base); return 0; }
    }
    if (base == home) return 0;
    struct stat before, after;
    int ok = !fstat(base, &before) &&
             (authority != BREW_ENTRY || brew_checkout_sibling(base, target)) &&
             !fstat(parent, &after) && unchanged(&before, &after);
    return !close(base) && ok;
}

static int shred_entry(int parent, const char *parent_path, const char *leaf, int fd,
                       const struct stat *expected, enum TrashAuthority authority, int checkout,
                       const struct UvLock *lock, int cache_home, const char *relative) {
    struct ShredNode *children = NULL;
    int status = MOVE_REFUSED;
    struct stat begin, end;
    enum SnapshotPolicy policy = package_cache(authority) ? PACKAGE_TREE :
                                 authority == UV_CACHE ? UV_PERMANENT_TREE :
                                 (project_output(authority) || authority == TOOLCHAIN) ? OUTPUT_TREE : STANDARD_TREE;
    if (checked_dir(parent, 0, &begin) &&
        (authority != TRASH_CHILD || (begin.st_mode & 0777) == 0700) &&
        permanent_snapshot(fd, leaf, expected, &children, policy) &&
        ((authority != TOOLCHAIN && authority != XCODE_DIRECTORY) ||
         directory_evidence(authority, fd, parent, relative, expected->st_dev)) &&
        (checkout == -1 || verified_output(authority, checkout, parent, fd, leaf, expected->st_dev)) &&
        (authority != UV_CACHE || (lock && uv_lock_current(fd, lock))) &&
        (authority != GRADLE_CACHE || gradle_evidence(cache_home, parent, fd, leaf, expected->st_dev)) &&
        (!package_cache(authority) || package_evidence(cache_home, parent, authority, relative, expected)) &&
        checked_dir(parent, 0, &end) && unchanged(&begin, &end))
        status = quarantine_entry(parent, parent_path, leaf, fd, expected, children);
    free_tree(children);
    return status;
}

typedef int (*TrashDispatch)(const char *, char *, const struct stat *);
enum Disposition { TO_TRASH, PERMANENT };

// The package validator checks manifests and process mappings in Blood.
// Confirm that its lock still names the installer lock and the current
// link still names a different direct child. Never follow that symlink.
static int codex_release_guard(int releases, const char *base, int lock, const struct stat *target) {
    struct stat held, parent, ref, after;
    if (lock < 0 || !checked_item(lock, 0, 1, &held) || held.st_dev != target->st_dev ||
        flock(lock, LOCK_SH | LOCK_NB) || !at_path(releases, base)) return 0;
    int owner = openat(releases, "..", dir_flags);
    if (owner < 0) return 0;
    int ok = 0;
    char link[PATH_MAX];
    if (!checked_dir(owner, 0, &parent) || parent.st_dev != target->st_dev ||
        !still_named(owner, "install.lock", lock, &held) || !absent(owner, "install.lock.d") ||
        fstatat(owner, "current", &ref, AT_SYMLINK_NOFOLLOW) || !S_ISLNK(ref.st_mode) ||
        ref.st_nlink != 1 || ref.st_uid != geteuid()) goto done;
    ssize_t n = readlinkat(owner, "current", link, sizeof link);
    if (n <= 0 || (size_t)n >= sizeof link) goto done;
    link[n] = '\0';
    const char *name = !strncmp(link, "./", 2) ? link + 2 : link;
    if (!strncmp(name, "releases/", 9)) name += 9;
    else if (!strncmp(name, base, strlen(base)) && name[strlen(base)] == '/') name += strlen(base) + 1;
    else goto done;
    if (!codex_release_name(name)) goto done;
    int active = checked_child(releases, name, target->st_dev);
    if (active < 0) goto done;
    ok = !fstat(active, &after) && after.st_ino != target->st_ino &&
         marker(active, "codex-package.json", target->st_dev) && still_named(releases, name, active, &after) &&
         unchanged_link(owner, "current", &ref) &&
         !fstat(owner, &after) && unchanged(&parent, &after);
    if (close(active)) ok = 0;
done:
    return !close(owner) && ok;
}

// Editing a file within a day need not change the directory's timestamps.
// Check each file against one cutoff, including the flat history case.
static int retained_history(int fd, const struct stat *expected, uint64_t days) {
    struct timespec latest;
    if (!days || days > UINT32_MAX || clock_gettime(CLOCK_REALTIME, &latest) || latest.tv_sec <= 0) return 0;
    latest.tv_sec -= (int64_t)days * 86400;
    unsigned remaining = 250000;
    return snapshot_tree(fd, expected, NULL, 0, &remaining, STRICT_MARKERS, &latest);
}

static int move_in_home(int fd, const char *home, const char *path, uint64_t dev, uint64_t ino,
                        uint32_t generation, enum TrashAuthority authority, int checkout, uint64_t history_days,
                        int64_t *changed_secs, int64_t *changed_nanos,
                        enum Disposition disposition, TrashDispatch dispatch) {
    if (!home || !path || !changed_secs || !changed_nanos || *home != '/' ||
        strlen(path) >= PATH_MAX) return MOVE_REFUSED;
    size_t n = strlen(home);
    if (n <= 1 || n + sizeof "/.Trash" > PATH_MAX || strncmp(path, home, n) ||
        path[n] != '/') return MOVE_REFUSED;
    const char *relative = path + n + 1;
    const char *last = strrchr(relative, '/');
    if (!last || last == relative || !last[1]) return MOVE_REFUSED;
    int project = project_output(authority);
    if (!project && ((authority != CODEX_RELEASE && checkout != -1) ||
        !non_project_shape(authority, relative, disposition == TO_TRASH)))
        return MOVE_REFUSED;
    struct stat expected, st, named;
    int file = authority == INSTALLER || authority == HISTORY_FILE;
    if (authority == BREW_ENTRY) {
        if (fstat(fd, &st)) return MOVE_REFUSED;
        file = S_ISREG(st.st_mode);
    }
    if (!checked_item(fd, 0, file, &expected) || (uint32_t)expected.st_dev != dev ||
        expected.st_ino != ino || expected.st_gen != generation) return MOVE_REFUSED;

    int result = MOVE_REFUSED;
    struct UvLock lock = { .fd = -1, .to_trash = disposition == TO_TRASH };
    int root = open("/", dir_flags);
    if (root < 0) return result;
    if (!checked_dir(root, 1, &st)) { close(root); return result; }
    int user = walk_dirs(root, home + 1, expected.st_dev, 1, 0);
    if (user < 0) return result;
    char trash_path[PATH_MAX];
    memcpy(trash_path, home, n);
    memcpy(trash_path + n, "/.Trash", sizeof "/.Trash");
    int trash = walk_dirs(fcntl(user, F_DUPFD_CLOEXEC, 0), ".Trash", expected.st_dev, 0, 0);
    char parent_path[PATH_MAX];
    const char *leaf = last + 1;
    size_t parent_len = (size_t)(leaf - path - 1);
    memcpy(parent_path, path, parent_len);
    parent_path[parent_len] = '\0';
    int package = package_cache(authority);
    enum SnapshotPolicy tree = authority == BREW_CACHE || authority == BREW_ENTRY ? BREW_TRASH_TREE : PACKAGE_TREE;
    int cache_home = authority == GRADLE_CACHE || package ? fcntl(user, F_DUPFD_CLOEXEC, 0) : -1;
    int parent = walk_dirs(user, parent_path + n + 1, expected.st_dev, 0, project);
    if (trash < 0 || parent < 0 || fstat(trash, &st) || (st.st_mode & 0777) != 0700 ||
        (project && !verified_output(authority, checkout, parent, fd, leaf, expected.st_dev)) ||
        (authority == GRADLE_CACHE && !gradle_evidence(cache_home, parent, fd, leaf, expected.st_dev)) ||
        (!project && !file &&
         !directory_evidence(authority, fd, parent, relative, expected.st_dev)) ||
        ((authority == SESSION_DAY || authority == HISTORY_FILE) && !retained_history(fd, &expected, history_days)) ||
        (authority == CODEX_RELEASE &&
         (!marker(fd, "codex-package.json", expected.st_dev) ||
          !permanent_snapshot(fd, leaf, &expected, NULL, CODEX_TREE) ||
          !codex_release_guard(parent, parent_path, checkout, &expected))) ||
        (package && disposition == TO_TRASH &&
         !permanent_snapshot(fd, leaf, &expected, NULL, tree)) ||
        (package && !package_evidence(cache_home, parent, authority, relative, &expected)) ||
        !at_path(trash, trash_path) || !at_path(parent, parent_path) || !at_path(fd, path) ||
        fstatat(parent, leaf, &named, AT_SYMLINK_NOFOLLOW) || !unchanged(&expected, &named)) goto done;

    if (disposition != PERMANENT && (disposition != TO_TRASH || !dispatch)) goto done;
    if (authority == UV_CACHE) {
        int acquired = acquire_uv_lock(fd, &expected, &lock);
        if (acquired != MOVE_OK) { result = acquired; goto done; }
        if (disposition == TO_TRASH && !permanent_snapshot(fd, leaf, &expected, NULL, UV_TRASH_TREE)) goto done;
        if (!at_path(fd, path) || !at_path(parent, parent_path) || !at_path(trash, trash_path) ||
            fstatat(parent, leaf, &named, AT_SYMLINK_NOFOLLOW) || !unchanged(&expected, &named) ||
            !uv_lock_current(fd, &lock)) goto done;
    }
    if (disposition == PERMANENT) {
        result = shred_entry(parent, parent_path, leaf, fd, &expected, authority, checkout, &lock, cache_home, relative);
        goto done;
    }

    // NSFileManager resolves the path again. A same-account process can race
    // that lookup. Only accept a receipt matching the held object in .Trash.
    char receipt[PATH_MAX] = {0};
    int status = dispatch(path, receipt, &expected);
    if (status == MOVE_REFUSED) goto done;
    result = MOVE_UNKNOWN;
    if (authority == UV_CACHE && !uv_lock_current(fd, &lock)) goto done;
    if (authority == CODEX_RELEASE && !codex_release_guard(parent, parent_path, checkout, &expected)) goto done;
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
        fstat(fd, &st) || !same_item(&expected, &st) || !unchanged(&st, &named) ||
        (file && st.st_nlink != 1)) goto done;
    // A writer can hold a transcript open across the rename. The enclosing
    // day can keep its identity and timestamps while that transcript changes.
    // The move happened, so loss of retention evidence is an unknown outcome.
    if ((authority == SESSION_DAY || authority == HISTORY_FILE) &&
        (!retained_history(fd, &st, history_days) || !at_path(fd, receipt) ||
         fstatat(trash, receipt + prefix + 1, &named, AT_SYMLINK_NOFOLLOW) ||
         !unchanged(&st, &named))) goto done;
    *changed_secs = st.st_ctimespec.tv_sec;
    *changed_nanos = st.st_ctimespec.tv_nsec;
    result = MOVE_OK;
done:
    if (cache_home >= 0) close(cache_home);
    if (lock.fd >= 0) {
        (void)flock(lock.fd, LOCK_UN);
        close(lock.fd);
    }
    if (parent >= 0) close(parent);
    if (trash >= 0) close(trash);
    return result;
}

static int empty_in_home(int fd, const char *home, const char *path, uint64_t dev, uint64_t ino,
                         uint32_t generation, int trash_fd) {
    char trash_path[PATH_MAX];
    if (!home || !path || home[0] != '/' || !home[1] || strlen(path) >= PATH_MAX) return MOVE_REFUSED;
    int n = snprintf(trash_path, sizeof trash_path, "%s/.Trash", home);
    if (n <= 0 || n >= PATH_MAX || strncmp(path, trash_path, (size_t)n) || path[n] != '/' ||
        !removable_name(path + n + 1)) return MOVE_REFUSED;
    struct stat expected, held, st;
    if (!checked_dir(trash_fd, 0, &held) || (held.st_mode & 0777) != 0700 ||
        !at_path(trash_fd, trash_path) || fstat(fd, &expected) ||
        (uint32_t)expected.st_dev != dev || expected.st_dev != held.st_dev ||
        expected.st_ino != ino || expected.st_gen != generation || !at_path(fd, path)) return MOVE_REFUSED;
    int root = open("/", dir_flags);
    if (root < 0) return MOVE_REFUSED;
    if (!checked_dir(root, 1, &st)) { close(root); return MOVE_REFUSED; }
    int user = walk_dirs(root, home + 1, expected.st_dev, 1, 0);
    if (user < 0) return MOVE_REFUSED;
    int trash = walk_dirs(user, ".Trash", expected.st_dev, 0, 0);
    if (trash < 0) return MOVE_REFUSED;
    int result = MOVE_REFUSED;
    const char *leaf = path + n + 1;
    if (!fstat(trash, &st) && unchanged(&held, &st) && at_path(trash, trash_path) &&
        still_named(trash, leaf, fd, &expected))
        result = shred_entry(trash, trash_path, leaf, fd, &expected, TRASH_CHILD, -1, NULL, -1, NULL);
    close(trash);
    return result;
}
#endif

int32_t devtrim_trash_move(int32_t fd, const char *home, const char *path, uint64_t dev,
                           uint64_t ino, uint32_t generation, int32_t authority, int32_t checkout,
                           uint64_t history_days, int64_t *changed_secs,
                           int64_t *changed_nanos) {
#ifdef __APPLE__
    // Do not let an environment override turn a different tree into HOME.
    if (!devtrim_account_home(home)) return MOVE_REFUSED;
    return move_in_home(fd, home, path, dev, ino, generation, (enum TrashAuthority)authority, checkout,
                        history_days, changed_secs, changed_nanos,
                        TO_TRASH, foundation_move);
#else
    (void)fd; (void)home; (void)path; (void)dev; (void)ino; (void)generation;
    (void)authority; (void)checkout;
    (void)history_days; (void)changed_secs; (void)changed_nanos;
    return MOVE_UNSUPPORTED;
#endif
}

static int32_t permanent_preflight(int32_t fd, uint64_t dev, uint64_t ino, uint32_t generation,
                                   enum SnapshotPolicy policy) {
#ifdef __APPLE__
    struct stat expected;
    if (fstat(fd, &expected) || (uint32_t)expected.st_dev != dev ||
        expected.st_ino != ino || expected.st_gen != generation) return 0;
    if (policy == UV_PERMANENT_TREE || policy == UV_TRASH_TREE) {
        char path[PATH_MAX];
        static const char suffix[] = "/.cache/uv";
        if (!S_ISDIR(expected.st_mode) || fcntl(fd, F_GETPATH, path) ||
            strlen(path) < sizeof suffix || strcmp(path + strlen(path) - (sizeof suffix - 1), suffix)) return 0;
    }
    return permanent_snapshot(fd, NULL, &expected, NULL, policy);
#else
    (void)fd; (void)dev; (void)ino; (void)generation; (void)policy;
    return 0;
#endif
}

int32_t devtrim_permanent_preflight(int32_t fd, uint64_t dev, uint64_t ino, uint32_t generation) {
    return permanent_preflight(fd, dev, ino, generation, STANDARD_TREE);
}

int32_t devtrim_output_permanent_preflight(int32_t fd, uint64_t dev, uint64_t ino, uint32_t generation) {
    return permanent_preflight(fd, dev, ino, generation, OUTPUT_TREE);
}

int32_t devtrim_uv_permanent_preflight(int32_t fd, uint64_t dev, uint64_t ino, uint32_t generation) {
    return permanent_preflight(fd, dev, ino, generation, UV_PERMANENT_TREE);
}

int32_t devtrim_uv_trash_preflight(int32_t fd, uint64_t dev, uint64_t ino, uint32_t generation) {
    return permanent_preflight(fd, dev, ino, generation, UV_TRASH_TREE);
}

int32_t devtrim_shred(int32_t fd, const char *home, const char *path, uint64_t dev,
                      uint64_t ino, uint32_t generation, int32_t authority, int32_t checkout) {
#ifdef __APPLE__
    if (!devtrim_account_home(home)) return MOVE_REFUSED;
    int64_t secs, nanos;
    return move_in_home(fd, home, path, dev, ino, generation, (enum TrashAuthority)authority, checkout,
                        0, &secs, &nanos, PERMANENT, NULL);
#else
    (void)fd; (void)home; (void)path; (void)dev; (void)ino; (void)generation;
    (void)authority; (void)checkout;
    return MOVE_UNSUPPORTED;
#endif
}

int32_t devtrim_empty_entry(int32_t fd, const char *home, const char *path, uint64_t dev,
                            uint64_t ino, uint32_t generation, int32_t trash_fd) {
#ifdef __APPLE__
    if (!devtrim_account_home(home)) return MOVE_REFUSED;
    return empty_in_home(fd, home, path, dev, ino, generation, trash_fd);
#else
    (void)fd; (void)home; (void)path; (void)dev; (void)ino; (void)generation; (void)trash_fd;
    return MOVE_UNSUPPORTED;
#endif
}
