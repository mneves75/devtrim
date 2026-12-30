#include <stdint.h>
#include <sys/statvfs.h>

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
