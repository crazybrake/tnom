#import "../../native/Participant.h"

static NSString *FixtureServerKey(unsigned char value) {
    NSMutableString *key = [NSMutableString new];
    for (int i = 0; i < 32; ++i) [key appendFormat:@"%02x", value];
    return key;
}

static NSMutableDictionary *fixture;
static BOOL valid;
static uint64_t activeToken = 76;
uint64_t im_ios_participant_open(uint64_t source) {
    valid = source == 42;
    if (!valid)
        return 0;
    ++activeToken;
    if (fixture[@"personal_invitation"]) {
        fixture[@"personal_invitation"][@"invitation"] = NSNull.null;
        fixture[@"personal_invitation"][@"error"] = NSNull.null;
        fixture[@"personal_invitation"][@"pending"] = @NO;
    }
    return activeToken;
}
size_t im_ios_participant_snapshot(uint64_t token, uint8_t *output,
                                  size_t capacity) {
    if (!valid || token != activeToken)
        return 0;
    NSData *data = [NSJSONSerialization dataWithJSONObject:fixture
        options:0 error:nil];
    if (output && capacity >= data.length) {
        memcpy(output, data.bytes, data.length);
    }
    return data.length;
}
bool im_ios_participant_action(uint64_t token, uint32_t code,
                               const uint8_t *text, size_t length) {
    if (!valid || token != activeToken)
        return false;
    NSMutableDictionary *group = fixture[@"group_info"];
    NSString *value = [[NSString alloc] initWithBytes:text
        length:length encoding:NSUTF8StringEncoding] ?: @"";
    NSMutableDictionary *invitation = fixture[@"personal_invitation"];
    if (invitation) {
        if (code != 100)
            return false;
        NSDictionary *input = [NSJSONSerialization
            JSONObjectWithData:[value
                                   dataUsingEncoding:NSUTF8StringEncoding]
                       options:0
                         error:nil];
        if (!input || [invitation[@"busy"] boolValue])
            return false;
        invitation[@"busy"] = @YES;
        invitation[@"pending"] = @YES;
        invitation[@"error"] = NSNull.null;
        BOOL fail = [NSProcessInfo.processInfo.arguments
                        containsObject:@"--invite-fails"] &&
                    ![fixture[@"invite_failed_once"] boolValue];
        fixture[@"invite_failed_once"] = @YES;
        BOOL slow = [NSProcessInfo.processInfo.arguments
            containsObject:@"--invite-slow"];
        dispatch_after(
            dispatch_time(DISPATCH_TIME_NOW,
                          (int64_t)((slow ? 6 : .25) * NSEC_PER_SEC)),
            dispatch_get_main_queue(), ^{
              invitation[@"busy"] = @NO;
              invitation[@"pending"] = @NO;
              if (!valid || token != activeToken)
                  return;
              if (fail)
                  invitation[@"error"] =
                      @"Could not create invitation; try again.";
              else
                  invitation[@"invitation"] =
                      @"tnom:abcdefghijkl0123456789mnopqrstuvwx";
            });
        return true;
    }
    NSMutableDictionary *creation = fixture[@"creation"];
    if (creation) {
        NSDictionary *input = length ? [NSJSONSerialization JSONObjectWithData:[value dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil] : @{};
        if (code == 105) creation[@"last_server"] = value;
        if (code == 106) {
            NSString *serverID = value;
            NSMutableArray *kept = [NSMutableArray array];
            for (NSDictionary *server in creation[@"servers"]) if (![server[@"id"] isEqual:serverID]) [kept addObject:server];
            creation[@"servers"] = kept;
            if ([creation[@"last_server"] isEqual:serverID]) creation[@"last_server"] = NSNull.null;
        }
        if (code == 100) { creation[@"created"] = @"new-group"; creation[@"title"] = input[@"title"]; }
        if (code == 101 || code == 102) creation[@"invitation"] = @"tnom:abcdefghijkl0123456789mnopqrstuvwx";
        if (code == 103 && [NSProcessInfo.processInfo.arguments containsObject:@"--alias-fails"] && ![fixture[@"alias_failed_once"] boolValue]) {
            fixture[@"alias_failed_once"] = @YES;
            creation[@"notice"] = @"Could not save alias";
            return YES;
        }
        if (code == 103) creation[@"notice"] = NSNull.null;
        if (code == 103) for (NSMutableDictionary *server in creation[@"servers"]) {
            if ([server[@"id"] isEqual:input[@"server"]]) {
                NSString *alias = [input[@"alias"] stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
                server[@"alias"] = alias.length ? alias : (id)NSNull.null;
                server[@"name"] = alias.length ? alias : server[@"endpoint"];
            }
        }
        return YES;
    }
    if (group) {
        if (code == 64) fixture[@"member_selected"] = @YES;
        if (code == 65) fixture[@"member_selected"] = @NO;
        if (code == 50) group[@"title"] = value;
        if (code == 51) group[@"own_name"] = value;
        if (code == 52 || code == 53) {
            group[@"invitation"] = @"tnom:fixture-invitation";
        }
        if (code == 66) group[@"invitation"] = NSNull.null;
        for (NSDictionary *section in group[@"sections"]) {
            for (NSMutableDictionary *row in section[@"rows"]) {
                if ([row[@"code"] intValue] == code && code <= 54) {
                    row[@"detail"] = value;
                }
            }
        }
        if (code == 80) {
            NSMutableDictionary *right = group[@"rights"][0][@"rows"][0];
            right[@"on"] = @([value hasSuffix:@":1"]);
        }
    }
    if (code == 2) {
        NSString *alias = [[NSString alloc] initWithBytes:text
            length:length encoding:NSUTF8StringEncoding];
        fixture[@"alias"] = alias;
        fixture[@"name"] = alias.length ? alias : @"Amy";
    }
    if (code == 1) fixture[@"verification"] = @{
        @"emoji": @[@"🍎 🔵"], @"words": @[@"apple blue"],
        @"hex": @[@"0123 4567"]};
    if (code == 8 && [NSProcessInfo.processInfo.arguments
        containsObject:@"--unproved"]) {
        BOOL asked = fixture[@"remove_question"] != NSNull.null;
        fixture[@"remove_question"] = asked ? (id)NSNull.null
            : @"This group is not confirmed yet";
        if (asked) fixture[@"notice"] = @"Removal sent";
    }
    if (code == 14) fixture[@"remove_question"] = NSNull.null;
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
void im_ios_participant_close(uint64_t token) {
    if (token == activeToken)
        valid = NO;
}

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
        @"remove_question": NSNull.null,
        @"remove_anyway": @"Remove anyway",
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
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--group"]) {
        BOOL canLeave = [NSProcessInfo.processInfo.arguments
            containsObject:@"--can-leave"];
        NSMutableArray *rows = [NSMutableArray new];
        for (NSArray *definition in @[
            @[@50, @"Group name", @"Team"],
            @[@51, @"My name in this group", @"Tony"],
            @[@56, @"Members", @"2"],
            @[@52, @"Invite one person", @"One-time code"],
            @[@53, @"Create group link", @"Each join needs approval"],
            @[@57, @"Active invitations", @"1"],
            @[@58, @"Join requests", @"1"],
            @[@59, @"Admin rights", @"Permissions of the admin role"],
            @[@55, @"Leave group", @""]]) {
            [rows addObject:[@{@"code": definition[0],
                @"title": definition[1], @"detail": definition[2],
                @"payload": @"", @"reason": NSNull.null} mutableCopy]];
        }
        if (!canLeave) rows.lastObject[@"reason"] =
            @"Give the owner role to another member first";
        NSMutableDictionary *right = [@{@"code": @80,
            @"title": @"Send messages", @"on": @NO,
            @"payload": @"1:1", @"reason": NSNull.null} mutableCopy];
        fixture[@"group_info"] = [@{
            @"title": @"Team", @"own_name": @"Tony",
            @"local_name": @"Team", @"link_uses": @50, @"link_days": @7,
            @"busy": @NO, @"notice": NSNull.null,
            @"invitation": NSNull.null,
            @"leave_message":
                @"You stop getting the messages of this group.",
            @"sections": @[
                @{@"title": @"", @"rows": @[@{
                    @"code": @0, @"title": @"Team",
                    @"detail": @"2 members", @"header": @YES}]},
                @{@"title": @"", @"rows": rows}],
            @"members": @[@{@"rows": @[
                @{@"code": @64, @"title": @"Amy", @"detail": @"Member",
                    @"payload": @"amy"}]}],
            @"rights": @[@{@"rows": @[right]}],
            @"invites": @[@{@"rows": @[
                @{@"code": @70, @"title": @"One-time code",
                    @"detail": @"1 use left", @"payload": @"1:0"}]}],
            @"requests": @[@{@"rows": @[
                @{@"code": @71, @"title": @"Guest",
                    @"detail": @"A note and comparison code",
                    @"payload": @"1:0"}]}],
        } mutableCopy];
    }
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--creation"]) {
        fixture[@"creation"] = [@{@"created": NSNull.null, @"busy": @NO,
            @"pending": @NO, @"error": NSNull.null, @"notice": NSNull.null,
            @"invitation": NSNull.null, @"servers": @[
                [@{@"id": FixtureServerKey(1), @"name": @"First server", @"alias": NSNull.null,
                    @"endpoint": @"first.example:443", @"available": @YES, @"reason": NSNull.null, @"remove_problem": @"Device setup or sync uses this server"} mutableCopy],
                [@{@"id": FixtureServerKey(2), @"name": @"abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcd.onion:443", @"alias": NSNull.null,
                    @"endpoint": @"abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcd.onion:443", @"available": @YES, @"reason": NSNull.null} mutableCopy],
                [@{@"id": FixtureServerKey(3), @"name": @"No access", @"alias": NSNull.null,
                    @"endpoint": @"third.example:443", @"available": @NO, @"reason": @"Ask a member for access"} mutableCopy]]} mutableCopy];
    }
    if ([NSProcessInfo.processInfo.arguments
            containsObject:@"--invitation"]) {
        NSMutableArray *servers = [NSMutableArray new];
        for (int n = 1; n <= 2; ++n)
            [servers addObject:@{
                @"id" : FixtureServerKey(n),
                @"name" : n == 1 ? @"First server" : @"Second server",
                @"endpoint" : n == 1
                    ? @"first.example:443"
                    : @"abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwx"
                      @"yzabcd.onion:443",
                @"available" : @YES,
                @"reason" : NSNull.null,
                @"access_reason" : n == 1 ? NSNull.null
                                          : @"No invitations left"
            }];
        if ([NSProcessInfo.processInfo.arguments
                containsObject:@"--invite-one"])
            [servers removeLastObject];
        if ([NSProcessInfo.processInfo.arguments
                containsObject:@"--invite-zero"])
            [servers removeAllObjects];
        fixture[@"personal_invitation"] = [@{
            @"servers" : servers,
            @"with_access" : @NO,
            @"busy" : @NO,
            @"pending" : @NO,
            @"error" : NSNull.null,
            @"invitation" : NSNull.null
        } mutableCopy];
    }
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--unavailable-last"]) fixture[@"creation"][@"last_server"] = FixtureServerKey(3);
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--offline"]) {
        NSMutableDictionary *server = fixture[@"creation"][@"servers"][0];
        server[@"reason"] = @"Server is offline";
    }
    return YES;
}
- (void)inspectClipboard:(UIButton *)sender {
    sender.accessibilityValue = UIPasteboard.generalPasteboard.string;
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
    if ([NSProcessInfo.processInfo.arguments
            containsObject:@"--creation"] ||
        [NSProcessInfo.processInfo.arguments
            containsObject:@"--invitation"]) {
        UIButton *inspect = [UIButton buttonWithType:UIButtonTypeSystem];
        [inspect setTitle:@"Inspect clipboard" forState:UIControlStateNormal];
        [inspect addTarget:self action:@selector(inspectClipboard:) forControlEvents:UIControlEventTouchUpInside];
        inspect.frame = CGRectMake(40, 240, 300, 100);
        [chat.view addSubview:inspect];
    }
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
