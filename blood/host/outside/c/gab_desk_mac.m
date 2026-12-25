// macOS: what `pkg/ui` leaves to the program. See gab_desk.h.
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <IOKit/pwr_mgt/IOPMLib.h>
#import <MediaPlayer/MediaPlayer.h>
#import <Security/Security.h>
#import <UserNotifications/UserNotifications.h>
#import <objc/runtime.h>
#include <fcntl.h>
#include <pthread.h>
#include <sys/socket.h>
#include <unistd.h>
#include "gab_desk.h"

extern uint64_t blood_ui_post_event(uint64_t host, uint64_t kind, uint64_t mods, int64_t a, int64_t b);
extern void *blood_mac_nswindow(uint64_t host);
extern void (*blood_mac_sees)(NSEvent *e);

#define EV_DOWN 4u
#define EV_UP 5u
#define BUTTON_RIGHT (1u << 16)
#define KEYS_MOST 32
#define KEY_SIGNATURE 'GABD'

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static NSMutableArray<NSArray *> *g_news;
static int32_t g_bell = -1;
static uint64_t g_host;

static NSString *text_of(const uint8_t *p, size_t n) {
    return [[NSString alloc] initWithBytes:n ? (const void *)p : "" length:n encoding:NSUTF8StringEncoding] ?: @"";
}

static void put(uint32_t kind, NSString *text) {
    pthread_mutex_lock(&g_mu);
    if (!g_news) g_news = [NSMutableArray new];
    [g_news addObject:@[@(kind), text]];
    pthread_mutex_unlock(&g_mu);
    if (g_bell >= 0) (void)send(g_bell, "!", 1, MSG_DONTWAIT);
}

uint32_t gab_desk_take(uint8_t *out, size_t cap, uint64_t *len) {
    *len = 0;
    for (;;) {
        pthread_mutex_lock(&g_mu);
        NSArray *e = g_news.firstObject;
        if (e) [g_news removeObjectAtIndex:0];
        pthread_mutex_unlock(&g_mu);
        if (!e) return GAB_NEWS_NONE;
        NSData *d = [e[1] dataUsingEncoding:NSUTF8StringEncoding];
        if (d.length > cap) continue;
        memcpy(out, d.bytes, d.length);
        *len = d.length;
        return [e[0] unsignedIntValue];
    }
}

uint32_t gab_desk_log(const uint8_t *path, size_t len) {
    int fd = open(text_of(path, len).fileSystemRepresentation, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (fd < 0) return 0;
    uint32_t ok = dup2(fd, STDERR_FILENO) >= 0;
    close(fd);
    return ok;
}

uint32_t gab_desk_user(void) { return getuid(); }

// A file does this here, see `start.blood`.
uint32_t gab_desk_starts(void) { return 0; }
uint32_t gab_desk_start_with(const uint8_t *line, size_t len) {
    (void)line; (void)len;
    return 0;
}
void gab_desk_give_way(void) {}
uint32_t gab_desk_german(void) { return 0; }

uint32_t gab_desk_open(const uint8_t *path, size_t len) { return [NSWorkspace.sharedWorkspace openURL:[NSURL fileURLWithPath:text_of(path, len)]]; }

// Nothing installs itself on a Mac.
uint32_t gab_desk_run(const uint8_t *path, size_t path_len, const uint8_t *line, size_t line_len) {
    (void)path; (void)path_len; (void)line; (void)line_len;
    return 0;
}

void gab_desk_alert(const uint8_t *title, size_t title_len, const uint8_t *text, size_t text_len) {
    [NSApplication.sharedApplication setActivationPolicy:NSApplicationActivationPolicyRegular];
    NSAlert *a = [NSAlert new];
    a.messageText = text_of(title, title_len);
    a.informativeText = text_of(text, text_len);
    [NSApp activateIgnoringOtherApps:YES];
    [a runModal];
}

uint32_t gab_desk_can_hide(void) { return 1; }

uint32_t gab_desk_rests(uint64_t *ms) {
    *ms = (uint64_t)(CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType) * 1000.0);
    return 1;
}

// Metal has no device without a graphics card, and there is no Mac without one.
uint32_t gab_desk_can_draw_alone(void) { return 0; }
void gab_desk_draw_alone(void) {}

