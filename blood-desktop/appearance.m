#import <AppKit/AppKit.h>
#include <crt_externs.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <string.h>
#include <unistd.h>

// The runner sets an explicit appearance on each window. Follow the
// application instead so switching back to System clears that override.
int32_t devtrim_desktop_system_dark(void) {
    @autoreleasepool {
        NSAppearance *appearance = NSApp.effectiveAppearance ?: NSAppearance.currentDrawingAppearance;
        NSAppearanceName name = [appearance bestMatchFromAppearancesWithNames:
                                 @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]];
        return [name isEqualToString:NSAppearanceNameDarkAqua];
    }
}

// The runner borrows the read descriptor. Menu actions never call Blood
// inside AppKit's menu tracking loop or synthesize keyboard events.
enum { Overview = 1, Rescan, Free20, Explorer, Growth, Quit, AppearanceChanged };
static char appearanceContext;

@interface DevtrimMenu : NSObject
@property(nonatomic, strong) NSStatusItem *status;
@property(nonatomic) int writer;
@property(nonatomic) int32_t gate; // 1 blocks navigation, 2 also blocks Quit during apply.
@property(nonatomic) BOOL portuguese;
@end

static DevtrimMenu *bridge;
static int reader = -1;

@implementation DevtrimMenu
- (void)sendEventCode:(uint8_t)code {
    if (self != bridge) return;
    // Never wait for the UI thread to drain a full pipe.
    while (write(self.writer, &code, 1) < 0 && errno == EINTR) {}
}

- (void)appearanceChanged:(id)unused {
    [self sendEventCode:AppearanceChanged];
}

- (void)observeValueForKeyPath:(NSString *)keyPath ofObject:(id)object
                        change:(NSDictionary *)change context:(void *)context {
    if (context == &appearanceContext) {
        [self performSelectorOnMainThread:@selector(appearanceChanged:) withObject:nil waitUntilDone:NO];
        return;
    }
    [super observeValueForKeyPath:keyPath ofObject:object change:change context:context];
}

- (void)choose:(NSMenuItem *)sender {
    NSInteger code = sender.tag;
    if (self != bridge || code < Overview || code > Quit) return;
    if (self.gate && code != Overview && (code != Quit || self.gate == 2)) return;
    if (code != Quit) {
        for (NSWindow *window in NSApp.windows) {
            if (window.level != NSNormalWindowLevel || ![window.title isEqualToString:@"devtrim"]) continue;
            if (window.miniaturized) [window deminiaturize:nil];
            [window makeKeyAndOrderFront:nil];
            if (@available(macOS 14.0, *)) [NSApp activate];
            else [NSApp activateIgnoringOtherApps:YES];
            break;
        }
    }
    if (!self.gate || code == Quit) [self sendEventCode:(uint8_t)code];
}

- (void)localize:(BOOL)portuguese {
    self.portuguese = portuguese;
    NSArray<NSString *> *labels = portuguese
        ? @[@"Abrir janela do devtrim", @"Analisar agora", @"Prévia: liberar 20 GiB",
            @"Explorador de disco (somente leitura)", @"Crescimento e projeção", @"Sair do devtrim"]
        : @[@"Open devtrim Window", @"Rescan Now", @"Preview: Free 20 GiB",
            @"Disk Explorer (Read-Only)", @"Growth & Runway", @"Quit devtrim"];
    for (NSInteger code = Overview; code <= Quit; ++code)
        [self.status.menu itemWithTag:code].title = labels[code - Overview];
}
@end

static BOOL headless(void) {
    int argc = *_NSGetArgc();
    char **argv = *_NSGetArgv();
    for (int i = 1; i < argc; ++i) {
        if (!strcmp(argv[i], "--headless-render") || !strcmp(argv[i], "--headless-daemon") ||
            !strncmp(argv[i], "--headless-render=", sizeof("--headless-render=") - 1) ||
            !strncmp(argv[i], "--headless-daemon=", sizeof("--headless-daemon=") - 1)) return YES;
    }
    return NO;
}

