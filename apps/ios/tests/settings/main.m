#import "../../native/Settings.h"

ImSettings *fixtureSettings;
UINavigationController *fixtureNavigation;
NSMutableDictionary *fixtureData;
static BOOL valid;
static uint64_t activeToken;
void FixtureInvalidate(void) { valid = NO; }
uint64_t im_ios_settings_open(uint64_t source) {
    if (source != 42 || valid) return 0;
    valid = YES;
    return ++activeToken;
}
size_t im_ios_settings_snapshot(uint64_t token, uint8_t *out,
                               size_t capacity) {
    if (!valid || token != activeToken) return 0;
    NSData *data = [NSJSONSerialization dataWithJSONObject:fixtureData
        options:0 error:nil];
    if (out && capacity >= data.length)
        memcpy(out, data.bytes, data.length);
    return data.length;
}
bool im_ios_settings_action(uint64_t token, const uint8_t *input,
                             size_t length) {
    if (!valid || token != activeToken) return false;
    NSDictionary *request = [NSJSONSerialization JSONObjectWithData:
        [NSData dataWithBytes:input length:length] options:0 error:nil];
    if ([request[@"op"] isEqual:@"code_warning"])
        fixtureData[@"code_warning"] = request[@"on"];
    if ([request[@"op"] isEqual:@"theme"])
        fixtureData[@"theme"] = request[@"choice"];
    if ([request[@"op"] isEqual:@"bridges"])
        fixtureData[@"bridge_mode"] = request[@"mode"];
    if ([request[@"op"] isEqual:@"background"])
        fixtureData[@"background"] = request[@"color"];
    if ([request[@"op"] isEqual:@"add_bridge"])
        fixtureData[@"tor"] = @[@"Bridge line added"];
    return request != nil;
}
void im_ios_settings_close(uint64_t token) {
    if (token == activeToken) valid = NO;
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
    fixtureData = [@{@"version":@"Test version", @"theme":@0,
        @"notifications":@NO, @"code_warning":@YES,
        @"connection":@"Connected", @"servers":@[], @"devices":@[],
        @"transfers":@[], @"tor":@[@"Tor ready"],
        @"bridge_mode":@"off", @"busy":@NO} mutableCopy];
    UIViewController *root = [UIViewController new];
    root.view.backgroundColor = UIColor.systemBackgroundColor;
    UIButton *open = [UIButton buttonWithType:UIButtonTypeSystem];
    [open setTitle:@"Open Settings" forState:UIControlStateNormal];
    open.accessibilityIdentifier = @"fixture-open-settings";
    open.frame = CGRectMake(40, 100, 240, 60);
    [open addTarget:self action:@selector(open) forControlEvents:
        UIControlEventTouchUpInside];
    [root.view addSubview:open];
    fixtureNavigation = [[UINavigationController alloc]
        initWithRootViewController:root];
    fixtureNavigation.navigationBarHidden = YES;
    fixtureSettings = [[ImSettings alloc]
        initWithNavigation:fixtureNavigation];
    self.window = [[UIWindow alloc] initWithFrame:UIScreen.mainScreen.bounds];
    self.window.rootViewController = fixtureNavigation;
    [self.window makeKeyAndVisible];
    [NSTimer scheduledTimerWithTimeInterval:0.05 repeats:YES
        block:^(NSTimer *timer) { [fixtureSettings poll]; }];
    return YES;
}
- (void)open { [fixtureSettings openSource:42]; }
@end
int main(int argc, char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil,
            NSStringFromClass(FixtureApp.class));
    }
}