static NSWindow *window(void) { return (__bridge NSWindow *)blood_mac_nswindow(g_host); }

// ---- links, and the person coming back ----------------------------------------------------------
@interface GabDesk : NSObject
@end
@implementation GabDesk
- (void)address:(NSAppleEventDescriptor *)e reply:(NSAppleEventDescriptor *)r {
    (void)r;
    NSString *s = [e paramDescriptorForKeyword:keyDirectObject].stringValue;
    if (s) put(GAB_NEWS_LINK, s);
}
- (void)active:(NSNotification *)n {
    (void)n;
    // A click on the Dock with the window in the tray: `pkg/ui` keeps hidden windows hidden.
    NSWindow *w = window();
    if (w && !w.isVisible && !w.isMiniaturized) put(GAB_NEWS_REOPEN, @"");
}
- (void)pick:(NSMenuItem *)i { put(GAB_NEWS_TRAY, [NSString stringWithFormat:@"%ld", (long)i.tag]); }
@end
static GabDesk *g_desk;

// `rgba` with the colours as they are, not yet multiplied with alpha.
static NSBitmapImageRep *bitmap_of(const uint8_t *rgba, size_t rgba_len, uint32_t size) {
    if ((size_t)size * size * 4u != rgba_len || size == 0) return nil;
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:size pixelsHigh:size bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bitmapFormat:NSBitmapFormatAlphaNonpremultiplied bytesPerRow:size * 4u bitsPerPixel:32];
    if (rep) memcpy(rep.bitmapData, rgba, rgba_len);
    return rep;
}

// ---- notices ------------------------------------------------------------------------------------
@interface GabNotices : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation GabNotices
- (void)userNotificationCenter:(UNUserNotificationCenter *)c didReceiveNotificationResponse:(UNNotificationResponse *)r withCompletionHandler:(void (^)(void))done {
    NSString *path = r.notification.request.content.userInfo[@"path"];
    if ([r.actionIdentifier isEqualToString:UNNotificationDefaultActionIdentifier] && [path isKindOfClass:NSString.class]) put(GAB_NEWS_NOTICE, path);
    done();
}
@end

static GabNotices *g_notices;

// A program outside of a bundle has no such centre, and asking for one ends it.
static UNUserNotificationCenter *centre(void) { return NSBundle.mainBundle.bundleIdentifier ? UNUserNotificationCenter.currentNotificationCenter : nil; }

static void tell_notices(void) {
    [centre() getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *s) {
        put(GAB_NEWS_NOTICES, s.authorizationStatus == UNAuthorizationStatusNotDetermined ? @"2" : s.authorizationStatus == UNAuthorizationStatusDenied ? @"3" : @"1");
    }];
}

static void begin_notices(void) {
    if (!centre()) { put(GAB_NEWS_NOTICES, @"0"); return; }
    g_notices = [GabNotices new];
    centre().delegate = g_notices;
    tell_notices();
}

void gab_desk_ask_notices(void) {
    [centre() requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound completionHandler:^(BOOL ok, NSError *e) { (void)ok; (void)e; tell_notices(); }];
}

// The centre takes pictures only as files, and moves the file away.
static UNNotificationAttachment *picture_of(const uint8_t *rgba, size_t rgba_len, uint32_t size) {
    NSData *png = [bitmap_of(rgba, rgba_len, size) representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    NSURL *at = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:[NSUUID.UUID.UUIDString stringByAppendingString:@".png"]]];
    if (!png || ![png writeToURL:at atomically:NO]) return nil;
    UNNotificationAttachment *a = [UNNotificationAttachment attachmentWithIdentifier:@"" URL:at options:nil error:nil];
    if (!a) [NSFileManager.defaultManager removeItemAtURL:at error:nil];
    return a;
}