int32_t devtrim_menu_open(void) {
    if (!pthread_main_np() || headless()) return -1;
    if (bridge) return reader;
    @autoreleasepool {
        int fds[2];
        if (pipe(fds) < 0) return -1;
        for (int i = 0; i < 2; ++i) {
            if (fcntl(fds[i], F_SETFD, FD_CLOEXEC) < 0 || fcntl(fds[i], F_SETFL, O_NONBLOCK) < 0) {
                close(fds[0]);
                close(fds[1]);
                return -1;
            }
        }
        [NSApplication sharedApplication];
        NSStatusItem *status = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
        if (!status.button) {
            if (status) [NSStatusBar.systemStatusBar removeStatusItem:status];
            close(fds[0]);
            close(fds[1]);
            return -1;
        }
        reader = fds[0];
        bridge = [DevtrimMenu new];
        bridge.writer = fds[1];
        bridge.status = status;
        status.button.title = @"devtrim";
        if (@available(macOS 11.0, *)) {
            status.button.image = [NSImage imageWithSystemSymbolName:@"internaldrive" accessibilityDescription:@"devtrim"];
            status.button.imagePosition = NSImageLeading;
        }
        NSMenu *menu = [[NSMenu alloc] initWithTitle:@"devtrim"];
        menu.autoenablesItems = NO;
        [menu addItemWithTitle:@"devtrim" action:NULL keyEquivalent:@""].enabled = NO;
        for (NSInteger code = Overview; code <= Quit; ++code) {
            if (code == Overview || code == Explorer || code == Quit) [menu addItem:NSMenuItem.separatorItem];
            NSMenuItem *item = [menu addItemWithTitle:@"" action:@selector(choose:) keyEquivalent:@""];
            item.tag = code;
            item.target = bridge;
        }
        status.menu = menu;
        [bridge localize:NO];
        [NSApp addObserver:bridge forKeyPath:@"effectiveAppearance" options:0 context:&appearanceContext];
        return reader;
    }
}

int32_t devtrim_menu_read(void) {
    if (!pthread_main_np() || reader < 0) return 0;
    uint8_t code;
    ssize_t n;
    do { n = read(reader, &code, 1); } while (n < 0 && errno == EINTR);
    return n == 1 ? code : 0;
}

int32_t devtrim_menu_update(int32_t portuguese, int32_t gated, const char *title, const char *summary) {
    if (!pthread_main_np() || !bridge || !title || !summary) return -1;
    @autoreleasepool {
        NSString *label = [NSString stringWithUTF8String:title];
        NSString *detail = [NSString stringWithUTF8String:summary];
        if (!label || !detail) return -1;
        NSStatusItem *status = bridge.status;
        if (![status.button.title isEqualToString:label]) status.button.title = label;
        NSMenuItem *header = [status.menu itemAtIndex:0];
        if (!status.button.toolTip || ![header.title isEqualToString:detail]) {
            header.title = detail;
            status.button.toolTip = [@"devtrim · " stringByAppendingString:detail];
        }
        if (bridge.portuguese != !!portuguese) [bridge localize:!!portuguese];
        if (bridge.gate != gated) {
            bridge.gate = gated;
            for (NSInteger code = Rescan; code < Quit; ++code)
                [status.menu itemWithTag:code].enabled = !gated;
            [status.menu itemWithTag:Quit].enabled = gated != 2;
        }
        return 0;
    }
}

int32_t devtrim_menu_close(void) {
    if (!pthread_main_np()) return -1;
    if (!bridge) return 0;
    @autoreleasepool {
        [NSApp removeObserver:bridge forKeyPath:@"effectiveAppearance" context:&appearanceContext];
        bridge.status.menu = nil;
        [NSStatusBar.systemStatusBar removeStatusItem:bridge.status];
        close(bridge.writer);
        close(reader);
        reader = -1;
        bridge = nil;
        return 0;
    }
}
