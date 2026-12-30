#include <stdint.h>
#include <sys/statvfs.h>
#ifdef __APPLE__
#include <sys/resource.h>
#endif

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