void gab_desk_notice(const uint8_t *lines, size_t len, const uint8_t *rgba, size_t rgba_len, uint32_t size) {
    NSArray<NSString *> *l = [text_of(lines, len) componentsSeparatedByString:@"\n"];
    if (l.count != 5) return;
    UNMutableNotificationContent *n = [UNMutableNotificationContent new];
    n.userInfo = @{@"path": l[1]};
    if (![l[2] isEqualToString:@"1"]) n.sound = UNNotificationSound.defaultSound;
    n.title = l[3];
    n.body = l[4];
    UNNotificationAttachment *picture = centre() ? picture_of(rgba, rgba_len, size) : nil;
    if (picture) n.attachments = @[picture];
    [centre() addNotificationRequest:[UNNotificationRequest requestWithIdentifier:l[0] content:n trigger:nil] withCompletionHandler:nil];
}

void gab_desk_unnotice(const uint8_t *name, size_t len) {
    if (len) [centre() removeDeliveredNotificationsWithIdentifiers:@[text_of(name, len)]];
    else [centre() removeAllDeliveredNotifications];
}

void gab_desk_begin(int32_t bell, const uint8_t *id, size_t id_len) {
    (void)id; (void)id_len;
    g_bell = bell;
    if (g_desk) return;
    g_desk = [GabDesk new];
    [NSAppleEventManager.sharedAppleEventManager setEventHandler:g_desk andSelector:@selector(address:reply:) forEventClass:kInternetEventClass andEventID:kAEGetURL];
    [NSNotificationCenter.defaultCenter addObserver:g_desk selector:@selector(active:) name:NSApplicationDidBecomeActiveNotification object:nil];
    begin_notices();
}

// ---- right clicks and dropped files -------------------------------------------------------------
static id g_monitor;

static NSPoint place_in(NSWindow *w, NSPoint in_window) {
    NSView *v = w.contentView;
    NSPoint p = [v convertPoint:in_window fromView:nil];
    if (!v.isFlipped) p.y = v.bounds.size.height - p.y;
    return p;
}

static NSDragOperation drag_entered(id self, SEL cmd, id<NSDraggingInfo> info) {
    (void)self; (void)cmd;
    return [info.draggingPasteboard canReadObjectForClasses:@[NSURL.class] options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}] ? NSDragOperationCopy : NSDragOperationNone;
}
static BOOL drag_perform(id self, SEL cmd, id<NSDraggingInfo> info) {
    (void)self; (void)cmd;
    NSArray<NSURL *> *urls = [info.draggingPasteboard readObjectsForClasses:@[NSURL.class] options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}];
    NSWindow *w = window();
    if (urls.count == 0 || !w) return NO;
    NSPoint p = place_in(w, info.draggingLocation);
    NSMutableString *s = [NSMutableString stringWithFormat:@"%.0f\t%.0f", p.x, p.y];
    for (NSURL *u in urls) [s appendFormat:@"\n%@", u.path];
    put(GAB_NEWS_DROP, s);
    return YES;
}

void gab_desk_attach(uint64_t host) {
    g_host = host;
    NSWindow *w = window();
    if (!w) return;
    if (!g_monitor) {
        g_monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskRightMouseDown | NSEventMaskRightMouseUp handler:^NSEvent *(NSEvent *e) {
            if (e.window && e.window == window()) {
                NSPoint p = place_in(e.window, e.locationInWindow);
                blood_ui_post_event(g_host, e.type == NSEventTypeRightMouseDown ? EV_DOWN : EV_UP, BUTTON_RIGHT, (int64_t)lround(p.x * 16.0), (int64_t)lround(p.y * 16.0));
            }
            return e;
        }];
    }
    // The window hands drags to its delegate, which is that of `pkg/ui` and knows nothing of them.
    Class c = object_getClass(w.delegate);
    class_addMethod(c, @selector(draggingEntered:), (IMP)drag_entered, "Q@:@");
    class_addMethod(c, @selector(performDragOperation:), (IMP)drag_perform, "c@:@");
    [w registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
}

// ---- tray ---------------------------------------------------------------------------------------
static NSStatusItem *g_item;

