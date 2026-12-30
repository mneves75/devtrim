// CI-only exercise of the production Foundation call on a private image.
// The shipping home gate and its allowlist remain unchanged.
#include "../../blood/trash_move.c"
#include <stdio.h>
#include <stdlib.h>

#define REQUIRE(test) do { \
    if (!(test)) { \
        fprintf(stderr, "Foundation control failed at line %d: %s (errno %d)\n", \
                __LINE__, #test, errno); \
        exit(EXIT_FAILURE); \
    } \
} while (0)

static void require_env(const char *key, const char *expected) {
    const char *value = getenv(key);
    REQUIRE(value && !strcmp(value, expected));
}

static void join(char out[PATH_MAX], const char *dir, const char *name) {
    int n = snprintf(out, PATH_MAX, "%s/%s", dir, name);
    REQUIRE(n > 0 && n < PATH_MAX);
}

static int fixture_volume(const char *root) {
    const char prefix[] = "/private/tmp/devtrim-foundation.";
    REQUIRE(!strncmp(root, prefix, sizeof prefix - 1));
    const char *suffix = root + sizeof prefix - 1;
    REQUIRE(strlen(suffix) == 8 + strlen("/volume") && !strcmp(suffix + 8, "/volume"));
    REQUIRE(!memchr(suffix, '/', 8));
    char parent[PATH_MAX], home[PATH_MAX], guard[PATH_MAX];
    memcpy(parent, root, sizeof prefix - 1 + 8);
    parent[sizeof prefix - 1 + 8] = '\0';
    join(home, root, "profile");
    require_env("HOME", home);
    join(guard, parent, "guard");
    struct stat gate, outer, inner;
    REQUIRE(!lstat(guard, &gate) && S_ISREG(gate.st_mode) && gate.st_uid == geteuid());
    REQUIRE((gate.st_mode & 0777) == 0600 && gate.st_nlink == 1);
    // A direct invocation without the sandbox must fail before invoking Foundation.
    REQUIRE(open(guard, O_WRONLY | O_NOFOLLOW) == -1 && errno == EPERM);
    REQUIRE(!lstat(parent, &outer) && S_ISDIR(outer.st_mode) && outer.st_uid == geteuid());
    REQUIRE((outer.st_mode & 0777) == 0700);
    int volume = open(root, dir_flags);
    struct statfs fs;
    REQUIRE(volume >= 0 && at_path(volume, root) && !fstatfs(volume, &fs));
    REQUIRE(!strcmp(fs.f_mntonname, root) && !strcmp(fs.f_fstypename, "apfs"));
    REQUIRE(!fstat(volume, &inner) && outer.st_dev != inner.st_dev);
    REQUIRE(!mkdirat(volume, "profile", 0700) && !mkdirat(volume, "tmp", 0700));
    return volume;
}

struct proof {
    int fd;
    char path[PATH_MAX];
    struct stat original;
};

static void verify_receipt(const struct proof *item, int bin, const char *trash) {
    size_t n = strlen(trash);
    REQUIRE(!strncmp(item->path, trash, n) && item->path[n] == '/');
    const char *leaf = item->path + n + 1;
    REQUIRE(*leaf && !strchr(leaf, '/') && strcmp(leaf, ".") && strcmp(leaf, ".."));
    struct stat named, held;
    REQUIRE(at_path(bin, trash) && !fstatat(bin, leaf, &named, AT_SYMLINK_NOFOLLOW));
    REQUIRE(!fstat(item->fd, &held));
    REQUIRE(same_item(&item->original, &held) && unchanged(&held, &named));
    REQUIRE(at_path(item->fd, item->path));
    int data = openat(item->fd, "fixture", O_RDONLY | O_NOFOLLOW);
    char marker = 0;
    REQUIRE(data >= 0 && read(data, &marker, 1) == 1 && marker == 'x');
    REQUIRE(!close(data));
}

static void move_one(id manager, const char *source, int bin, const char *trash, struct proof *item) {
    REQUIRE(!mkdir(source, 0700));
    item->fd = open(source, dir_flags);
    REQUIRE(item->fd >= 0 && at_path(item->fd, source));
    int data = openat(item->fd, "fixture", O_WRONLY | O_NOFOLLOW | O_CREAT | O_EXCL, 0600);
    REQUIRE(data >= 0 && write(data, "x", 1) == 1 && !close(data));
    REQUIRE(!fstat(item->fd, &item->original));
    id url = ((id (*)(id, SEL, const char *, BOOL, id))objc_msgSend)(
        (id)objc_getClass("NSURL"), sel_registerName("fileURLWithFileSystemRepresentation:isDirectory:relativeToURL:"),
        source, YES, nil);
    char resolved[PATH_MAX];
    REQUIRE(url && url_path(url, resolved) && !strcmp(source, resolved));
    int status = foundation_dispatch(manager, url, item->path);
    REQUIRE(status == MOVE_OK);
    struct stat st;
    REQUIRE(lstat(source, &st) == -1 && errno == ENOENT);
    verify_receipt(item, bin, trash);
}

int main(int argc, char **argv) {
    REQUIRE(argc == 2 && getuid() && getuid() == geteuid());
    require_env("GITHUB_ACTIONS", "true");
    require_env("DEVTRIM_RUNNER_ENVIRONMENT", "github-hosted");
    require_env("RUNNER_OS", "macOS");
    require_env("RUNNER_ARCH", "ARM64");
    int volume = fixture_volume(argv[1]);
    char common[PATH_MAX], trash[PATH_MAX], source[PATH_MAX], uid[32];
    snprintf(uid, sizeof uid, "%u", (unsigned)getuid());
    join(common, argv[1], ".Trashes");
    join(trash, common, uid);
    join(source, argv[1], "profile/collision");
    REQUIRE(!mkdirat(volume, ".Trashes", 0700) || errno == EEXIST);
    int shared = openat(volume, ".Trashes", dir_flags);
    REQUIRE(shared >= 0 && at_path(shared, common));
    REQUIRE(!mkdirat(shared, uid, 0700) || errno == EEXIST);
    int bin = openat(shared, uid, dir_flags);
    struct stat st;
    REQUIRE(bin >= 0 && at_path(bin, trash) && !fstat(bin, &st) && st.st_uid == geteuid());

    id pool = send_id((id)objc_getClass("NSAutoreleasePool"), "new");
    id manager = send_id((id)objc_getClass("NSFileManager"), "defaultManager");
    REQUIRE(pool && manager);
    struct proof first = {0}, second = {0};
    move_one(manager, source, bin, trash, &first);
    move_one(manager, source, bin, trash, &second);
    REQUIRE(first.original.st_ino != second.original.st_ino && strcmp(first.path, second.path));
    verify_receipt(&first, bin, trash);
    ((void (*)(id, SEL))objc_msgSend)(pool, sel_registerName("drain"));
    close(first.fd);
    close(second.fd);
    close(bin);
    close(shared);
    close(volume);
    puts("Foundation on isolated APFS: two distinct receipts, identity and ctime verified");
    return EXIT_SUCCESS;
}
