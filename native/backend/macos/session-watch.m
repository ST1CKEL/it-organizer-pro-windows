#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#include <stdio.h>
#include <unistd.h>

static void emit(const char *event) {
    puts(event);
    fflush(stdout);
}

@interface SessionWatcher : NSObject
- (BOOL)reportSession;
@end

@implementation SessionWatcher
- (BOOL)reportSession {
    NSDictionary *session = CFBridgingRelease(CGSessionCopyCurrentDictionary());
    if (!session) return NO;
    BOOL inactive = ![session[(__bridge NSString *)kCGSessionOnConsoleKey] boolValue];
    BOOL locked = [session[@"CGSSessionScreenIsLocked"] boolValue];
    emit(locked || inactive ? "locked" : "unlocked");
    return YES;
}
- (void)locked:(NSNotification *)note { emit("locked"); }
- (void)active:(NSNotification *)note { [self reportSession]; }
- (void)sleep:(NSNotification *)note { emit("sleep"); }
- (void)wake:(NSNotification *)note { [self reportSession]; emit("wake"); }
@end

int main(void) {
    @autoreleasepool {
        SessionWatcher *watcher = [SessionWatcher new];
        NSDistributedNotificationCenter *screen = [NSDistributedNotificationCenter defaultCenter];
        [screen addObserver:watcher selector:@selector(locked:) name:@"com.apple.screenIsLocked"
                    object:nil suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
        [screen addObserver:watcher selector:@selector(active:) name:@"com.apple.screenIsUnlocked"
                    object:nil suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
        NSNotificationCenter *workspace = NSWorkspace.sharedWorkspace.notificationCenter;
        [workspace addObserver:watcher selector:@selector(locked:) name:NSWorkspaceSessionDidResignActiveNotification object:nil];
        [workspace addObserver:watcher selector:@selector(active:) name:NSWorkspaceSessionDidBecomeActiveNotification object:nil];
        [workspace addObserver:watcher selector:@selector(sleep:) name:NSWorkspaceWillSleepNotification object:nil];
        [workspace addObserver:watcher selector:@selector(wake:) name:NSWorkspaceDidWakeNotification object:nil];
        // The backend keeps stdin open for the lifetime of its private observer.
        NSFileHandle.fileHandleWithStandardInput.readabilityHandler = ^(NSFileHandle *input) {
            if ([input readDataOfLength:1].length == 0) _exit(0);
        };
        if (![watcher reportSession]) return 1;
        emit("wake");
        emit("ready");
        [NSRunLoop.currentRunLoop run];
        [screen removeObserver:watcher];
        [workspace removeObserver:watcher];
    }
    return 0;
}