uint32_t gab_desk_tray(const uint8_t *rgba, size_t rgba_len, uint32_t size, const uint8_t *tip, size_t tip_len, const uint8_t *items, size_t items_len) {
    if (!g_item) g_item = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    NSBitmapImageRep *rep = bitmap_of(rgba, rgba_len, size);
    if (!rep) return 0;
    NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize(18, 18)];
    [image addRepresentation:rep];
    g_item.button.image = image;
    g_item.button.toolTip = text_of(tip, tip_len);
    g_item.button.accessibilityLabel = text_of(tip, tip_len);
    NSMenu *m = [NSMenu new];
    m.autoenablesItems = NO;
    NSInteger n = 0;
    for (NSString *line in [text_of(items, items_len) componentsSeparatedByString:@"\n"]) {
        if (line.length < 2) continue;
        int flags = [line characterAtIndex:0] - '0';
        NSMenuItem *i = [m addItemWithTitle:[line substringFromIndex:2] action:@selector(pick:) keyEquivalent:@""];
        i.target = g_desk;
        i.tag = n++;
        i.enabled = (flags & 1) != 0;
        i.state = (flags & 2) ? NSControlStateValueOn : NSControlStateValueOff;
    }
    g_item.menu = m;
    return 1;
}

// ---- the window from outside ----------------------------------------------------------------------
void gab_desk_icon(const uint8_t *rgba, size_t rgba_len, uint32_t size) {
    NSBitmapImageRep *rep = bitmap_of(rgba, rgba_len, size);
    if (!rep) return;
    NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize(size, size)];
    [image addRepresentation:rep];
    NSApp.applicationIconImage = image;
}
void gab_desk_badge(const uint8_t *text, size_t len) { NSApp.dockTile.badgeLabel = len ? text_of(text, len) : nil; }
void gab_desk_flash(void) { if (!NSApp.isActive) [NSApp requestUserAttention:NSInformationalRequest]; }
// The toolkit does the shapes here.
void gab_desk_point(uint32_t kind) { if (kind == GAB_NO_POINTER) [NSCursor setHiddenUntilMouseMoves:YES]; }

void gab_desk_raise(void) {
    NSWindow *w = window();
    if (!w) return;
    if (w.isMiniaturized) [w deminiaturize:nil];
    [w makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}

uint32_t gab_desk_full(void) {
    NSWindow *w = window();
    return !w ? 0 : (w.styleMask & NSWindowStyleMaskFullScreen) ? 2 : 1;
}

uint32_t gab_desk_light(uint32_t on, const uint8_t *reason, size_t len) {
    static IOPMAssertionID held = kIOPMNullAssertionID;
    if (held != kIOPMNullAssertionID && !on) {
        IOPMAssertionRelease(held);
        held = kIOPMNullAssertionID;
    }
    if (!on || held != kIOPMNullAssertionID) return 1;
    return IOPMAssertionCreateWithName(kIOPMAssertionTypePreventUserIdleDisplaySleep, kIOPMAssertionLevelOn, (__bridge CFStringRef)text_of(reason, len), &held) == kIOReturnSuccess;
}

static CGFloat first_height(void) { return NSScreen.screens.firstObject.frame.size.height; }

uint32_t gab_desk_place(float *out, size_t n) {
    NSWindow *w = window();
    if (!w || n < 5 || (w.styleMask & NSWindowStyleMaskFullScreen)) return 0;
    NSRect r = [w contentRectForFrameRect:w.frame];
    out[0] = (float)w.frame.origin.x;
    out[1] = (float)(first_height() - NSMaxY(w.frame));
    out[2] = (float)r.size.width;
    out[3] = (float)r.size.height;
    out[4] = w.isZoomed ? 1.0f : 0.0f;
    return 5;
}

void gab_desk_move(float x, float y, float w, float h, uint32_t maximised) {
    NSWindow *win = window();
    if (!win) return;
    NSRect r = [win frameRectForContentRect:NSMakeRect(0, 0, w, h)];
    r.origin = NSMakePoint(x, first_height() - y - r.size.height);
    [win setFrame:r display:YES];
    if (maximised && !win.isZoomed) [win zoom:nil];
}

uint32_t gab_desk_screens(float *out, size_t n) {
    uint32_t at = 0;
    for (NSScreen *s in NSScreen.screens) {
        if (at + 4u > n) break;
        NSRect r = s.visibleFrame;
        out[at++] = (float)r.origin.x;
        out[at++] = (float)(first_height() - NSMaxY(r));
        out[at++] = (float)r.size.width;
        out[at++] = (float)r.size.height;
    }
    return at;
}

// ---- passwords ------------------------------------------------------------------------------------
// An entry of the login keychain belongs to the signature of the program that made it. Without a team's
// signature every new version is a stranger to it and the person would be signed out, so such a build has
// no store. A locked keychain asks the person; we would rather have no answer.
static bool signed_by_team(void) {
    static int known;
    if (known) return known == 2;
    known = 1;
    SecCodeRef me = NULL;
    SecStaticCodeRef code = NULL;
    CFDictionaryRef info = NULL;
    if (SecCodeCopySelf(kSecCSDefaultFlags, &me) == errSecSuccess && SecCodeCopyStaticCode(me, kSecCSDefaultFlags, &code) == errSecSuccess &&
        SecCodeCopySigningInformation(code, kSecCSSigningInformation, &info) == errSecSuccess && CFDictionaryGetValue(info, kSecCodeInfoTeamIdentifier)) known = 2;
    if (info) CFRelease(info);
    if (code) CFRelease(code);
    if (me) CFRelease(me);
    return known == 2;
}

static OSStatus quietly(OSStatus (^work)(void)) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    Boolean before = true;
    SecKeychainGetUserInteractionAllowed(&before);
    SecKeychainSetUserInteractionAllowed(false);
    OSStatus s = work();
    SecKeychainSetUserInteractionAllowed(before);
#pragma clang diagnostic pop
    return s;
}

