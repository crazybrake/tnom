#import <XCTest/XCTest.h>
#import <LocalAuthentication/LocalAuthentication.h>
#import <UserNotifications/UserNotifications.h>
#import <BackgroundTasks/BackgroundTasks.h>
#import <objc/runtime.h>
#import "../../native/Background.h"

extern BOOL probeOpen, probeNotice, probeNetwork;
extern NSUInteger probeCloses;
extern int64_t probeUnread;
static NSNumber *sentBadge;
static NSUInteger badgeWrites;
static UNAuthorizationOptions requestedOptions;
static BOOL deferNotice;
static void (^noticeReply)(NSError *);
static void (^authenticationReply)(BOOL, NSError *);
static NSUInteger authenticationRequests;
static UNNotificationRequest *sentNotice;
static BGTaskRequest *submittedRefresh;
static NSMutableDictionary<NSString *, NSString *> *protectionRequests;

// The simulator omits NSFileProtectionKey on reads. Record requests,
// then forward them to the real file manager; no production hook is used.
@interface NSFileManager (ProtectionProbe)
- (BOOL)probeSetAttributes:(NSDictionary *)attributes
             ofItemAtPath:(NSString *)path error:(NSError **)error;
@end
@implementation NSFileManager (ProtectionProbe)
- (BOOL)probeSetAttributes:(NSDictionary *)attributes
             ofItemAtPath:(NSString *)path error:(NSError **)error {
    if (attributes[NSFileProtectionKey]) {
        protectionRequests[path] = attributes[NSFileProtectionKey];
    }
    return [self probeSetAttributes:attributes
                     ofItemAtPath:path error:error];
}
@end

// Control OS replies only. The production controller owns the decisions.
@interface LAContext (BackgroundProbe)
- (BOOL)probeCanEvaluate:(LAPolicy)policy error:(NSError **)error;
- (void)probeEvaluate:(LAPolicy)policy localizedReason:(NSString *)reason
               reply:(void (^)(BOOL, NSError *))reply;
@end
@implementation LAContext (BackgroundProbe)
- (BOOL)probeCanEvaluate:(LAPolicy)policy error:(NSError **)error {
    return YES;
}
- (void)probeEvaluate:(LAPolicy)policy localizedReason:(NSString *)reason
               reply:(void (^)(BOOL, NSError *))reply {
    authenticationRequests++;
    authenticationReply = [reply copy];
}
@end

@interface ProbeTask : NSObject
@property(nonatomic) BOOL completed;
@property(nonatomic) BOOL success;
@end
@implementation ProbeTask
- (void)setTaskCompletedWithSuccess:(BOOL)success {
    self.completed = YES;
    self.success = success;
}
@end

@interface ProbeSettings : NSObject
@end
@implementation ProbeSettings
- (UNAuthorizationStatus)authorizationStatus {
    return UNAuthorizationStatusAuthorized;
}
@end

@interface ProbeCenter : NSObject
@end
@implementation ProbeCenter
- (void)setBadgeCount:(NSInteger)count
    withCompletionHandler:(void (^)(NSError *))completion {
    sentBadge = @(count);
    badgeWrites++;
    if (completion) completion(nil);
}
- (void)requestAuthorizationWithOptions:(UNAuthorizationOptions)options
    completionHandler:(void (^)(BOOL, NSError *))completion {
    requestedOptions = options;
    completion(YES, nil);
}
- (void)getNotificationSettingsWithCompletionHandler:
    (void (^)(UNNotificationSettings *))completion {
    completion((id)[ProbeSettings new]);
}
- (void)addNotificationRequest:(UNNotificationRequest *)request
        withCompletionHandler:(void (^)(NSError *))completion {
    sentNotice = request;
    if (deferNotice) noticeReply = [completion copy];
    else completion(nil);
}
- (void)removePendingNotificationRequestsWithIdentifiers:(NSArray *)ids {}
- (void)removeDeliveredNotificationsWithIdentifiers:(NSArray *)ids {}
@end

