#import "Background.h"
#import "Bridge.h"
#import <BackgroundTasks/BackgroundTasks.h>
#import <LocalAuthentication/LocalAuthentication.h>
#import <UserNotifications/UserNotifications.h>

static NSString *const refreshID = @"local.im.client.refresh";
static NSString *const noticeID = @"tnom.new-messages";
static NSString *const choiceKey = @"background-notifications";
static __weak ImBackground *current;

static void removeNotice(UNUserNotificationCenter *center) {
    NSArray *ids = @[noticeID];
    [center removePendingNotificationRequestsWithIdentifiers:ids];
    [center removeDeliveredNotificationsWithIdentifiers:ids];
}

@interface ImBackground ()
@property(nonatomic, readwrite) BOOL enabled;
@property(nonatomic, strong) BGAppRefreshTask *task;
@property(nonatomic, strong) NSTimer *deadline;
@property(nonatomic, strong) LAContext *authentication;
@property(nonatomic, assign) BOOL authenticated;
@property(nonatomic, assign) BOOL authenticationAttempted;
@property(nonatomic, assign) NSUInteger generation;
@property(nonatomic, assign) BOOL changing;
@property(nonatomic, strong) NSNumber *lastBadge;
@end

@implementation ImBackground
- (instancetype)init {
    self = [super init];
    if (self) {
        self.enabled = [NSUserDefaults.standardUserDefaults
            boolForKey:choiceKey];
        current = self;
    }
    return self;
}
- (void)registerTasks {
    // Existing opt-ins also gain badge authorization after an update.
    if (self.enabled) {
        [UNUserNotificationCenter.currentNotificationCenter
            requestAuthorizationWithOptions:UNAuthorizationOptionAlert
                | UNAuthorizationOptionSound | UNAuthorizationOptionBadge
            completionHandler:^(__unused BOOL granted,
                                __unused NSError *error) {}];
    }
    [BGTaskScheduler.sharedScheduler
        registerForTaskWithIdentifier:refreshID
        usingQueue:dispatch_get_main_queue()
        launchHandler:^(__kindof BGTask *task) {
            [self refresh:(BGAppRefreshTask *)task];
        }];
}
- (void)schedule {
    if (!self.enabled || !self.retained
        || !im_ios_session_open()) return;
    BGAppRefreshTaskRequest *request = [[BGAppRefreshTaskRequest alloc]
        initWithIdentifier:refreshID];
    request.earliestBeginDate = nil;
    [BGTaskScheduler.sharedScheduler submitTaskRequest:request
                                               error:nil];
}
- (BOOL)refreshing { return self.task != nil; }
- (void)finish:(BOOL)success {
    [self.deadline invalidate];
    self.deadline = nil;
    im_ios_network(false);
    BGAppRefreshTask *task = self.task;
    self.task = nil;
    if (task) [task setTaskCompletedWithSuccess:success];
}
- (void)refresh:(BGAppRefreshTask *)task {
    if (!self.enabled || !self.retained || !im_ios_session_open()
        || UIApplication.sharedApplication.applicationState
            != UIApplicationStateBackground) {
        [task setTaskCompletedWithSuccess:NO];
        return;
    }
    [self finish:NO];
    self.task = task;
    [self schedule];
    __weak ImBackground *weakSelf = self;
    task.expirationHandler = ^{
        dispatch_async(dispatch_get_main_queue(), ^{
            ImBackground *owner = weakSelf;
            if (owner.task == task) [owner finish:NO];
        });
    };
    // Leave time for cancellation and encrypted writes before expiry.
    self.deadline = [NSTimer scheduledTimerWithTimeInterval:20
        repeats:NO block:^(__unused NSTimer *timer) {
            ImBackground *owner = weakSelf;
            if (owner.task == task) [owner finish:YES];
        }];
    im_ios_network(true);
}
- (void)suspend {
    self.generation += 1;
    [self.authentication invalidate];
    self.authentication = nil;
    self.authenticated = NO;
    self.authenticationAttempted = NO;
    [self finish:NO];
    if (self.enabled && !self.retained) {
        [BGTaskScheduler.sharedScheduler
            cancelTaskRequestWithIdentifier:refreshID];
    }
    [self schedule];
}
- (void)foreground {
    // Retry after notification permissions may have changed in Settings.
    self.lastBadge = nil;
    self.generation += 1;
    [self finish:NO];
    if (self.enabled) {
        [BGTaskScheduler.sharedScheduler
            cancelTaskRequestWithIdentifier:refreshID];
    }
}
- (void)poll {
    if (self.enabled && im_ios_session_open()) {
        NSNumber *count = @(im_ios_unread_count());
        if (![count isEqual:self.lastBadge]) {
            self.lastBadge = count;
            [UNUserNotificationCenter.currentNotificationCenter
                setBadgeCount:count.integerValue
                withCompletionHandler:^(NSError *error) {
                    if (error) NSLog(@"Badge update failed (%ld)",
                        (long)error.code);
                }];
        }
    }
    if (!self.enabled || !self.retained || !self.task
        || !im_ios_take_notice()) return;
    NSUInteger generation = self.generation;
    UNUserNotificationCenter *center =
        UNUserNotificationCenter.currentNotificationCenter;
    [center getNotificationSettingsWithCompletionHandler:
        ^(UNNotificationSettings *settings) {
            dispatch_async(dispatch_get_main_queue(), ^{
                if (!self.enabled || !self.retained || !self.task
                    || self.generation != generation) return;
                if (settings.authorizationStatus
                    != UNAuthorizationStatusAuthorized
                    && settings.authorizationStatus
                    != UNAuthorizationStatusProvisional) return;
                UNMutableNotificationContent *content =
                    [UNMutableNotificationContent new];
                content.body = @"New messages";
                content.badge = @(im_ios_unread_count());
                content.sound = UNNotificationSound.defaultSound;
                UNNotificationRequest *request = [UNNotificationRequest
                    requestWithIdentifier:noticeID content:content
                    trigger:nil];
                __weak UNUserNotificationCenter *weakCenter = center;
                [center addNotificationRequest:request
                    withCompletionHandler:^(__unused NSError *error) {
                        dispatch_async(dispatch_get_main_queue(), ^{
                            BOOL stale = !self.enabled
                                || self.generation != generation;
                            if (stale) removeNotice(weakCenter);
                            NSNumber *latest = self.enabled
                                ? self.lastBadge : @0;
                            if (stale || ![latest isEqual:content.badge]) {
                                // Delivery can finish after a newer count,
                                // foreground return, or disablement.
                                [weakCenter setBadgeCount:latest.integerValue
                                    withCompletionHandler:^(NSError *error) {
                                        if (error) NSLog(
                                            @"Badge cleanup failed (%ld)",
                                            (long)error.code);
                                    }];
                            }
                        });
                    }];
            });
        }];
}
- (void)authenticate:(void (^)(void))completion {
    if (self.authenticated) {
        self.authenticated = NO;
        self.retained = NO;
        [self finish:NO];
        completion();
        return;
    }
    // Prompt dismissal can activate the scene again. Only a real
    // background cycle or an explicit Unlock action permits another try.
    if (self.authentication || self.authenticationAttempted) return;
    self.authenticationAttempted = YES;
    LAContext *context = [LAContext new];
    NSError *error = nil;
    if (![context canEvaluatePolicy:LAPolicyDeviceOwnerAuthentication
                             error:&error]) return;
    self.authentication = context;
    NSUInteger generation = self.generation;
    [context evaluatePolicy:LAPolicyDeviceOwnerAuthentication
        localizedReason:@"Unlock Trust No One"
        reply:^(BOOL success, __unused NSError *error) {
            dispatch_async(dispatch_get_main_queue(), ^{
                if (self.authentication != context
                    || self.generation != generation) return;
                self.authentication = nil;
                if (!success) return;
                self.authenticated = YES;
                if (UIApplication.sharedApplication.applicationState
                    == UIApplicationStateActive) {
                    [self authenticate:completion];
                }
            });
        }];
}
- (void)showUnlockButtonIn:(UIView *)cover
               completion:(void (^)(void))completion
                    close:(void (^)(void))close {
    for (UIView *view in cover.subviews) [view removeFromSuperview];
    UIStackView *stack = [UIStackView new];
    stack.axis = UILayoutConstraintAxisVertical;
    stack.spacing = 20;
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    UIButton *unlock = [UIButton buttonWithType:UIButtonTypeSystem];
    [unlock setTitle:@"Unlock" forState:UIControlStateNormal];
    [unlock addAction:[UIAction actionWithHandler:
        ^(__unused UIAction *action) {
        if (!self.authentication) self.authenticationAttempted = NO;
        [self authenticate:completion];
    }] forControlEvents:UIControlEventTouchUpInside];
    UIButton *lock = [UIButton buttonWithType:UIButtonTypeSystem];
    [lock setTitle:@"Close profile" forState:UIControlStateNormal];
    [lock addAction:[UIAction actionWithHandler:
        ^(__unused UIAction *action) {
        self.retained = NO;
        [self suspend];
        im_ios_close_profile();
        close();
    }] forControlEvents:UIControlEventTouchUpInside];
    [stack addArrangedSubview:unlock];
    [stack addArrangedSubview:lock];
    [cover addSubview:stack];
    [NSLayoutConstraint activateConstraints:@[
        [stack.centerXAnchor constraintEqualToAnchor:cover.centerXAnchor],
        [stack.centerYAnchor constraintEqualToAnchor:cover.centerYAnchor]
    ]];
}
- (void)explain:(NSString *)message {
    UIAlertController *alert = [UIAlertController
        alertControllerWithTitle:@"Notifications" message:message
        preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"OK"
        style:UIAlertActionStyleDefault handler:nil]];
    [self.presenter presentViewController:alert animated:YES
                               completion:nil];
}
- (void)prepareStorage:(void (^)(BOOL))completion {
    [self setProtection:self.enabled completion:completion];
}
- (void)setProtection:(BOOL)background
          completion:(void (^)(BOOL))completion {
    NSURL *root = self.profileRoot;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        NSFileManager *files = NSFileManager.defaultManager;
        NSString *protection = background
            ? NSFileProtectionCompleteUntilFirstUserAuthentication
            : NSFileProtectionComplete;
        NSDictionary *attributes = @{NSFileProtectionKey:protection};
        if (!root) {
            dispatch_async(dispatch_get_main_queue(), ^{
                completion(NO);
            });
            return;
        }
        BOOL ok = [files createDirectoryAtURL:root
            withIntermediateDirectories:YES attributes:attributes
            error:nil];
        ok = [files setAttributes:attributes ofItemAtPath:root.path
                            error:nil] && ok;
        ok = [root setResourceValue:@YES
            forKey:NSURLIsExcludedFromBackupKey error:nil] && ok;
        __block BOOL traversed = YES;
        NSDirectoryEnumerator *paths = [files enumeratorAtURL:root
            includingPropertiesForKeys:@[NSURLIsSymbolicLinkKey]
            options:0 errorHandler:^BOOL(
                __unused NSURL *url, __unused NSError *error) {
                traversed = NO;
                return NO;
            }];
        traversed = traversed && paths != nil;
        for (NSURL *url in paths) {
            NSNumber *symbolic = nil;
            [url getResourceValue:&symbolic
                forKey:NSURLIsSymbolicLinkKey error:nil];
            if (symbolic.boolValue) {
                [paths skipDescendants];
                continue;
            }
            ok = [files setAttributes:attributes ofItemAtPath:url.path
                               error:nil] && ok;
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            completion(ok && traversed);
        });
    });
}
- (void)enable {
    if (self.changing) return;
    LAContext *context = [LAContext new];
    if (![context canEvaluatePolicy:LAPolicyDeviceOwnerAuthentication
                             error:nil]) {
        [self explain:@"Set a device passcode to protect the retained "
                       "profile before enabling notifications."];
        return;
    }
    self.changing = YES;
    UNUserNotificationCenter *center =
        UNUserNotificationCenter.currentNotificationCenter;
    [center requestAuthorizationWithOptions:
        UNAuthorizationOptionAlert | UNAuthorizationOptionSound
            | UNAuthorizationOptionBadge
        completionHandler:^(BOOL granted, __unused NSError *error) {
            dispatch_async(dispatch_get_main_queue(), ^{
                if (!granted) {
                    self.changing = NO;
                    [self explain:@"Notifications are off. Allow them "
                        "in iOS Settings, then enable this option."];
                    return;
                }
                __weak ImBackground *weakSelf = self;
                [self setProtection:YES completion:^(BOOL ok) {
                    ImBackground *owner = weakSelf;
                    if (!ok) {
                        [owner setProtection:NO
                            completion:^(__unused BOOL restored) {
                                weakSelf.changing = NO;
                                [weakSelf explain:@"Could not prepare "
                                    "background storage. "
                                    "Notifications remain off."];
                            }];
                        return;
                    }
                    owner.changing = NO;
                    owner.generation += 1;
                    owner.enabled = YES;
                    [NSUserDefaults.standardUserDefaults
                        setBool:YES forKey:choiceKey];
                }];
            });
        }];
}
- (void)disable {
    self.changing = YES;
    self.generation += 1;
    self.enabled = NO;
    [NSUserDefaults.standardUserDefaults setBool:NO forKey:choiceKey];
    [BGTaskScheduler.sharedScheduler
        cancelTaskRequestWithIdentifier:refreshID];
    [self finish:NO];
    UNUserNotificationCenter *center =
        UNUserNotificationCenter.currentNotificationCenter;
    removeNotice(center);
    self.lastBadge = nil;
    [center setBadgeCount:0 withCompletionHandler:^(NSError *error) {
        if (error) NSLog(@"Badge reset failed (%ld)", (long)error.code);
    }];
    // The settings sheet is foreground-only; normal sync may resume.
    im_ios_network(true);
    __weak ImBackground *weakSelf = self;
    [self setProtection:NO completion:^(BOOL ok) {
        weakSelf.changing = NO;
        if (!ok) [weakSelf explain:@"Could not restore file protection. "
            "Close the profile and restart the app."];
    }];
}
- (void)showSettings {
    if (self.changing || self.presenter.presentedViewController) return;
    NSString *message = self.enabled
        ? @"On. iOS chooses when to check; delivery can be delayed."
        : @"Off. Background checks use no Apple push service. "
          "iOS chooses when to run them. The profile and its keys stay "
          "in memory, and encrypted files remain accessible to this "
          "app while the phone is locked, after its first unlock. "
          "Face ID or the device passcode protects the screen. "
          "Alerts say only New messages. After a restart, open and "
          "unlock the app to resume checks.";
    UIAlertController *alert = [UIAlertController
        alertControllerWithTitle:@"Notifications" message:message
        preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:
        self.enabled ? @"Disable" : @"Enable"
        style:UIAlertActionStyleDefault
        handler:^(__unused UIAlertAction *action) {
            if (self.enabled) [self disable]; else [self enable];
        }]];
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel"
        style:UIAlertActionStyleCancel handler:nil]];
    [self.presenter presentViewController:alert animated:YES
                               completion:nil];
}
@end

bool im_native_background_enabled(void) {
    return current.enabled;
}
void im_native_notification_settings(void) {
    [current showSettings];
}
