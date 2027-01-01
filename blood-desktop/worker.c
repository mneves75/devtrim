#include <stdint.h>
#include <stddef.h>
#ifdef __APPLE__
#include <libproc.h>
#include <string.h>
#include <unistd.h>
#else
int32_t devtrim_desktop_system_dark(void) { return 1; }
int32_t devtrim_menu_open(void) { return -1; }
int32_t devtrim_menu_read(void) { return 0; }
int32_t devtrim_menu_close(void) { return 0; }
int32_t devtrim_menu_update(int32_t pt, int32_t gated, const char *title, const char *summary) {
    (void)pt; (void)gated; (void)title; (void)summary;
    return 0;
}
#endif

// argv[0] and the current working directory are caller-controlled.
int32_t devtrim_desktop_executable(uint8_t *out, size_t capacity) {
#ifdef __APPLE__
    if (!getuid() || getuid() != geteuid() || getgid() != getegid() ||
        capacity < PROC_PIDPATHINFO_MAXSIZE) return -1;
    int n = proc_pidpath(getpid(), out, PROC_PIDPATHINFO_MAXSIZE);
    if (n <= 0 || (size_t)n >= capacity || out[0] != '/' ||
        strnlen((char *)out, capacity) != (size_t)n) return -1;
    return n;
#else
    (void)out;
    (void)capacity;
    return -1;
#endif
}
