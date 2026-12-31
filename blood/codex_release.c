// Read-only counterpart of crates/processes::mapped and liveness::inside.
// Neither the process list nor names of mapped files cross the ABI.
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif
#include <stdint.h>
#ifdef __APPLE__
#include <errno.h>
#include <fcntl.h>
#include <libproc.h>
#include <stdlib.h>
#include <string.h>
#include <sys/param.h>
#include <sys/proc.h>
#include <sys/stat.h>
#include <unistd.h>

enum { MAPPING_CHANGED = -2 };

static int codex_process(pid_t pid, const char *root, dev_t device) {
    struct proc_bsdinfo before = {0}, after = {0};
    errno = 0;
    int n = proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &before, sizeof before);
    if (n != (int)sizeof before) return n <= 0 && errno == ESRCH ? 0 : -1;
    if (before.pbi_pid != (uint32_t)pid || before.pbi_uid != geteuid()) return -1;
    if (before.pbi_status == SZOMB) return 0;

    uint64_t address = 0;
    size_t length = strlen(root);
    int named = 0;
    for (;;) {
        // PROC_PIDREGIONPATHINFO2 asks for file-backed mappings only.
        struct proc_regionwithpathinfo region = {0};
        errno = 0;
        n = proc_pidinfo(pid, 22, address, &region, sizeof region);
        if (n <= 0 && errno == EINVAL) break;
        if (n != (int)sizeof region) return n <= 0 && errno == ESRCH ? 0 : -1;
        uint64_t start = region.prp_prinfo.pri_address, size = region.prp_prinfo.pri_size;
        if (size > UINT64_MAX - start || start + size <= address) return -1;
        address = start + size;
        const struct vnode_info_path *file = &region.prp_vip;
        const char *path = (const char *)file->vip_path;
        const char *end = memchr(path, 0, sizeof file->vip_path);
        if (!end) return -1;
        dev_t dev = (dev_t)file->vip_vi.vi_stat.vst_dev;
        ino_t ino = (ino_t)file->vip_vi.vi_stat.vst_ino;
        // Long paths can lose a leading component in the kernel buffer.
        struct stat st;
        if (*path != '/' || (end - path >= 1023 - 765 &&
            (lstat(path, &st) || st.st_dev != dev || st.st_ino != ino))) {
            if (dev == device && ino && file->vip_vi.vi_stat.vst_nlink) return -1;
            continue;
        }
        named = 1;
        if (!strncmp(path, root, length) && (path[length] == '/' || !path[length])) return 1;
    }
    errno = 0;
    n = proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &after, sizeof after);
    if (n != (int)sizeof after) return n <= 0 && errno == ESRCH ? 0 : -1;
    if (!named || before.pbi_uid != after.pbi_uid || before.pbi_pid != after.pbi_pid ||
        before.pbi_start_tvsec != after.pbi_start_tvsec ||
        before.pbi_start_tvusec != after.pbi_start_tvusec ||
        memcmp(before.pbi_name, after.pbi_name, sizeof before.pbi_name)) return MAPPING_CHANGED;
    return 0;
}

// Like liveness::settled, resample a process caught starting or exiting.
// A positive match or a failed kernel read is final. Never repeat a write.
static int settled_mapping(pid_t pid, const char *root, dev_t device) {
    for (int attempt = 0; attempt < 3; ++attempt) {
        int result = codex_process(pid, root, device);
        if (result != MAPPING_CHANGED) return result;
        if (attempt == 2 || usleep(10000)) break;
    }
    return -1;
}
#endif

int32_t devtrim_codex_mapped(int32_t fd) {
#ifdef __APPLE__
    char root[MAXPATHLEN], after[MAXPATHLEN];
    struct stat st;
    if (fstat(fd, &st) || !S_ISDIR(st.st_mode) || fcntl(fd, F_GETPATH, root) < 0 ||
        !memchr(root, 0, sizeof root) || root[0] != '/') return -1;
    const int capacity = 65536 * (int)sizeof(pid_t);
    pid_t *pids = malloc((size_t)capacity);
    if (!pids) return -1;
    int count = proc_listpids(PROC_UID_ONLY, geteuid(), pids, capacity);
    int self = 0, result = -1;
    if (count > 0 && count < capacity && !(count % (int)sizeof(pid_t))) {
        for (int i = 0; i < count / (int)sizeof(pid_t); i++) {
            if (pids[i] <= 0) { result = -1; break; }
            if (pids[i] == getpid()) self = 1;
            result = settled_mapping(pids[i], root, st.st_dev);
            if (result) break;
        }
    }
    free(pids);
    if (!result && (!self || fcntl(fd, F_GETPATH, after) < 0 ||
                    !memchr(after, 0, sizeof after) || strcmp(root, after))) return -1;
    return result;
#else
    (void)fd;
    return -1;
#endif
}
