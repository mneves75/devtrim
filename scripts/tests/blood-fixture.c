// Compiled only in the temporary workspace from blood-guarded.py. The
// absolute home is baked into the executable. No runtime switch exists.
#include <stdio.h>

static int fixture_rename(const char *path, char *receipt, const struct stat *expected) {
    const char *leaf = strrchr(path, '/');
    struct stat named;
    if (!leaf || lstat(path, &named) || !unchanged(expected, &named)) return MOVE_REFUSED;
    int n = snprintf(receipt, PATH_MAX, "%s/.Trash%s", FIXTURE_HOME, leaf);
    if (n <= 0 || n >= PATH_MAX || renamex_np(path, receipt, RENAME_EXCL)) return MOVE_FAILED;
    // A lost receipt after a successful rename must never be retried.
    return !strcmp(leaf, "/mise") ? MOVE_UNKNOWN : MOVE_OK;
}

int32_t devtrim_trash_move(int32_t fd, const char *home, const char *path, uint64_t dev,
                           uint64_t ino, uint32_t generation, int64_t *seconds,
                           int64_t *nanos, int32_t kind) {
    if (!home || strcmp(home, FIXTURE_HOME)) return MOVE_REFUSED;
    return move_in_home(fd, home, path, dev, ino, generation, seconds, nanos, kind, fixture_rename);
}
