// Read-only companion to src/liveness.rs::build_folders. No process names,
// argument strings or working directories cross the ABI.
#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#elif defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/stat.h>
#include <unistd.h>
#ifdef __APPLE__
#include <fcntl.h>
#include <limits.h>
#include <libproc.h>
#include <sys/proc.h>
#include <sys/sysctl.h>
#elif defined(__linux__)
#include <dirent.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <sys/vfs.h>
#include <linux/magic.h>
#endif

#if defined(__APPLE__) || defined(__linux__)
static int build_name(const char *path) {
    static const char *const tools[] = {
        "Python", "bun", "cargo", "claude", "cmake", "codex", "deno", "go",
        "gradle", "java", "make", "ninja", "node", "npm", "pnpm", "rust-analyzer",
        "rustc", "swift", "swift-build", "swift-frontend", "swift-package", "swiftc",
        "xcodebuild", "yarn"
    };
    const char *slash = strrchr(path, '/');
    const char *name = slash ? slash + 1 : path;
    if (!*name || !strncmp(name, "python", 6)) return 1;
    for (size_t i = 0; i < sizeof tools / sizeof *tools; i++)
        if (!strcmp(name, tools[i])) return 1;
    for (int i = 0; i < 3; i++) {
        size_t digits = strspn(name, "0123456789");
        if (!digits) return 0;
        name += digits;
        if (i < 2 && *name++ != '.') return 0;
    }
    return !*name || (*name == '-' && name[1]);
}

static int same_folder(const struct stat *a, const struct stat *b) {
    return a->st_dev == b->st_dev && a->st_ino == b->st_ino;
}

// Check the kernel name first, then walk ancestors by identity to catch aliases.
static int occupied(const struct stat *target, const char *root, char *path,
                    dev_t device, ino_t inode) {
    if (device == target->st_dev && inode == target->st_ino) return 1;
    if (*path != '/' || !inode) return -1;
    size_t len = strlen(root);
    if (!strncasecmp(path, root, len) && (!path[len] || path[len] == '/')) return 1;
    struct stat here;
    int missing = 0;
    if (lstat(path, &here)) {
#ifdef __APPLE__
        // crates/processes::held: a tool may stay in a deleted directory.
        // vip_path can drop leading components at 1023 - 765 bytes. Only
        // a shorter kernel name is conclusive without a live inode match.
        if (errno != ENOENT || strlen(path) >= 1023 - 765) return -1;
        missing = 1;
#else
        return -1;
#endif
    } else if (!S_ISDIR(here.st_mode) || here.st_dev != device || here.st_ino != inode) {
        return -1;
    }
    for (;;) {
        char *slash = strrchr(path, '/');
        if (!slash || slash == path) return 0;
        *slash = 0;
        if (lstat(path, &here)) {
            // A removed tree can have several missing components. Once a
            // live ancestor is found, any later gap is an inconsistent walk.
            if (missing && errno == ENOENT) continue;
            return -1;
        }
        missing = 0;
        if (!S_ISDIR(here.st_mode)) return -1;
        if (same_folder(target, &here)) return 1;
    }
}
#endif

#ifdef __APPLE__
enum apple_probe { BUILD_FOLDER, XCODE_GLOBAL, GRADLE_GLOBAL };
enum { ARG_CAP = 1024 * 1024 };

static int xcode_name(const char *path) {
    const char *slash = strrchr(path, '/');
    const char *name = slash ? slash + 1 : path;
    return !*name || !strcmp(name, "SWBBuildService") || !strcmp(name, "XCBBuildService") ||
           !strcmp(name, "Xcode") || !strcmp(name, "xcodebuild");
}

// A renamed wrapper jar need not mention Gradle. Without reading the jar
// itself, withhold the preview for any Java launcher.
static int gradle_name(const char *path) {
    const char *slash = strrchr(path, '/');
    const char *name = slash ? slash + 1 : path;
    return !*name || !strcasecmp(name, "java") || !strcasecmp(name, "gradle") ||
           !strcasecmp(name, "gradlew");
}

static int gradle_arg(const char *arg) {
    const char *slash = strrchr(arg, '/');
    return strstr(arg, "org.gradle.") || !strcasecmp(slash ? slash + 1 : arg, "gradle-wrapper.jar");
}

// Shared with codex_release.c. Follow liveness::settled after a probe gave no
// answer. A process gives none while it starts a program or exits, which is
// soon over. One that runs as another user, as ps and sudo do from their
// start, has left the list. Return 1 to ask again, 0 once it is gone and -1
// when it stays unreadable for about a second. Never repeat a write.
int devtrim_ask_again(pid_t pid, int attempt);
int devtrim_ask_again(pid_t pid, int attempt) {
    const int cap = 65536 * (int)sizeof(pid_t);
    pid_t *pids = malloc((size_t)cap);
    if (!pids) return -1;
    int n = proc_listpids(PROC_UID_ONLY, geteuid(), pids, cap);
    int result = n > 0 && n < cap && !(n % (int)sizeof(pid_t)) ? 0 : -1;
    for (int i = 0; !result && i < n / (int)sizeof(pid_t); i++) result = pids[i] == pid;
    free(pids);
    return result == 1 && (attempt >= 100 || usleep(10000)) ? -1 : result;
}

