// Included only by the disposable macOS build in blood-guarded.py.
static int fixture_home(const char *home) {
    struct stat st;
    return home && !strcmp(home, FIXTURE_HOME) && !lstat(home, &st) &&
           S_ISDIR(st.st_mode) && (uint64_t)st.st_dev == FIXTURE_DEVICE &&
           st.st_ino == FIXTURE_INODE;
}

static int fixture_rename(const char *path, char *receipt, const struct stat *expected) {
    (void)foundation_move;
    const char *leaf = strrchr(path, '/');
    struct stat named;
    if (!leaf || !fixture_home(FIXTURE_HOME) || lstat(path, &named) ||
        !unchanged(expected, &named)) return MOVE_REFUSED;
    int n = snprintf(receipt, PATH_MAX, "%s/.Trash%s", FIXTURE_HOME, leaf);
    if (n <= 0 || n >= PATH_MAX || renamex_np(path, receipt, RENAME_EXCL)) return MOVE_FAILED;
    // Let the PTY stop the batch after the OS move, before its receipt.
    for (int i = 0; i < 1000 && !access(FIXTURE_HOME "/hold", F_OK); ++i)
        usleep(10000);
    // Simulate a successful system call with no usable receipt. The real
    // post-move verification must classify this as unknown.
    if (!strcmp(leaf, "/mise")) receipt[0] = '\0';
    return MOVE_OK;
}