@interface UNUserNotificationCenter (BackgroundProbe)
+ (instancetype)probeCenter;
@end
@implementation UNUserNotificationCenter (BackgroundProbe)
+ (instancetype)probeCenter {
    // Match the real notification center singleton's lifetime.
    static ProbeCenter *center;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ center = [ProbeCenter new]; });
    return (id)center;
}
@end

@interface ProbeScheduler : NSObject
@end
@implementation ProbeScheduler
- (BOOL)registerForTaskWithIdentifier:(NSString *)identifier
    usingQueue:(dispatch_queue_t)queue launchHandler:(void (^)(BGTask *))handler {
    return YES;
}
- (BOOL)submitTaskRequest:(BGTaskRequest *)request
                    error:(NSError **)error {
    submittedRefresh = request;
    return YES;
}
- (void)cancelTaskRequestWithIdentifier:(NSString *)identifier {}
@end

@interface BGTaskScheduler (RefreshProbe)
+ (instancetype)probeScheduler;
@end
@implementation BGTaskScheduler (RefreshProbe)
+ (instancetype)probeScheduler { return (id)[ProbeScheduler new]; }
@end

@interface ImBackground (TestBoundary)
- (void)schedule;
- (void)refresh:(BGAppRefreshTask *)task;
- (void)finish:(BOOL)success;
- (void)prepareStorage:(void (^)(BOOL))completion;
@end

@interface BackgroundTests : XCTestCase
@end
@implementation BackgroundTests
+ (void)setUp {
    method_exchangeImplementations(
        class_getClassMethod(BGTaskScheduler.class,
            @selector(sharedScheduler)),
        class_getClassMethod(BGTaskScheduler.class,
            @selector(probeScheduler)));
    method_exchangeImplementations(
        class_getInstanceMethod(NSFileManager.class,
            @selector(setAttributes:ofItemAtPath:error:)),
        class_getInstanceMethod(NSFileManager.class,
            @selector(probeSetAttributes:ofItemAtPath:error:)));
    method_exchangeImplementations(
        class_getInstanceMethod(LAContext.class,
            @selector(canEvaluatePolicy:error:)),
        class_getInstanceMethod(LAContext.class,
            @selector(probeCanEvaluate:error:)));
    method_exchangeImplementations(
        class_getInstanceMethod(LAContext.class,
            @selector(evaluatePolicy:localizedReason:reply:)),
        class_getInstanceMethod(LAContext.class,
            @selector(probeEvaluate:localizedReason:reply:)));
    method_exchangeImplementations(
        class_getClassMethod(UNUserNotificationCenter.class,
            @selector(currentNotificationCenter)),
        class_getClassMethod(UNUserNotificationCenter.class,
            @selector(probeCenter)));
}
- (void)setUp {
    [NSUserDefaults.standardUserDefaults
        removeObjectForKey:@"background-notifications"];
    probeOpen = NO;
    probeNotice = NO;
    probeNetwork = NO;
    probeCloses = 0;
    probeUnread = 0;
    sentBadge = nil;
    badgeWrites = 0;
    requestedOptions = 0;
    deferNotice = NO;
    noticeReply = nil;
    authenticationReply = nil;
    authenticationRequests = 0;
    sentNotice = nil;
    submittedRefresh = nil;
    protectionRequests = [NSMutableDictionary new];
}
- (void)drainMainQueue {
    XCTestExpectation *drained = [self expectationWithDescription:@"main"];
    dispatch_async(dispatch_get_main_queue(), ^{ [drained fulfill]; });
    [self waitForExpectations:@[drained] timeout:3];
}
- (void)testLaunchRestoresCompleteProtectionForAnOffSetting {
    NSURL *root = [NSURL fileURLWithPath:[NSTemporaryDirectory()
        stringByAppendingPathComponent:NSUUID.UUID.UUIDString]];
    NSFileManager *files = NSFileManager.defaultManager;
    XCTAssertTrue([files createDirectoryAtURL:root
        withIntermediateDirectories:YES attributes:nil error:nil]);
    NSURL *child = [root URLByAppendingPathComponent:@"encrypted.db"];
    XCTAssertTrue([[@"ciphertext" dataUsingEncoding:NSUTF8StringEncoding]
        writeToURL:child atomically:YES]);
    XCTAssertTrue([files setAttributes:@{NSFileProtectionKey:
        NSFileProtectionCompleteUntilFirstUserAuthentication}
        ofItemAtPath:child.path error:nil]);
    ImBackground *owner = [ImBackground new];
    owner.profileRoot = root;
    XCTestExpectation *ready =
        [self expectationWithDescription:@"storage"];
    [owner prepareStorage:^(BOOL ok) {
        XCTAssertTrue(ok);
        NSDictionary *attributes = [files attributesOfItemAtPath:child.path
                                                          error:nil];
        XCTAssertEqualObjects(protectionRequests[root.path],
                              NSFileProtectionComplete);
        XCTAssertEqualObjects(protectionRequests[child.path],
                              NSFileProtectionComplete);
        if (attributes[NSFileProtectionKey]) {
            XCTAssertEqualObjects(attributes[NSFileProtectionKey],
                                  NSFileProtectionComplete);
        }
        [ready fulfill];
    }];
    [self waitForExpectations:@[ready] timeout:3];
    [files removeItemAtURL:root error:nil];
}

