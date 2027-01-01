#include <errno.h>
#include <fcntl.h>
#include <stddef.h>
#include <string.h>
#include <unistd.h>
#include <pwd.h>
#include <stdint.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#ifdef __APPLE__
#include <sys/acl.h>
#include <sys/mount.h>
#include <sys/resource.h>
#elif defined(__linux__)
#include <sys/xattr.h>
#endif

int32_t devtrim_docker_socket(int32_t fd, uint64_t dev, uint64_t ino, int64_t sec, int64_t nsec) {
#ifdef __APPLE__
    struct stat st;
    return fstatat(fd, "docker.sock", &st, AT_SYMLINK_NOFOLLOW) ||
           !S_ISSOCK(st.st_mode) || st.st_uid != geteuid() ||
           (uint64_t)st.st_dev != dev || st.st_ino != ino ||
           st.st_ctimespec.tv_sec != sec || st.st_ctimespec.tv_nsec != nsec;
#else
    (void)fd; (void)dev; (void)ino; (void)sec; (void)nsec;
    return -1;
#endif
}

int32_t devtrim_account_home(const char *home) {
#ifdef __APPLE__
    struct passwd user, *found = NULL;
    char buffer[16384];
    uid_t uid = getuid();
    return uid && uid == geteuid() && home && !strncmp(home, "/Users/", 7) &&
           home[7] && !strchr(home + 7, '/') &&
           !getpwuid_r(uid, &user, buffer, sizeof buffer, &found) &&
           found && found->pw_dir && !strcmp(found->pw_dir, home);
#else
    (void)home;
    return 0;
#endif
}

// Homebrew's shared directories on macOS are writable by the admin group.
// Metadata discovery only. No helper is executed through such a directory.
int32_t devtrim_homebrew_parent(int32_t fd) {
#ifdef __APPLE__
    struct stat st;
    struct statfs fs;
    return !fstat(fd, &st) && S_ISDIR(st.st_mode) && st.st_gid == 80 &&
           !fstatfs(fd, &fs) && (fs.f_flags & MNT_LOCAL) && !(fs.f_flags & MNT_IGNORE_OWNERSHIP);
#else
    (void)fd;
    return 0;
#endif
}

// Darwin's inode generation is part of the v1 preview digest. Never reopen a path here.
int64_t devtrim_plan_generation(int32_t fd) {
    struct stat st;
    if (fstat(fd, &st) != 0 || !(S_ISDIR(st.st_mode) || S_ISREG(st.st_mode))) return -1;
#ifdef __APPLE__
    return st.st_gen;
#else
    return 0;
#endif
}

// Query the pinned descriptor. Only deny-only ACLs are safe on macOS.
int32_t devtrim_config_acl(int32_t fd) {
#ifdef __APPLE__
    acl_t acl;
    do {
        acl = acl_get_fd_np(fd, ACL_TYPE_EXTENDED);
    } while (!acl && errno == EINTR);
    if (!acl) return errno == ENOENT ? 0 : -1;

    int result = -1;
    acl_entry_t entry;
    for (int pos = ACL_FIRST_ENTRY; ; pos = ACL_NEXT_ENTRY) {
        if (acl_get_entry(acl, pos, &entry) != 0) {
            // Darwin signals end of entries with EINVAL.
            if (errno == EINVAL) result = 0;
            break;
        }
        acl_tag_t tag;
        if (acl_get_tag_type(entry, &tag) != 0) break;
        if (tag != ACL_EXTENDED_DENY) {
            result = 1;
            break;
        }
    }
    acl_free(acl);
    return result;
#elif defined(__linux__)
    if (fgetxattr(fd, "system.posix_acl_access", NULL, 0) >= 0) return 1;
    return errno == ENODATA || errno == ENOTSUP ? 0 : -1;
#else
    (void)fd;
    return -1;
#endif
}

// On a noowners mount every local user can appear to own the same 0600 file.
int32_t devtrim_check_ownership(int32_t fd) {
#ifdef __APPLE__
    struct statfs volume;
    if (fstatfs(fd, &volume) != 0 || (volume.f_flags & MNT_IGNORE_OWNERSHIP))
        return -1;
#else
    (void)fd;
#endif
    return 0;
}

// Set the policy before any worker starts. Listing an evicted directory
// could otherwise cause File Provider to download it.
int32_t devtrim_metadata_only(void) {
#ifdef __APPLE__
    if (setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                       IOPOL_SCOPE_PROCESS, IOPOL_MATERIALIZE_DATALESS_FILES_OFF))
        return -1;
    if (getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                       IOPOL_SCOPE_PROCESS) != IOPOL_MATERIALIZE_DATALESS_FILES_OFF)
        return -1;
#endif
    return 0;
}

int32_t devtrim_space(const char *path, uint64_t *size, uint64_t *blocks,
                      uint64_t *available) {
    struct statvfs info;
    if (statvfs(path, &info) != 0) {
        return -1;
    }
    *size = info.f_frsize;
    *blocks = info.f_blocks;
    *available = info.f_bavail;
    return 0;
}
