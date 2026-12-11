#import "../../native/Participant.h"

static NSMutableDictionary *fixture;
static BOOL valid;
uint64_t im_ios_participant_open(uint64_t source) {
    valid = source == 42;
    return valid ? 77 : 0;
}
size_t im_ios_participant_snapshot(uint64_t token, uint8_t *output,
                                  size_t capacity) {
    if (!valid || token != 77) return 0;
    NSData *data = [NSJSONSerialization dataWithJSONObject:fixture
        options:0 error:nil];
    if (output && capacity >= data.length) {
        memcpy(output, data.bytes, data.length);
    }
    return data.length;
}
bool im_ios_participant_action(uint64_t token, uint32_t code,
                               const uint8_t *text, size_t length) {
    if (!valid || token != 77) return false;
    if (code == 2) {
        NSString *alias = [[NSString alloc] initWithBytes:text
            length:length encoding:NSUTF8StringEncoding];
        fixture[@"alias"] = alias;
        fixture[@"name"] = alias.length ? alias : @"Amy";
    }
    if (code == 1) fixture[@"verification"] = @{
        @"emoji": @[@"🍎 🔵"], @"words": @[@"apple blue"],
        @"hex": @[@"0123 4567"]};
    if (code == 12) {
        fixture[@"verified"] = @YES;
        if ([fixture[@"direct"] boolValue]) {
            fixture[@"identity"] = @"Verified";
        }
    }
    if (code >= 100) {
        for (NSArray *colors in fixture[@"appearance"]) {
            NSInteger base = [colors.firstObject[@"code"] intValue] / 100;
            if (base != code / 100) {
                continue;
            }
            for (NSMutableDictionary *color in colors) {
                color[@"selected"] = @([color[@"code"] intValue] == code);
            }
        }
    }
    if (code == 12 || code == 13) {
        fixture[@"verification"] = NSNull.null;
    }
    return true;
}
void im_ios_participant_close(uint64_t token) { valid = NO; }