- (void)testRefreshHasNoArtificialDelayAndOffSchedulesNothing {
    ImBackground *owner = [ImBackground new];
    owner.retained = YES;
    probeOpen = YES;
    [owner schedule];
    XCTAssertNil(submittedRefresh);
    [owner setValue:@YES forKey:@"enabled"];
    [owner schedule];
    XCTAssertNotNil(submittedRefresh);
    XCTAssertTrue([submittedRefresh
        isKindOfClass:BGAppRefreshTaskRequest.class]);
    XCTAssertNil(submittedRefresh.earliestBeginDate);
}

- (void)testDefaultOffAndColdRefreshDoesNoNetworkWork {
    ImBackground *owner = [ImBackground new];
    XCTAssertFalse(owner.enabled);
    ProbeTask *task = [ProbeTask new];
    [owner refresh:(id)task];
    XCTAssertTrue(task.completed);
    XCTAssertFalse(task.success);
    XCTAssertFalse(probeNetwork);
    [owner setValue:@YES forKey:@"enabled"];
    owner.retained = YES;
    task = [ProbeTask new];
    [owner refresh:(id)task];
    XCTAssertTrue(task.completed);
    XCTAssertFalse(probeNetwork);
}
- (void)testCancelledAuthenticationKeepsTheScreenLocked {
    ImBackground *owner = [ImBackground new];
    owner.retained = YES;
    __block BOOL revealed = NO;
    [owner authenticate:^{ revealed = YES; }];
    XCTAssertNotNil(authenticationReply);
    authenticationReply(NO, nil);
    [self drainMainQueue];
    XCTAssertFalse(revealed);
    XCTAssertTrue(owner.retained);
}
- (void)testRejectedAuthenticationDoesNotRestartOnActiveCallbacks {
    ImBackground *owner = [ImBackground new];
    owner.retained = YES;
    __block NSUInteger reveals = 0;
    void (^reveal)(void) = ^{ reveals++; };
    [owner authenticate:reveal];
    XCTAssertEqual(authenticationRequests, 1u);
    authenticationReply(NO, nil);
    [self drainMainQueue];
    // Dismissing the system prompt can activate the scene again.
    for (NSUInteger i = 0; i < 5; i++) [owner authenticate:reveal];
    XCTAssertEqual(authenticationRequests, 1u);
    XCTAssertEqual(reveals, 0u);
    XCTAssertTrue(owner.retained);
}
- (void)testUnlockButtonRetriesButDoesNotRearmAnInFlightRequest {
    ImBackground *owner = [ImBackground new];
    owner.retained = YES;
    UIView *cover = [UIView new];
    [owner showUnlockButtonIn:cover completion:^{} close:^{}];
    UIStackView *stack = (id)cover.subviews.firstObject;
    UIButton *unlock = (id)stack.arrangedSubviews.firstObject;
    [owner authenticate:^{}];
    [unlock sendActionsForControlEvents:UIControlEventTouchUpInside];
    XCTAssertEqual(authenticationRequests, 1u);
    authenticationReply(NO, nil);
    [self drainMainQueue];
    [owner authenticate:^{}];
    XCTAssertEqual(authenticationRequests, 1u);
    [unlock sendActionsForControlEvents:UIControlEventTouchUpInside];
    XCTAssertEqual(authenticationRequests, 2u);
    authenticationReply(NO, nil);
    [self drainMainQueue];
    [owner authenticate:^{}];
    XCTAssertEqual(authenticationRequests, 2u);
    // A real background cycle permits one new automatic attempt.
    [owner suspend];
    [owner authenticate:^{}];
    XCTAssertEqual(authenticationRequests, 3u);
}
- (void)testBackgroundingRejectsALateAuthenticationSuccess {
    ImBackground *owner = [ImBackground new];
    owner.retained = YES;
    __block BOOL revealed = NO;
    [owner authenticate:^{ revealed = YES; }];
    [owner suspend];
    authenticationReply(YES, nil);
    [self drainMainQueue];
    XCTAssertFalse(revealed);
    XCTAssertTrue(owner.retained);
    XCTAssertFalse(probeNetwork);
}
- (void)testSuccessfulAuthenticationReleasesTheScreenOnce {
    ImBackground *owner = [ImBackground new];
    owner.retained = YES;
    __block NSUInteger reveals = 0;
    void (^reveal)(void) = ^{ reveals++; };
    [owner authenticate:reveal];
    authenticationReply(YES, nil);
    [self drainMainQueue];
    if (reveals == 0) [owner authenticate:reveal];
    XCTAssertEqual(reveals, 1u);
    XCTAssertFalse(owner.retained);
}
- (void)testExpiryCancelsNetworkAndCompletesTheTask {
    ImBackground *owner = [ImBackground new];
    ProbeTask *task = [ProbeTask new];
    [owner setValue:task forKey:@"task"];
    probeNetwork = YES;
    [owner finish:NO];
    XCTAssertFalse(probeNetwork);
    XCTAssertTrue(task.completed);
    XCTAssertFalse(task.success);
}
- (void)testAlertContainsOnlyTheGenericMessage {
    ImBackground *owner = [ImBackground new];
    [owner setValue:@YES forKey:@"enabled"];
    owner.retained = YES;
    [owner setValue:[ProbeTask new] forKey:@"task"];
    probeNotice = YES;
    probeUnread = 3;
    [owner poll];
    [self drainMainQueue];
    XCTAssertEqualObjects(sentNotice.identifier, @"tnom.new-messages");
    XCTAssertEqualObjects(sentNotice.content.body, @"New messages");
    XCTAssertEqual(sentNotice.content.title.length, 0u);
    XCTAssertEqual(sentNotice.content.userInfo.count, 0u);
    XCTAssertEqualObjects(sentNotice.content.badge, @3);
}
- (void)testBadgeTracksReadingWithoutABackgroundTask {
    ImBackground *owner = [ImBackground new];
    [owner setValue:@YES forKey:@"enabled"];
    probeOpen = YES;
    probeUnread = 4;
    [owner poll];
    XCTAssertEqualObjects(sentBadge, @4);
    [owner poll];
    XCTAssertEqual(badgeWrites, 1u);
    [owner foreground];
    [owner poll];
    XCTAssertEqual(badgeWrites, 2u);
    probeUnread = 1;
    [owner poll];
    XCTAssertEqualObjects(sentBadge, @1);
    probeUnread = 0;
    [owner poll];
    XCTAssertEqualObjects(sentBadge, @0);
    XCTAssertNil(sentNotice);
}
- (void)testDisabledAndLockedProfilesDoNotUpdateBadge {
    ImBackground *owner = [ImBackground new];
    probeOpen = YES;
    probeUnread = 4;
    [owner poll];
    XCTAssertNil(sentBadge);
    [owner setValue:@YES forKey:@"enabled"];
    probeOpen = NO;
    [owner poll];
    XCTAssertNil(sentBadge);
}
- (void)testEnabledLaunchRequestsBadgePermission {
    [NSUserDefaults.standardUserDefaults setBool:YES
        forKey:@"background-notifications"];
    ImBackground *owner = [ImBackground new];
    [owner registerTasks];
    XCTAssertTrue((requestedOptions & UNAuthorizationOptionBadge) != 0);
}
- (void)testOffLaunchDoesNotRequestNotificationPermission {
    ImBackground *owner = [ImBackground new];
    [owner registerTasks];
    XCTAssertEqual(requestedOptions, 0u);
}
- (void)testDisablingClearsBadge {
    ImBackground *owner = [ImBackground new];
    [owner setValue:@YES forKey:@"enabled"];
    [owner performSelector:NSSelectorFromString(@"disable")];
    XCTAssertEqualObjects(sentBadge, @0);
}
- (void)testDelayedDeliveryCannotRestoreAnOlderUnreadCount {
    ImBackground *owner = [ImBackground new];
    [owner setValue:@YES forKey:@"enabled"];
    owner.retained = YES;
    [owner setValue:[ProbeTask new] forKey:@"task"];
    probeOpen = YES;
    probeNotice = YES;
    probeUnread = 3;
    deferNotice = YES;
    [owner poll];
    [self drainMainQueue];
    probeUnread = 1;
    [owner poll];
    XCTAssertEqualObjects(sentBadge, @1);
    sentBadge = sentNotice.content.badge;
    noticeReply(nil);
    [self drainMainQueue];
    XCTAssertEqualObjects(sentBadge, @1);
}
- (void)testDelayedDeliveryCannotRestoreBadgeAfterDisable {
    ImBackground *owner = [ImBackground new];
    [owner setValue:@YES forKey:@"enabled"];
    owner.retained = YES;
    [owner setValue:[ProbeTask new] forKey:@"task"];
    probeOpen = YES;
    probeNotice = YES;
    probeUnread = 3;
    deferNotice = YES;
    [owner poll];
    [self drainMainQueue];
    XCTAssertNotNil(sentNotice);
    [owner performSelector:NSSelectorFromString(@"disable")];
    // The OS can finish applying the old notification after disable.
    sentBadge = sentNotice.content.badge;
    noticeReply(nil);
    [self drainMainQueue];
    XCTAssertEqualObjects(sentBadge, @0);
}
- (void)testDisablementDropsAnAlreadyQueuedAlert {
    ImBackground *owner = [ImBackground new];
    [owner setValue:@YES forKey:@"enabled"];
    owner.retained = YES;
    [owner setValue:[ProbeTask new] forKey:@"task"];
    probeNotice = YES;
    [owner poll];
    [owner setValue:@NO forKey:@"enabled"];
    [self drainMainQueue];
    XCTAssertNil(sentNotice);
}
- (void)testCloseProfileRemainsAvailableAfterCancelledAuthentication {
    ImBackground *owner = [ImBackground new];
    owner.retained = YES;
    UIView *cover = [UIView new];
    __block BOOL closed = NO;
    [owner showUnlockButtonIn:cover completion:^{}
        close:^{ closed = YES; }];
    UIStackView *stack = (id)cover.subviews.firstObject;
    UIButton *close = (id)stack.arrangedSubviews.lastObject;
    XCTAssertEqualObjects(close.currentTitle, @"Close profile");
    [close sendActionsForControlEvents:UIControlEventTouchUpInside];
    XCTAssertTrue(closed);
    XCTAssertEqual(probeCloses, 1u);
    XCTAssertFalse(owner.retained);
}
@end
