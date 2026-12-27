#import "../../native/Settings.h"

ImSettings *fixtureSettings;
UINavigationController *fixtureNavigation;
NSMutableDictionary *fixtureData;
static BOOL valid;
static BOOL readyCode;
static BOOL wordsShown;
static BOOL lossAccepted;
static uint64_t activeToken;
static uint64_t nextRequest = 100;
static NSString *const FullCode = @"tnom:fixture-full-device-link-code";
static NSString *Leaf(uint8_t value) {
    uint8_t bytes[32]; memset(bytes,value,sizeof(bytes));
    NSString *text = [[NSData dataWithBytes:bytes length:32]
        base64EncodedStringWithOptions:0];
    return [[[text stringByReplacingOccurrencesOfString:@"+"
        withString:@"-"]
        stringByReplacingOccurrencesOfString:@"/" withString:@"_"]
        stringByReplacingOccurrencesOfString:@"=" withString:@""];
}
static NSDictionary *Auth(void) {
    id value = fixtureData[@"authorization"];
    return [value isKindOfClass:NSDictionary.class] ? value : nil;
}
void FixtureInvalidate(void) { valid = NO; }
void FixtureReset(void) {
    readyCode = NO; wordsShown = NO; lossAccepted = NO;
    fixtureData = [@{@"version":@"Test version", @"theme":@0,
        @"notifications":@NO, @"code_warning":@YES,
        @"connection":@"Connected", @"servers":@[
            @{@"key":Leaf(11), @"label":@"First server with a very long "
                @"name that must be truncated",
              @"status":@"Connected", @"connected":@YES,
              @"connecting":@NO, @"endpoint":@"first.example:443",
              @"route":@"Direct", @"transport":@"TLS",
              @"client_protocol":@4, @"registered":@YES,
              @"chat_tokens":@2, @"alias":NSNull.null},
            @{@"key":Leaf(12), @"label":@"Second server",
              @"status":@"Connecting…", @"connected":@NO,
              @"connecting":@YES, @"endpoint":@"second.onion:443",
              @"route":@"Tor", @"transport":@"TLS",
              @"client_protocol":@4, @"registered":@NO,
              @"chat_tokens":@0, @"alias":NSNull.null}],
        @"devices":@[
            @{@"leaf":Leaf(1),@"name":@"This phone",@"this":@YES,
              @"primary":@YES,@"added_at":@0},
            @{@"leaf":Leaf(2),@"name":@"Phone",@"this":@NO,
              @"primary":@NO,@"added_at":@1700000000},
            @{@"leaf":Leaf(3),@"name":@"Phone",@"this":@NO,
              @"primary":@NO,@"added_at":@1700001000}],
        @"backup":@{@"key":@NO, @"key_text":@"Recovery key: none",
            @"last_text":@"Last backup: none", @"can_make":@YES,
            @"asked":NSNull.null, @"writing":@NO, @"file":NSNull.null,
            @"failed":NSNull.null, @"panel":NSNull.null,
            @"notes":@[@"Limits of a backup"],
            @"write_down":@"Write the words down", @"words_text":
                NSNull.null, @"words_action":@"Type the words",
            @"words_title":@"Keys", @"words_lost":@"Words are lost",
            @"loss_text":NSNull.null, @"loss_action":@"Lose them",
            @"roots_error":NSNull.null, @"roots_pending":@NO},
        @"returning":@0, @"return_text":NSNull.null, @"replaced":@NO,
        @"replaced_text":NSNull.null, @"guide":NSNull.null,
        @"transfers":@[], @"tor":@[@"Tor ready"],
        @"bridge_mode":@"off", @"busy":@NO, @"can_join":@NO,
        @"has_code":@NO, @"link_problem":NSNull.null,
        @"authorization":NSNull.null, @"confirmation":NSNull.null,
        @"request":@0, @"submitted_request":@0,
        @"bio_attempts":@0, @"biometrics":@NO} mutableCopy];
    NSArray *arguments = NSProcessInfo.processInfo.arguments;
    fixtureData[@"biometrics"] =
        @([arguments containsObject:@"--biometrics"]);
    if ([arguments containsObject:@"--long-status"]) {
        NSMutableArray *servers = [fixtureData[@"servers"] mutableCopy];
        NSMutableDictionary *server = [servers[1] mutableCopy];
        server[@"status"] = @"No connection confirmed yet";
        servers[1] = server;
        fixtureData[@"servers"] = servers;
    }
    if ([arguments containsObject:@"--old-words"]) {
        NSString *needed = @"Type your 24 recovery words now. Until then "
            @"new backup files cannot bring your chats back";
        NSMutableDictionary *backup = [fixtureData[@"backup"] mutableCopy];
        [backup addEntriesFromDictionary:@{@"key":@YES,
            @"key_text":needed, @"words_text":needed,
            @"words_action":@"Type the 24 words",
            @"words_title":@"Keys of your chats",
            @"words_lost":@"I lost the words",
            @"loss_action":@"Make a new key"}];
        fixtureData[@"backup"] = backup;
        fixtureData[@"link_problem"] = needed;
        fixtureData[@"return_text"] = @"Coming back to 7 chats";
        fixtureData[@"guide"] = @{@"title":@"What happens now",
            @"lines":@[@"Your old messages are here. You can read them "
                @"without a network.", @"Your other devices leave the "
                @"chats. Link them again from this one."]};
    }
    if ([arguments containsObject:@"--dark-theme"])
        fixtureData[@"theme"] = @2;
    fixtureData[@"initial_connection"] =
        @([arguments containsObject:@"--connection-entry"]);
    if ([arguments containsObject:@"--long-address"]) {
        NSMutableArray *servers = [fixtureData[@"servers"] mutableCopy];
        NSMutableDictionary *server = [servers[1] mutableCopy];
        NSString *host = [@"a" stringByPaddingToLength:56
            withString:@"a" startingAtIndex:0];
        server[@"endpoint"] = [host stringByAppendingString:@".onion:443"];
        servers[1] = server;
        fixtureData[@"servers"] = servers;
    }
    if ([arguments containsObject:@"--snowflake"])
        fixtureData[@"bridge_mode"] = @"snowflake";
    if ([arguments containsObject:@"--empty"]) {
        fixtureData[@"devices"]=@[]; fixtureData[@"can_join"]=@YES;
    }
}
uint64_t im_ios_settings_pending(void) { return 0; }
uint64_t im_ios_settings_open(uint64_t source) {
    if (source != 42 || valid) return 0;
    valid = YES; readyCode = NO;
    fixtureData[@"has_code"] = @NO;
    fixtureData[@"authorization"] = NSNull.null;
    return ++activeToken;
}
size_t im_ios_settings_snapshot(uint64_t token, uint8_t *out,
                               size_t capacity) {
    if (!valid || token != activeToken) return 0;
    if (readyCode && [fixtureData[@"expires_at"] doubleValue] <=
        NSDate.date.timeIntervalSince1970) {
        readyCode = NO; fixtureData[@"has_code"] = @NO;
    }
    NSData *data = [NSJSONSerialization dataWithJSONObject:fixtureData
        options:0 error:nil];
    if (out && capacity >= data.length) memcpy(out,data.bytes,data.length);
    return data.length;
}
void im_ios_settings_cancel_authorization(uint64_t token) {
    if (!valid || token != activeToken) return;
    fixtureData[@"authorization"] = NSNull.null;
    fixtureData[@"error"] = NSNull.null;
}
bool im_ios_settings_action(uint64_t token, const uint8_t *input,
                            size_t length) {
    if (!valid || token != activeToken) return false;
    NSDictionary *request = [NSJSONSerialization JSONObjectWithData:
        [NSData dataWithBytes:input length:length] options:0 error:nil];
    if (!request) return false;
    NSString *op = request[@"op"];
    if ([@[@"select_server",@"reconnect",@"server_alias"]
        containsObject:op]) {
        NSDictionary *chosen = nil;
        for (NSDictionary *server in fixtureData[@"servers"])
            if ([server[@"key"] isEqual:request[@"key"]]) chosen = server;
        if (!chosen) return false;
        if ([op isEqual:@"select_server"])
            fixtureData[@"selected_server"] = chosen;
        else fixtureData[@"last_server_request"] = request;
        if ([op isEqual:@"server_alias"]) {
            NSMutableDictionary *named = [chosen mutableCopy];
            named[@"label"] = request[@"alias"];
            fixtureData[@"selected_server"] = named;
            fixtureData[@"submitted_request"] = @(++nextRequest);
            fixtureData[@"request"] = @(nextRequest);
            fixtureData[@"error"] = NSNull.null;
        }
        if ([op isEqual:@"reconnect"]) {
            fixtureData[@"submitted_request"] = @(++nextRequest);
            BOOL hold = [fixtureData[@"hold_reconnect"] boolValue] ||
                [NSProcessInfo.processInfo.arguments
                    containsObject:@"--busy-reconnect"];
            fixtureData[@"busy"] = @(hold);
            if (!hold) fixtureData[@"request"] = @(nextRequest);
        }
    }
    if ([op isEqual:@"code_warning"])
        fixtureData[@"code_warning"] = request[@"on"];
    if ([op isEqual:@"theme"]) fixtureData[@"theme"] = request[@"choice"];
    if ([op isEqual:@"bridges"])
        fixtureData[@"bridge_mode"] = request[@"mode"];
    if ([op isEqual:@"background"])
        fixtureData[@"background"] = request[@"color"];
    if ([op isEqual:@"add_bridge"])
        fixtureData[@"tor"] = @[@"Bridge line added"];
    if ([op isEqual:@"begin_link"] || [op isEqual:@"begin_remove"]) {
        NSMutableDictionary *auth = [@{@"request":@(++nextRequest),
            @"kind":[op isEqual:@"begin_link"] ? @"link" : @"remove"}
            mutableCopy];
        if (request[@"leaf"]) auth[@"leaf"] = request[@"leaf"];
        fixtureData[@"authorization"] = auth;
        fixtureData[@"submitted_request"] = @0;
        fixtureData[@"error"] = NSNull.null;
    }
    if ([op isEqual:@"cancel_authorization"])
        im_ios_settings_cancel_authorization(token);
    if ([op isEqual:@"confirm_link"]) {
        NSDictionary *expected = fixtureData[@"confirmation"];
        if (![expected isKindOfClass:NSDictionary.class] ||
            ![expected[@"name"] isEqual:request[@"name"]] ||
            ![expected[@"sas"] isEqual:request[@"sas"]]) return false;
        fixtureData[@"confirmation"] = NSNull.null;
        fixtureData[@"has_code"] = @NO; readyCode = NO;
        fixtureData[@"submitted_request"] = @(++nextRequest);
        fixtureData[@"request"] = @(nextRequest);
    }
    if ([op hasPrefix:@"backup_"]) {
        NSMutableDictionary *backup = [fixtureData[@"backup"] mutableCopy];
        BOOL needed = backup[@"words_text"] != NSNull.null;
        BOOL loss = [backup[@"panel"] isEqual:@"loss"];
        if ([op isEqual:@"backup_old"] ||
            ([op isEqual:@"backup_key"] && needed)) {
            backup[@"panel"] = @"words";
            backup[@"roots_error"] = NSNull.null;
        } else if ([op isEqual:@"backup_lost"]) {
            backup[@"panel"] = @"loss";
            backup[@"loss_text"] = @"Three chats are lost";
        } else if ([op isEqual:@"backup_key"] ||
            ([op isEqual:@"backup_accept_loss"] && loss)) {
            lossAccepted = loss;
            backup[@"panel"] = @"key";
            backup[@"asked"] = @[@3,@11,@20]; wordsShown = YES;
        } else if ([op isEqual:@"backup_written"]) wordsShown = NO;
        else if ([op isEqual:@"backup_cancel"]) {
            backup[@"asked"] = NSNull.null; wordsShown = NO;
            backup[@"panel"] = NSNull.null;
        } else if ([op isEqual:@"backup_share"])
            backup[@"writing"] = @YES;
        else if ([op isEqual:@"backup_sent"]) {
            backup[@"writing"] = @NO; backup[@"sent"] = request[@"sent"];
        }
        fixtureData[@"backup"] = backup;
    }
    if ([op isEqual:@"history_retry"])
        fixtureData[@"history"] = @"History requested";
    return true;
}
size_t im_ios_settings_words(uint64_t token, uint8_t *output,
                             size_t capacity) {
    if (!valid || token != activeToken || !wordsShown) return 0;
    NSMutableArray *all = [NSMutableArray new];
    for (int n = 1; n <= 24; ++n)
        [all addObject:[NSString stringWithFormat:@"word%d",n]];
    NSData *data = [[all componentsJoinedByString:@" "]
        dataUsingEncoding:NSUTF8StringEncoding];
    if (output && capacity >= data.length)
        memcpy(output,data.bytes,data.length);
    return data.length;
}
bool im_ios_settings_recovery(uint64_t token, const uint8_t *input,
                              size_t length) {
    if (!valid || token != activeToken) return false;
    NSString *text = [[NSString alloc] initWithBytes:input length:length
        encoding:NSUTF8StringEncoding];
    if (![text isEqual:@"word3 word11 word20"]) {
        fixtureData[@"error"] = @"These are not the asked words";
        return false;
    }
    NSMutableDictionary *backup = [fixtureData[@"backup"] mutableCopy];
    backup[@"asked"] = NSNull.null; backup[@"key"] = @YES;
    backup[@"panel"] = NSNull.null;
    fixtureData[@"loss_accepted"] = @(lossAccepted);
    fixtureData[@"backup"] = backup; fixtureData[@"error"] = NSNull.null;
    return true;
}
bool im_ios_settings_old_words(uint64_t token, const uint8_t *input,
                               size_t length) {
    if (!valid || token != activeToken) return false;
    NSString *text = [[NSString alloc] initWithBytes:input length:length
        encoding:NSUTF8StringEncoding];
    BOOL right = [text isEqual:@"old words"];
    NSMutableDictionary *backup = [fixtureData[@"backup"] mutableCopy];
    backup[@"roots_pending"] = @(right);
    backup[@"roots_error"] = right ? NSNull.null : @"Wrong word";
    fixtureData[@"backup"] = backup;
    return right;
}
bool im_ios_settings_password(uint64_t token, uint64_t request,
                              const uint8_t *input, size_t length) {
    NSDictionary *auth = Auth();
    if (!valid || token != activeToken ||
        [auth[@"request"] unsignedLongLongValue] != request) return false;
    uint64_t job = ++nextRequest;
    fixtureData[@"submitted_request"] = @(job);
    NSString *password = [[NSString alloc] initWithBytes:input
        length:length encoding:NSUTF8StringEncoding];
    void (^reply)(void) = ^{
        if (!valid || token != activeToken) return;
        fixtureData[@"busy"] = @NO; fixtureData[@"request"] = @(job);
        if ([Auth()[@"request"] unsignedLongLongValue] != request) return;
        if (![password isEqual:@"12345678"]) {
            fixtureData[@"error"] = @"Wrong password"; return;
        }
        fixtureData[@"error"] = NSNull.null;
        if ([auth[@"kind"] isEqual:@"remove"]) {
            NSMutableArray *devices =
                [fixtureData[@"devices"] mutableCopy];
            NSIndexSet *removed = [devices indexesOfObjectsPassingTest:
                ^BOOL(NSDictionary *device, NSUInteger n, BOOL *stop) {
                    return [device[@"leaf"] isEqual:auth[@"leaf"]];
                }];
            [devices removeObjectsAtIndexes:removed];
            fixtureData[@"devices"] = devices;
        } else {
            readyCode = YES; fixtureData[@"has_code"] = @YES;
            fixtureData[@"expires_at"] = @((uint64_t)
                NSDate.date.timeIntervalSince1970 + 300);
            fixtureData[@"expires_minutes"] = @5;
        }
    };
    if ([NSProcessInfo.processInfo.arguments
        containsObject:@"--slow-link"]) {
        fixtureData[@"busy"] = @YES;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW,NSEC_PER_SEC),
            dispatch_get_main_queue(),reply);
    } else reply();
    return true;
}
bool im_ios_settings_biometrics(uint64_t token, uint64_t request) {
    if (!valid || token != activeToken ||
        ![Auth()[@"kind"] isEqual:@"link"])
        return false;
    fixtureData[@"bio_attempts"] =
        @([fixtureData[@"bio_attempts"] intValue]+1);
    if ([NSProcessInfo.processInfo.arguments
        containsObject:@"--bio-success"])
        return im_ios_settings_password(token,request,
            (const uint8_t *)"12345678",8);
    fixtureData[@"error"] = @"Biometrics did not authorize linking. "
        @"Enter the profile password or try again.";
    return true;
}
bool im_ios_settings_join(uint64_t token, const uint8_t *code,
    size_t codeLength, const uint8_t *name, size_t nameLength) {
    if (!valid || token != activeToken) return false;
    NSString *text = [[NSString alloc] initWithBytes:code length:codeLength
        encoding:NSUTF8StringEncoding];
    if (![text isEqual:@"tnom:fixture-link"]) {
        fixtureData[@"error"] = @"This is not a link code"; return false;
    }
    fixtureData[@"submitted_request"] = @(++nextRequest);
    fixtureData[@"request"] = @(nextRequest);
    fixtureData[@"sas"] = @"123 456";
    fixtureData[@"can_join"] = @NO;
    fixtureData[@"error"] = NSNull.null;
    return true;
}
size_t im_ios_settings_code(uint64_t token, uint8_t *output,
                            size_t capacity) {
    if (!valid || token != activeToken || !readyCode) return 0;
    NSData *code = [FullCode dataUsingEncoding:NSUTF8StringEncoding];
    if (output && capacity >= code.length)
        memcpy(output,code.bytes,code.length);
    return code.length;
}
void im_ios_settings_close(uint64_t token) {
    if (token == activeToken) { valid = NO; readyCode = NO; }
}
void im_native_notification_settings(void) {
    fixtureData[@"notification_opened"] = @YES;
}
bool im_native_background_enabled(void) { return false; }
@interface FixtureApp : UIResponder <UIApplicationDelegate>
@property(nonatomic, strong) UIWindow *window;
@end
@implementation FixtureApp
- (BOOL)application:(UIApplication *)app
    didFinishLaunchingWithOptions:(NSDictionary *)options {
    FixtureReset();
    UIViewController *root = [UIViewController new];
    root.view.backgroundColor = UIColor.systemBackgroundColor;
    if ([fixtureData[@"theme"] integerValue] == 2)
        root.overrideUserInterfaceStyle = UIUserInterfaceStyleDark;
    UIButton *open = [UIButton buttonWithType:UIButtonTypeSystem];
    [open setTitle:@"Open Settings" forState:UIControlStateNormal];
    open.accessibilityIdentifier = @"fixture-open-settings";
    open.frame = CGRectMake(40,100,240,60);
    [open addTarget:self action:@selector(open) forControlEvents:
        UIControlEventTouchUpInside];
    [root.view addSubview:open];
    fixtureNavigation = [[UINavigationController alloc]
        initWithRootViewController:root];
    fixtureNavigation.navigationBarHidden = YES;
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--large-text"])
        fixtureNavigation.traitOverrides.preferredContentSizeCategory =
            UIContentSizeCategoryExtraExtraExtraLarge;
    fixtureSettings = [[ImSettings alloc]
        initWithNavigation:fixtureNavigation];
    self.window = [[UIWindow alloc]
        initWithFrame:UIScreen.mainScreen.bounds];
    self.window.rootViewController = fixtureNavigation;
    [self.window makeKeyAndVisible];
    [NSTimer scheduledTimerWithTimeInterval:0.05 repeats:YES
        block:^(NSTimer *timer) { [fixtureSettings poll]; }];
    return YES;
}
- (void)open { [fixtureSettings openSource:42]; }
@end
int main(int argc,char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc,argv,nil,
            NSStringFromClass(FixtureApp.class));
    }
}
