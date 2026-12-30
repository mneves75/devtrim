#import <AppKit/AppKit.h>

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
