#include <stddef.h>
#include <stdint.h>

#ifdef __APPLE__
#include <libproc.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#endif

// Neither argv[0] nor the process working directory identifies a paired CLI.
// Consult the kernel and require the child to inherit the reviewed HOME.
int32_t devtrim_desktop_executable(const char *home, uint8_t *bytes, size_t len) {
#ifdef __APPLE__
    const char *current = getenv("HOME");
    if (!current || !home || strcmp(home, current) || !bytes || len < PROC_PIDPATHINFO_MAXSIZE)
        return -1;
    int n = proc_pidpath(getpid(), bytes, PROC_PIDPATHINFO_MAXSIZE);
    if (n <= 0 || n >= PROC_PIDPATHINFO_MAXSIZE || bytes[n] != 0 ||
        memchr(bytes, 0, (size_t)n) != NULL)
        return -1;
    return n;
#else
    (void)home;
    (void)bytes;
    (void)len;
    return -1;
#endif
}
