// Private, per-probe Docker configuration. Never resolve an ambient config path.
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif
#include <stddef.h>
#include <stdint.h>
#ifdef __APPLE__
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/xattr.h>
#include <unistd.h>

extern int32_t devtrim_config_acl(int32_t fd);

#define TMP_BASE "/private/tmp"
#define PREFIX TMP_BASE "/devtrim-buildx."
#define TEMPLATE PREFIX "XXXXXX"
#define TAG "com.devtrim.buildx"
#define ALNUM "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
static const int flags = O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK;

static int at_path(int fd, const char *path) {
    char actual[PATH_MAX];
    return !fcntl(fd, F_GETPATH, actual) && !strcmp(path, actual);
}

static int temporary_parent(void) {
    int fd = open(TMP_BASE, flags);
    struct stat st;
    struct statfs fs;
    if (fd < 0) return -1;
    if (!fstat(fd, &st) && !st.st_uid && (st.st_mode & S_ISVTX) &&
        !fstatfs(fd, &fs) && (fs.f_flags & MNT_LOCAL) && !(fs.f_flags & MNT_IGNORE_OWNERSHIP) &&
        at_path(fd, TMP_BASE)) return fd;
    close(fd);
    return -1;
}

static int named(int parent, const char *name, int fd, mode_t mode) {
    struct stat base, held, entry;
    return !fstat(parent, &base) && !fstat(fd, &held) && held.st_dev == base.st_dev &&
           held.st_uid == geteuid() && (held.st_mode & 07777) == mode && !devtrim_config_acl(fd) &&
           !fstatat(parent, name, &entry, AT_SYMLINK_NOFOLLOW) &&
           entry.st_dev == held.st_dev && entry.st_ino == held.st_ino && entry.st_gen == held.st_gen &&
           entry.st_mode == held.st_mode && entry.st_uid == held.st_uid &&
           (mode == 0700 ? S_ISDIR(entry.st_mode) : S_ISREG(entry.st_mode) && entry.st_nlink == 1);
}

// Bind the original mkdtemp name to the inode without a process-wide registry.
static int bound(int tmp, int fd, const char *path) {
    char tag[sizeof TEMPLATE];
    return path && strlen(path) == sizeof TEMPLATE - 1 && !strncmp(path, PREFIX, sizeof PREFIX - 1) &&
           strspn(path + sizeof PREFIX - 1, ALNUM) == 6 && at_path(tmp, TMP_BASE) && at_path(fd, path) &&
           named(tmp, path + sizeof TMP_BASE, fd, 0700) &&
           fgetxattr(fd, TAG, tag, sizeof tag, 0, 0) == (ssize_t)sizeof tag && !memcmp(tag, path, sizeof tag);
}

static int config_child(int parent, const char *name, int create) {
    if (create && mkdirat(parent, name, 0700)) return -1;
    int fd = openat(parent, name, flags);
    if (fd < 0 || named(parent, name, fd, 0700)) return fd;
    close(fd);
    return -1;
}

// Buildx also writes activity and lock state. Preflight the complete private
// tree, then repeat each check before removing a direct child of the held fd.
static int sweep(int fd, const char *path, unsigned depth, unsigned *left, int remove_entries) {
    int copy = openat(fd, ".", flags);
    if (copy < 0) return 0;
    DIR *stream = fdopendir(copy);
    if (!stream) { close(copy); return 0; }
    struct stat base, st, now;
    int ok = 0;
    while (!fstat(fd, &base) && at_path(fd, path)) {
        errno = 0;
        struct dirent *entry = readdir(stream);
        if (!entry) { ok = !errno; break; }
        const char *name = entry->d_name;
        if (!strcmp(name, ".") || !strcmp(name, "..")) continue;
        if (!*left || fstatat(fd, name, &st, AT_SYMLINK_NOFOLLOW) || st.st_dev != base.st_dev ||
            st.st_uid != geteuid() || (st.st_mode & 0022)) break;
        --*left;
        int dir = S_ISDIR(st.st_mode);
        if (dir) {
            char next[PATH_MAX];
            int n = snprintf(next, sizeof next, "%s/%s", path, name);
            if (depth >= 8 || n <= 0 || n >= PATH_MAX) break;
            int child = openat(fd, name, flags);
            if (child < 0) break;
            int valid = !fstat(child, &now) && now.st_dev == st.st_dev && now.st_ino == st.st_ino &&
                        now.st_gen == st.st_gen && now.st_uid == st.st_uid && now.st_mode == st.st_mode &&
                        !devtrim_config_acl(child) && sweep(child, next, depth + 1, left, remove_entries);
            if (close(child) || !valid) break;
        } else if (!S_ISREG(st.st_mode) || st.st_nlink != 1) break;
        if (remove_entries && (!at_path(fd, path) || fstatat(fd, name, &now, AT_SYMLINK_NOFOLLOW) ||
            now.st_dev != st.st_dev || now.st_ino != st.st_ino || now.st_gen != st.st_gen ||
            now.st_uid != st.st_uid || now.st_mode != st.st_mode || (!dir && now.st_nlink != 1) ||
            unlinkat(fd, name, dir ? AT_REMOVEDIR : 0))) break;
        if (remove_entries) rewinddir(stream);
    }
    return !closedir(stream) && ok;
}