// A failed query is -1, a possible match. Only the folder probe can then
// disambiguate by CWD. Stop after argc even when the block has a suffix.
static int apple_tool(pid_t pid, const struct proc_bsdinfo *info, char *args,
                      enum apple_probe probe) {
    int (*matches)(const char *) = probe == BUILD_FOLDER ? build_name :
                                   probe == XCODE_GLOBAL ? xcode_name : gradle_name;
    const char *name = info->pbi_name[0] ? (const char *)info->pbi_name : (const char *)info->pbi_comm;
    if (matches(name)) return 1;
    if (probe == GRADLE_GLOBAL && info->pbi_comm[0] && gradle_name((const char *)info->pbi_comm)) return 1;
    int mib[] = { CTL_KERN, KERN_PROCARGS2, pid };
    size_t size = ARG_CAP;
    if (sysctl(mib, 3, args, &size, NULL, 0) || size <= sizeof(int) || size >= ARG_CAP) return -1;
    int count;
    memcpy(&count, args, sizeof count);
    if (count < 1) return -1;
    char *exec = args + sizeof count, *end = args + size;
    char *next = memchr(exec, 0, (size_t)(end - exec));
    if (!next) return -1;
    if (matches(exec)) return 1;
    while (next < end && !*next) next++;
    if ((size_t)count > (size_t)(end - next)) return -1;
    for (int i = 0; i < count; i++) {
        if (next == end) return -1;
        const char *arg = next;
        next = memchr(arg, 0, (size_t)(end - arg));
        if (!next) return -1;
        if (i == 0 && matches(arg)) return 1;
        if (probe != GRADLE_GLOBAL) return 0;
        if (gradle_arg(arg)) return 1;
        next++;
    }
    return 0;
}

static int apple_process(pid_t pid, char *args, enum apple_probe probe,
                         const struct stat *target, const char *root) {
    struct proc_bsdinfo info = {0}, after = {0};
    errno = 0;
    int n = proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof info);
    if (n != (int)sizeof info) return n <= 0 && errno == ESRCH ? 0 : -1;
    if (info.pbi_uid != geteuid() || info.pbi_pid != (uint32_t)pid) return -1;
    if (info.pbi_status == SZOMB) return 0;
    if (!memchr(info.pbi_name, 0, sizeof info.pbi_name) ||
        !memchr(info.pbi_comm, 0, sizeof info.pbi_comm)) return -1;
    int result = 0;
    // A CWD outside DerivedData or Gradle's cache cannot rule out a writer.
    int tool = apple_tool(pid, &info, args, probe);
    if (tool) {
        if (probe != BUILD_FOLDER) return tool;
        struct proc_vnodepathinfo dirs = {0};
        n = proc_pidinfo(pid, PROC_PIDVNODEPATHINFO, 0, &dirs, sizeof dirs);
        if (n != (int)sizeof dirs) return -1;
        char *path = (char *)dirs.pvi_cdir.vip_path;
        if (!memchr(path, 0, sizeof dirs.pvi_cdir.vip_path)) return -1;
        result = occupied(target, root, path, (dev_t)dirs.pvi_cdir.vip_vi.vi_stat.vst_dev,
                          (ino_t)dirs.pvi_cdir.vip_vi.vi_stat.vst_ino);
    }
    n = proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &after, sizeof after);
    if (n != (int)sizeof after || after.pbi_pid != info.pbi_pid || after.pbi_uid != info.pbi_uid ||
        after.pbi_start_tvsec != info.pbi_start_tvsec ||
        after.pbi_start_tvusec != info.pbi_start_tvusec ||
        memcmp(after.pbi_name, info.pbi_name, sizeof info.pbi_name) ||
        memcmp(after.pbi_comm, info.pbi_comm, sizeof info.pbi_comm)) return -1;
    // The process held still, so asking again cannot resolve its folder.
    return result < 0 ? -2 : result;
}

static int apple_scan(enum apple_probe probe, const struct stat *target, const char *root) {
    const int cap = 65536 * (int)sizeof(pid_t);
    pid_t *pids = malloc((size_t)cap);
    char *args = malloc(ARG_CAP);
    int result = -1, saw_self = 0;
    if (!pids || !args) goto done;
    int n = proc_listpids(PROC_UID_ONLY, geteuid(), pids, cap);
    if (n <= 0 || n >= cap || n % (int)sizeof(pid_t)) goto done;
    for (int i = 0; i < n / (int)sizeof(pid_t); i++) {
        if (pids[i] == getpid()) { saw_self = 1; continue; }
        if (pids[i] <= 0) { result = -1; goto done; }
        for (int attempt = 0; (result = apple_process(pids[i], args, probe, target, root)) == -1; attempt++)
            if ((result = devtrim_ask_again(pids[i], attempt)) <= 0) break;
        if (result) goto done;
    }
    result = saw_self ? 0 : -1;
done:
    if (args) {
        volatile unsigned char *bytes = (volatile unsigned char *)args;
        for (size_t i = 0; i < ARG_CAP; i++) bytes[i] = 0;
    }
    free(args);
    free(pids);
    return result < 0 ? -1 : result;
}

