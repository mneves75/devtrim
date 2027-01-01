// Exercise main-thread routing on an anonymous pipe. Never create NSApplication,
// a window or a real status item in a test process.
#import "../../blood-desktop/appearance.m"
#include <stdlib.h>
#define CHECK(expr) do { if (!(expr)) abort(); } while (0)

int main(void) {
    @autoreleasepool {
        if (!headless() || NSApp) return 2;
        CHECK(devtrim_menu_open() == -1 && !NSApp);
        CHECK(!bridge && reader < 0);
        int fds[2];
        CHECK(!pipe(fds));
        reader = fds[0];
        CHECK(!fcntl(reader, F_SETFL, O_NONBLOCK));
        bridge = [DevtrimMenu new];
        bridge.writer = fds[1];
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:@"fixture" action:NULL keyEquivalent:@""];
        for (NSInteger code = Overview; code <= Quit; ++code) {
            item.tag = code;
            bridge.gate = 2;
            [bridge choose:item];
            CHECK(devtrim_menu_read() == 0);
            bridge.gate = 1;
            [bridge choose:item];
            CHECK(devtrim_menu_read() == (code == Quit ? Quit : 0));
            bridge.gate = 0;
            [bridge choose:item];
            CHECK(devtrim_menu_read() == code);
        }
        item.tag = 99;
        [bridge choose:item];
        CHECK(devtrim_menu_read() == 0);
        [bridge appearanceChanged:nil];
        CHECK(devtrim_menu_read() == AppearanceChanged && devtrim_menu_read() == 0);
        CHECK(!NSApp);
        close(reader);
        close(bridge.writer);
        reader = -1;
        bridge = nil;
        CHECK(!devtrim_menu_close());
    }
    return 0;
}