static NSMutableDictionary *entry(const uint8_t *name, size_t name_len) {
    return [@{(__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword, (__bridge id)kSecAttrService: @"Gelabber (Blood)", (__bridge id)kSecAttrAccount: text_of(name, name_len)} mutableCopy];
}

int32_t gab_desk_secret_get(const uint8_t *name, size_t name_len, uint8_t *out, size_t cap, uint64_t *len) {
    *len = 0;
    if (!signed_by_team()) return -1;
    NSMutableDictionary *q = entry(name, name_len);
    q[(__bridge id)kSecReturnData] = @YES;
    __block CFTypeRef got = NULL;
    OSStatus s = quietly(^{ return SecItemCopyMatching((__bridge CFDictionaryRef)q, &got); });
    if (s == errSecItemNotFound) return 0;
    if (s != errSecSuccess || !got) return -1;
    NSData *d = (__bridge_transfer NSData *)got;
    if (d.length > cap) return -1;
    memcpy(out, d.bytes, d.length);
    *len = d.length;
    return 1;
}

int32_t gab_desk_secret_set(const uint8_t *name, size_t name_len, const uint8_t *secret, size_t secret_len) {
    if (!signed_by_team()) return -1;
    NSMutableDictionary *q = entry(name, name_len);
    // An entry that another build made cannot be changed by this one, but it can be replaced.
    OSStatus s = quietly(^{ return SecItemDelete((__bridge CFDictionaryRef)q); });
    if (secret_len == 0) return s == errSecSuccess || s == errSecItemNotFound ? 1 : -1;
    q[(__bridge id)kSecValueData] = [NSData dataWithBytes:secret length:secret_len];
    return quietly(^{ return SecItemAdd((__bridge CFDictionaryRef)q, NULL); }) == errSecSuccess ? 1 : -1;
}

// ---- keys -----------------------------------------------------------------------------------------
// Hotkeys of Carbon need no permission, and neither does looking at the buttons of the mouse.
#define BUTTONS 0x401
#define WHATEVER 16u
typedef struct {
    EventHotKeyRef ref;
    NSString *act;
    uint32_t mods;
    int code;
    bool down;
} Key;
static Key g_keys[KEYS_MOST];
static uint32_t g_key_count;
static bool g_listens;

static void say_key(Key *k, bool down) {
    if (k->down == down) return;
    k->down = down;
    put(GAB_NEWS_KEY, [NSString stringWithFormat:@"%d\t%@", down, k->act]);
}

static OSStatus on_key(EventHandlerCallRef next, EventRef e, void *ctx) {
    (void)next; (void)ctx;
    EventHotKeyID id;
    if (GetEventParameter(e, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof id, NULL, &id) != noErr) return eventNotHandledErr;
    if (id.signature != KEY_SIGNATURE || id.id >= g_key_count) return eventNotHandledErr;
    say_key(&g_keys[id.id], GetEventKind(e) == kEventHotKeyPressed);
    return noErr;
}

static uint32_t mods_of(NSEventModifierFlags f) {
    return ((f & NSEventModifierFlagControl) ? 1u : 0u) | ((f & NSEventModifierFlagShift) ? 2u : 0u) | ((f & NSEventModifierFlagOption) ? 4u : 0u) | ((f & NSEventModifierFlagCommand) ? 8u : 0u);
}

static void on_button(NSEvent *e) {
    int code = BUTTONS - 3 + (int)e.buttonNumber;
    bool down = e.type == NSEventTypeOtherMouseDown;
    for (uint32_t i = 0; i < g_key_count; i++) {
        Key *k = &g_keys[i];
        if (k->code == code && (!down || (k->mods & WHATEVER) || k->mods == mods_of(e.modifierFlags))) say_key(k, down);
    }
}

// Which side of the keyboard is held, as the system marks it beside the general flags.
static NSUInteger side_of(unsigned short code) {
    switch (code) {
    case kVK_Control: return 0x1;
    case kVK_Shift: return 0x2;
    case kVK_RightShift: return 0x4;
    case kVK_Command: return 0x8;
    case kVK_RightCommand: return 0x10;
    case kVK_Option: return 0x20;
    case kVK_RightOption: return 0x40;
    case kVK_RightControl: return 0x2000;
    default: return 0;
    }
}

static void say_press(NSEvent *e, bool down, int code, NSString *sign) {
    put(GAB_NEWS_PRESS, [NSString stringWithFormat:@"%d\t%u\t%d\t%@", down, mods_of(e.modifierFlags), code, sign]);
}

static void sees(NSEvent *e) {
    NSEventType t = e.type;
    if (t == NSEventTypeOtherMouseDown || t == NSEventTypeOtherMouseUp) {
        on_button(e);
        if (g_listens) say_press(e, t == NSEventTypeOtherMouseDown, BUTTONS - 3 + (int)e.buttonNumber, @"");
    }
    if (!g_listens) return;
    if (t == NSEventTypeKeyDown || t == NSEventTypeKeyUp) {
        if (t == NSEventTypeKeyDown && e.isARepeat) return;
        NSString *s = [e charactersByApplyingModifiers:0].lowercaseString ?: @"";
        unichar c = s.length ? [s characterAtIndex:0] : 0;
        say_press(e, t == NSEventTypeKeyDown, e.keyCode, c > 32 && c != 127 && (c < 0xF700 || c > 0xF8FF) ? s : @"");
    } else if (t == NSEventTypeFlagsChanged && side_of(e.keyCode)) say_press(e, (e.modifierFlags & side_of(e.keyCode)) != 0, e.keyCode, @"");
}

// The shell shows us what goes to our own windows, and AppKit what goes to other programs.
static void follow(void) {
    static id others;
    bool buttons = false;
    for (uint32_t i = 0; i < g_key_count; i++) buttons |= g_keys[i].code >= BUTTONS;
    blood_mac_sees = buttons || g_listens ? sees : NULL;
    if (buttons && !others) others = [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskOtherMouseDown | NSEventMaskOtherMouseUp handler:^(NSEvent *e) { on_button(e); }];
    if (!buttons && others) {
        [NSEvent removeMonitor:others];
        others = nil;
    }
}

void gab_desk_listen(uint32_t on) {
    g_listens = on;
    follow();
}

uint32_t gab_desk_keys(const uint8_t *lines, size_t len, uint8_t *out, size_t cap) {
    static EventHandlerRef handler;
    if (!handler) {
        EventTypeSpec what[2] = {{kEventClassKeyboard, kEventHotKeyPressed}, {kEventClassKeyboard, kEventHotKeyReleased}};
        InstallApplicationEventHandler(NewEventHandlerUPP(on_key), 2, what, NULL, &handler);
    }
    for (uint32_t i = 0; i < g_key_count; i++) {
        // A key that is held while the list changes would stay down forever.
        say_key(&g_keys[i], false);
        if (g_keys[i].ref) UnregisterEventHotKey(g_keys[i].ref);
    }
    g_key_count = 0;
    for (NSString *line in [text_of(lines, len) componentsSeparatedByString:@"\n"]) {
        NSArray<NSString *> *p = [line componentsSeparatedByString:@"\t"];
        if (p.count != 3 || g_key_count >= KEYS_MOST || g_key_count >= cap) continue;
        uint32_t m = (uint32_t)p[1].intValue;
        int code = p[2].intValue;
        UInt32 mods = ((m & 1) ? controlKey : 0u) | ((m & 2) ? shiftKey : 0u) | ((m & 4) ? optionKey : 0u) | ((m & 8) ? cmdKey : 0u);
        Key *k = &g_keys[g_key_count];
        *k = (Key){.act = p[0], .mods = m, .code = code};
        uint8_t how = 3;
        if (code >= BUTTONS) how = 1;
        else if (code >= 0) how = RegisterEventHotKey((UInt32)code, mods, (EventHotKeyID){KEY_SIGNATURE, g_key_count}, GetApplicationEventTarget(), 0, &k->ref) == noErr ? 1 : 2;
        out[g_key_count++] = (uint8_t)('0' + how);
    }
    follow();
    return g_key_count;
}

uint32_t gab_desk_emoji(const uint8_t *text, size_t len, uint32_t size, uint8_t *out, size_t cap) {
    (void)text; (void)len; (void)size; (void)out; (void)cap;
    return 0;
}

// The width of `text` in the emoji font, or nothing when a part of it comes from another font.
static double emoji_width(NSString *text) {
    static CTFontRef font;
    if (!font) font = CTFontCreateWithName(CFSTR("AppleColorEmoji"), 20, NULL);
    NSAttributedString *s = [[NSAttributedString alloc] initWithString:text attributes:@{(id)kCTFontAttributeName: (__bridge id)font}];
    CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)s);
    double w = CTLineGetTypographicBounds(line, NULL, NULL, NULL);
    for (id run in (__bridge NSArray *)CTLineGetGlyphRuns(line)) {
        CTFontRef used = (__bridge CTFontRef)((__bridge NSDictionary *)CTRunGetAttributes((__bridge CTRunRef)run))[(id)kCTFontAttributeName];
        if (!(CTFontGetSymbolicTraits(used) & kCTFontTraitColorGlyphs)) w = 0;
    }
    CFRelease(line);
    return w;
}