static int build_scan(const struct stat *target, const char *root) {
    return apple_scan(BUILD_FOLDER, target, root);
}
#elif defined(__linux__)
static ssize_t proc_text(int fd, const char *name, char *out, size_t cap) {
    int f = openat(fd, name, O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    if (f < 0) return -1;
    ssize_t size = read(f, out, cap - 1);
    close(f);
    if (size > 0) out[size] = 0;
    return size;
}

static int linux_process(int fd, const struct stat *target, const char *root) {
    char data[8192], exe[PATH_MAX + 1], cwd[PATH_MAX + 1];
    if (proc_text(fd, "status", data, sizeof data) <= 0) return -1;
    const char *uid = strstr(data, "\nUid:");
    const char *state = strstr(data, "\nState:");
    unsigned real, effective;
    if (!uid || !state || sscanf(uid, "\nUid: %u %u", &real, &effective) != 2) return -1;
    if (effective != geteuid() || state[7 + strspn(state + 7, " \t")] == 'Z') return 0;
    ssize_t size = readlinkat(fd, "exe", exe, PATH_MAX);
    int possible = size <= 0 || size == PATH_MAX;
    if (!possible) {
        exe[size] = 0;
        possible = build_name(exe);
    }
    if (!possible) {
        size = proc_text(fd, "comm", data, sizeof data);
        if (size <= 1 || data[size - 1] != '\n') possible = 1;
        else { data[size - 1] = 0; possible = build_name(data); }
    }
    if (!possible) {
        size = proc_text(fd, "cmdline", data, sizeof data);
        possible = size <= 0 || !memchr(data, 0, (size_t)size) || build_name(data);
    }
    if (!possible) return 0;
    struct stat st;
    if (fstatat(fd, "cwd", &st, 0) || !S_ISDIR(st.st_mode)) return -1;
    size = readlinkat(fd, "cwd", cwd, PATH_MAX);
    if (size <= 0 || size >= PATH_MAX) return -1;
    cwd[size] = 0;
    return occupied(target, root, cwd, st.st_dev, st.st_ino);
}

static int build_scan(const struct stat *target, const char *root) {
    DIR *dir = opendir("/proc");
    if (!dir) return -1;
    int base = dirfd(dir), result = -1, saw_self = 0;
    struct statfs fs;
    if (fstatfs(base, &fs) || fs.f_type != PROC_SUPER_MAGIC) goto done;
    for (;;) {
        errno = 0;
        struct dirent *entry = readdir(dir);
        if (!entry) { result = !errno && saw_self ? 0 : -1; break; }
        if (entry->d_name[strspn(entry->d_name, "0123456789")]) continue;
        if (strtol(entry->d_name, NULL, 10) == getpid()) { saw_self = 1; continue; }
        // Pin the process directory so a recycled PID cannot redirect later reads.
        int fd = openat(base, entry->d_name, O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_RDONLY);
        if (fd < 0) {
            if (errno == ENOENT) continue;
            result = -1;
            break;
        }
        result = linux_process(fd, target, root);
        close(fd);
        if (result) break;
    }
done:
    closedir(dir);
    return result;
}
#endif

int32_t devtrim_xcode_busy(void) {
#ifdef __APPLE__
    return apple_scan(XCODE_GLOBAL, NULL, NULL);
#else
    return -1;
#endif
}

int32_t devtrim_gradle_busy(void) {
#ifdef __APPLE__
    return apple_scan(GRADLE_GLOBAL, NULL, NULL);
#else
    return -1;
#endif
}

int32_t devtrim_build_busy(int32_t fd, const char *root) {
#if defined(__APPLE__) || defined(__linux__)
    struct stat target, named;
    if (!root || *root != '/' || fstat(fd, &target) || !S_ISDIR(target.st_mode) ||
        lstat(root, &named) || !same_folder(&target, &named)) return -1;
#ifdef __APPLE__
    // Use the kernel's spelling on both sides, including APFS firmlinks.
    char canonical[PATH_MAX], after[PATH_MAX];
    if (fcntl(fd, F_GETPATH, canonical) < 0 || *canonical != '/' ||
        lstat(canonical, &named) || !same_folder(&target, &named)) return -1;
    int result = build_scan(&target, canonical);
    if (fcntl(fd, F_GETPATH, after) < 0 || strcmp(canonical, after)) return -1;
#else
    int result = build_scan(&target, root);
#endif
    if (lstat(root, &named) || !same_folder(&target, &named)) return -1;
    return result;
#else
    (void)fd;
    (void)root;
    return -1;
#endif
}
