// Exercise main-thread routing on an anonymous pipe. Never create NSApplication,
// a window or a real status item in a test process.
#import "../../blood-desktop/appearance.m"
#include <assert.h>

int main(void) {
    @autoreleasepool {
        assert(headless() && !NSApp && devtrim_menu_open() == -1 && !NSApp);
        assert(!bridge && reader < 0);
        int fds[2];
        assert(!pipe(fds));
        reader = fds[0];
        assert(!fcntl(reader, F_SETFL, O_NONBLOCK));
        bridge = [DevtrimMenu new];
        bridge.writer = fds[1];
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:@"fixture" action:NULL keyEquivalent:@""];
        for (NSInteger code = Overview; code <= Quit; ++code) {
            item.tag = code;
            bridge.gated = YES;
            [bridge choose:item];
            assert(devtrim_menu_read() == 0);
            bridge.gated = NO;
            [bridge choose:item];
            assert(devtrim_menu_read() == code);
        }
        item.tag = 99;
        [bridge choose:item];
        assert(devtrim_menu_read() == 0);
        [bridge appearanceChanged:nil];
        assert(devtrim_menu_read() == AppearanceChanged && devtrim_menu_read() == 0);
        assert(!NSApp);
        close(reader);
        close(bridge.writer);
        reader = -1;
        bridge = nil;
        assert(!devtrim_menu_close());
    }
    return 0;
}