int32_t devtrim_buildx_close(int32_t fd, const char *path) {
    if (fd < 0 || fcntl(fd, F_GETFD) < 0) return -1;
    int tmp = temporary_parent();
    unsigned scan = 4096, clean = 4096;
    int ok = tmp >= 0 && bound(tmp, fd, path) && sweep(fd, path, 0, &scan, 0) &&
             bound(tmp, fd, path) && sweep(fd, path, 0, &clean, 1) && bound(tmp, fd, path) &&
             !unlinkat(tmp, path + sizeof TMP_BASE, AT_REMOVEDIR);
    if (tmp >= 0 && close(tmp)) ok = 0;
    return !close(fd) && ok ? 0 : -1;
}

int32_t devtrim_buildx_open(uint8_t *out, size_t capacity) {
    char path[] = TEMPLATE;
    if (!out || capacity < sizeof path) return -1;
    int tmp = temporary_parent();
    if (tmp < 0) return -1;
    if (!mkdtemp(path)) { close(tmp); return -1; }
    const char *leaf = path + sizeof TMP_BASE;
    int fd = config_child(tmp, leaf, 0);
    if (fd < 0) { close(tmp); return -1; }
    if (fsetxattr(fd, TAG, path, sizeof path, 0, XATTR_CREATE) || !bound(tmp, fd, path)) {
        if (at_path(fd, path) && named(tmp, leaf, fd, 0700)) unlinkat(tmp, leaf, AT_REMOVEDIR);
        close(fd); close(tmp); return -1;
    }
    int buildx = config_child(fd, "buildx", 1);
    int instances = buildx < 0 ? -1 : config_child(buildx, "instances", 1);
    int ok = instances >= 0 && bound(tmp, fd, path);
    if (instances >= 0 && close(instances)) ok = 0;
    if (buildx >= 0 && close(buildx)) ok = 0;
    if (close(tmp) || !ok) { devtrim_buildx_close(fd, path); return -1; }
    memcpy(out, path, sizeof path);
    return fd;
}

int32_t devtrim_buildx_write(int32_t fd, const char *name, const char *json) {
    char path[PATH_MAX];
    if (!name || !json || strnlen(name, 129) > 128 || (*name && !strchr(ALNUM, *name)) ||
        name[strspn(name, ALNUM "._-")] ||
        fcntl(fd, F_GETPATH, path)) return -1;
    int tmp = temporary_parent();
    if (tmp < 0) return -1;
    int buildx = -1, instances = -1, file = -1, ok = 0;
    if (!bound(tmp, fd, path)) goto done;
    if (*name) {
        buildx = config_child(fd, "buildx", 0);
        if (buildx < 0 || (instances = config_child(buildx, "instances", 0)) < 0) goto done;
    }
    int parent = *name ? instances : fd;
    const char *leaf = *name ? name : "config.json";
    file = openat(parent, leaf, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
    if (file < 0 || !named(parent, leaf, file, 0600)) goto done;
    size_t left = strlen(json);
    while (left) {
        ssize_t n = write(file, json, left);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) goto done;
        left -= (size_t)n;
        json += n;
    }
    ok = named(parent, leaf, file, 0600) && bound(tmp, fd, path) &&
         (!*name || (named(fd, "buildx", buildx, 0700) && named(buildx, "instances", instances, 0700)));
done:
    if (file >= 0 && close(file)) ok = 0;
    if (instances >= 0 && close(instances)) ok = 0;
    if (buildx >= 0 && close(buildx)) ok = 0;
    return !close(tmp) && ok ? 0 : -1;
}
#else
int32_t devtrim_buildx_open(uint8_t *out, size_t capacity) { (void)out; (void)capacity; return -1; }
int32_t devtrim_buildx_write(int32_t fd, const char *name, const char *json) {
    (void)fd; (void)name; (void)json; return -1;
}
int32_t devtrim_buildx_close(int32_t fd, const char *path) { (void)fd; (void)path; return -1; }
#endif