@interface ParticipantHost : UIResponder <UIApplicationDelegate>
@property(nonatomic, strong) UIWindow *window;
@property(nonatomic, strong) ImParticipant *participant;
@property(nonatomic, strong) NSTimer *timer;
@end
@implementation ParticipantHost
- (BOOL)application:(UIApplication *)application
    didFinishLaunchingWithOptions:(NSDictionary *)options {
    fixture = [@{@"name": @"Amy", @"header": @[@"Amy", @"rabbit"],
        @"alias": @"", @"role": @"member", @"verified": @NO,
        @"devices": @2, @"dark": @YES,
        @"verification": NSNull.null, @"notice": NSNull.null,
        @"actions": @[
            @{@"code": @1, @"title": @"Verify", @"reason": NSNull.null},
            @{@"code": @2, @"title": @"Set Alias",
                @"reason": NSNull.null},
            @{@"code": @4, @"title": @"Make Owner",
                @"reason": NSNull.null},
            @{@"code": @5, @"title": @"Make Admin",
                @"reason": NSNull.null},
            @{@"code": @8, @"title": @"Remove", @"reason": NSNull.null},
            @{@"code": @10, @"title": @"Invite to my server",
                @"reason": @"No invitations left"}]} mutableCopy];
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--direct"]) {
        fixture[@"direct"] = @YES;
        fixture[@"title"] = @"Info";
        fixture[@"alias"] = @"Amy";
        fixture[@"editor_title"] = @"Chat name";
        fixture[@"editor_help"] = @"Only on this device. Leave empty to "
            "restore the default name.";
        fixture[@"identity"] = @"Identity changed";
        fixture[@"identity_changed"] = @YES;
        fixture[@"remove_message"] = @"The chat and its history go from "
            "this device. The other person sees that you left, and cannot "
            "write to you in this chat again.";
        fixture[@"server"] = @{@"address": @"fixture.example:443",
            @"invitations": @"Invitations: 2 left"};
        BOOL pending = [NSProcessInfo.processInfo.arguments
            containsObject:@"--pending"];
        fixture[@"actions"] = @[
            @{@"code": @1, @"title": @"Verify", @"reason": pending
                ? @"Waiting for the other person to connect."
                : NSNull.null},
            @{@"code": @2, @"title": @"Chat name", @"reason": NSNull.null},
            @{@"code": @40, @"title": @"Appearance",
                @"reason": NSNull.null},
            @{@"code": @8, @"title": @"Delete chat",
                @"reason": NSNull.null},
            @{@"code": @10, @"title": @"Invite to my server",
                @"reason": @"No invitations left"}];
        NSMutableArray *sections = [NSMutableArray new];
        for (NSNumber *base in @[@100, @200]) {
            [sections addObject:@[
                [@{@"code": base, @"title": @"Default",
                    @"color": NSNull.null,
                    @"selected": @YES} mutableCopy],
                [@{@"code": @(base.intValue + 2), @"title": @"Blue",
                    @"color": @0x1d4ed8, @"selected": @NO} mutableCopy]]];
        }
        fixture[@"appearance"] = sections;
    }
    return YES;
}
- (void)connect:(UIWindow *)window {
    self.window = window;
    UIViewController *chat = [UIViewController new];
    chat.view.backgroundColor = UIColor.systemBackgroundColor;
    UIButton *open = [UIButton buttonWithType:UIButtonTypeSystem];
    [open setTitle:@"Open Amy" forState:UIControlStateNormal];
    [open addTarget:self action:@selector(open)
        forControlEvents:UIControlEventTouchUpInside];
    open.frame = CGRectMake(40, 160, 200, 60);
    [chat.view addSubview:open];
    UINavigationController *navigation = [[UINavigationController alloc]
        initWithRootViewController:chat];
    navigation.navigationBarHidden = YES;
    self.window.rootViewController = navigation;
    self.participant = [[ImParticipant alloc]
        initWithNavigation:navigation];
    [self.window makeKeyAndVisible];
    __weak ParticipantHost *weakSelf = self;
    self.timer = [NSTimer scheduledTimerWithTimeInterval:.1 repeats:YES
        block:^(__unused NSTimer *timer) { [weakSelf.participant poll]; }];
}
- (void)open {
    [self.participant openSource:42];
    if (![NSProcessInfo.processInfo.arguments
        containsObject:@"--landscape"]) return;
    UIWindowScene *scene = self.window.windowScene;
    UIViewController *root = self.window.rootViewController;
    void (^rotate)(void) = ^{
        [root setNeedsUpdateOfSupportedInterfaceOrientations];
        UIWindowSceneGeometryPreferencesIOS *preferences =
            [[UIWindowSceneGeometryPreferencesIOS alloc]
                initWithInterfaceOrientations:
                    UIInterfaceOrientationMaskLandscapeLeft];
        [scene requestGeometryUpdateWithPreferences:preferences
            errorHandler:^(NSError *error) {
                NSLog(@"Fixture landscape request: %@", error);
            }];
    };
    id<UIViewControllerTransitionCoordinator> transition =
        root.transitionCoordinator;
    if (transition) {
        [transition animateAlongsideTransition:nil completion:
            ^(__unused id<UIViewControllerTransitionCoordinatorContext>
                context) {
                rotate();
            }];
    } else rotate();
}
@end
@interface ParticipantScene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end
@implementation ParticipantScene
- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
    options:(UISceneConnectionOptions *)options {
    self.window = [[UIWindow alloc]
        initWithWindowScene:(UIWindowScene *)scene];
    ParticipantHost *host = (ParticipantHost *)
        UIApplication.sharedApplication.delegate;
    [host connect:self.window];
}
@end
int main(int argc, char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil,
            NSStringFromClass(ParticipantHost.class));
    }
}