uint32_t gab_desk_draws(const uint8_t *text, size_t len) {
    double w = emoji_width(text_of(text, len));
    return w > 0 && w < 1.5 * emoji_width(@"\U0001F600");
}

// ---- media controls -------------------------------------------------------------------------------
static BOOL g_muted;

static void on_media(MPRemoteCommand *c, BOOL (^wants)(void), NSString *act) {
    [c removeTarget:nil];
    c.enabled = act != nil;
    if (act) [c addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *e) {
        (void)e;
        if (!wants || wants()) put(GAB_NEWS_MEDIA, act);
        return MPRemoteCommandHandlerStatusSuccess;
    }];
}

void gab_desk_call(const uint8_t *lines, size_t len) {
    NSArray<NSString *> *l = [text_of(lines, len) componentsSeparatedByString:@"\n"];
    BOOL here = l.count == 3;
    MPRemoteCommandCenter *keys = MPRemoteCommandCenter.sharedCommandCenter;
    NSString *mute = here ? @"mute" : nil;
    on_media(keys.togglePlayPauseCommand, nil, mute);
    on_media(keys.playCommand, ^{ return g_muted; }, mute);
    on_media(keys.pauseCommand, ^{ return (BOOL)!g_muted; }, mute);
    on_media(keys.stopCommand, nil, here ? @"leave" : nil);
    MPNowPlayingInfoCenter *now = MPNowPlayingInfoCenter.defaultCenter;
    g_muted = here && [l[2] isEqualToString:@"1"];
    now.nowPlayingInfo = here ? @{MPMediaItemPropertyTitle: l[0], MPMediaItemPropertyArtist: l[1], MPNowPlayingInfoPropertyIsLiveStream: @YES} : nil;
    // A microphone that is on counts as playing.
    now.playbackState = !here ? MPNowPlayingPlaybackStateStopped : g_muted ? MPNowPlayingPlaybackStatePaused : MPNowPlayingPlaybackStatePlaying;
}
