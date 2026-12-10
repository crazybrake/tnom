#import "../../native/Composer.h"
#import "../../native/MessageMenu.h"

ImComposerTarget fixture = { .token = 1, .revision = 1,
    .x = 24, .y = 140, .width = 280, .height = 44, .fontSize = 17,
    .foreground = {0, 0, 0, 1}, .background = {1, 1, 1, 1},
    .border = {0.5, 0.5, 0.5, 1}, .accent = {0, 0.3, 1, 1} };
NSString *draft = @"";
NSString *sent;
UILabel *status;
BOOL visible = YES;
BOOL pastedAllowed = YES;
bool im_ios_composer_snapshot(ImComposerTarget *target,
                              uint8_t *text, size_t capacity) {
    if (!visible) return NO;
    NSData *data = [draft dataUsingEncoding:NSUTF8StringEncoding];
    fixture.length = data.length;
    *target = fixture;
    if (text && capacity >= data.length)
        memcpy(text, data.bytes, data.length);
    return YES;
}
bool im_ios_composer_event(uint64_t token, uint64_t revision,
    uint64_t sequence, const uint8_t *text, size_t length,
    uint32_t command, float height, bool focused) {
    if (token != fixture.token || revision != fixture.revision) return NO;
    if (command == 3) return pastedAllowed;
    if (command == 5) { fixture.height = height; return YES; }
    if (command == 4) { fixture.focused = focused; return YES; }
    if (command > 1) return YES;
    if (sequence <= fixture.sequence) return NO;
    fixture.sequence = sequence;
    draft = [[NSString alloc] initWithBytes:text length:length
        encoding:NSUTF8StringEncoding] ?: @"";
    if (command == 1) {
        sent = draft;
        status.text = draft;
    }
    return YES;
}
void *gpui_ios_text_input_view(void *window) { return NULL; }
void gpui_ios_handle_key_event(void *window, uint32_t code,
                              uint32_t modifiers, bool down) {}

size_t im_ios_message_menu(float x, float y, ImMessageTarget *target,
                           uint8_t *text, size_t capacity) {
    if (y < 80 || y > 120) return 0;
    *target = (ImMessageTarget){24, 80, 220, 40, 9, NO};
    if (text && capacity >= 7) memcpy(text, "message", 7);
    return 7;
}
size_t im_ios_member_menu(uint64_t token, ImMessageTarget *target,
                           uint8_t *text, size_t capacity) { return 0; }
bool im_ios_message_menu_valid(uint64_t token) { return token == 9; }
bool im_ios_message_menu_action(uint64_t token, uint32_t action) {
    return token == 9;
}

@interface ComposerApp : UIResponder <UIApplicationDelegate>
@end
@implementation ComposerApp
@end
@interface ComposerScene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@property(nonatomic, strong) ImComposer *composer;
@property(nonatomic, strong) ImMessageMenu *menu;
@property(nonatomic, strong) CADisplayLink *frames;
@end
@implementation ComposerScene
- (void)scene:(UIScene *)scene willConnectToSession:(UISceneSession *)s
    options:(UISceneConnectionOptions *)o {
    self.window = [[UIWindow alloc]
        initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = [UIViewController new];
    [self.window makeKeyAndVisible];
    UIView *view = self.window.rootViewController.view;
    view.backgroundColor = UIColor.systemBackgroundColor;
    self.composer = [[ImComposer alloc] initWithView:view window:NULL];
    UILabel *message = [[UILabel alloc]
        initWithFrame:CGRectMake(24, 80, 220, 40)];
    message.text = @"message";
    message.accessibilityIdentifier = @"fixture-message";
    [view addSubview:message];
    self.menu = [[ImMessageMenu alloc] initWithView:view window:NULL];
    UIButton *send = [UIButton buttonWithType:UIButtonTypeSystem];
    send.frame = CGRectMake(310, 140, 70, 44);
    [send setTitle:@"Send" forState:UIControlStateNormal];
    [send addTarget:self action:@selector(send)
        forControlEvents:UIControlEventTouchUpInside];
    [view addSubview:send];
    status = [[UILabel alloc] initWithFrame:CGRectMake(24, 240, 350, 60)];
    status.numberOfLines = 0;
    status.accessibilityIdentifier = @"sent-message";
    [view addSubview:status];
    if (NSProcessInfo.processInfo.environment[@"UI_TEST"]) {
        self.frames = [CADisplayLink displayLinkWithTarget:self
            selector:@selector(frame)];
        [self.frames addToRunLoop:NSRunLoop.mainRunLoop
            forMode:NSRunLoopCommonModes];
    }
}
- (void)frame { [self.composer poll]; }
- (void)send { [self.composer send]; }
@end
int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, @"ComposerApp");
    }
}
