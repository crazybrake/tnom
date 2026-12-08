#import <UIKit/UIKit.h>

#import "../../native/MessageMenu.h"
BOOL probeValid = YES;
BOOL probeDelete = YES;
uint32_t probeKind;
uint32_t probeDisabled;
uint64_t probeToken = 7;
NSArray<UILabel *> *fixtureMessages;
size_t im_ios_message_menu(float x, float y, ImMessageTarget *target,
                           uint8_t *text, size_t capacity) {
    if (!probeValid || x < 20 || y < 20) return 0;
    UILabel *chosen = nil;
    for (UILabel *label in fixtureMessages) {
        if (CGRectContainsPoint(label.frame, CGPointMake(x, y))) {
            chosen = label;
            break;
        }
    }
    BOOL chat = probeKind != 0 || chosen.tag == 3;
    const char *sample = chosen ? chosen.text.UTF8String
        : chat ? "Bob" : "hello 🌍";
    size_t length = strlen(sample);
    CGRect rect = chosen ? chosen.frame : CGRectMake(20, 20, 180, 64);
    *target = (ImMessageTarget){rect.origin.x, rect.origin.y,
        rect.size.width, rect.size.height, probeToken, probeDelete};
    target->kind = chat ? (probeKind ?: 1) : 0;
    target->chatActions = chat ? (1 << 1) | (1 << 4) | (1 << 7) : 0;
    target->disabledActions = probeDisabled;
    target->leaveBlocked = probeDisabled != 0;
    if (capacity >= length) memcpy(text, sample, length);
    return length;
}
bool im_ios_message_menu_valid(uint64_t token) {
    return probeValid && token == probeToken;
}
bool im_ios_message_menu_action(uint64_t token, uint32_t action) {
    if (!im_ios_message_menu_valid(token)) return false;
    if (action) {
        UILabel *status = fixtureMessages.firstObject;
        status.accessibilityValue = [NSString
            stringWithFormat:@"chosen %u", action];
    }
    return true;
}
void gpui_ios_hide_keyboard(void *window) {
    // Model the backend hide request with a real UIKit responder.
    [(__bridge UIView *)window endEditing:YES];
}

@interface BackgroundHost : UIResponder <UIApplicationDelegate>
@end
@implementation BackgroundHost
@end

@interface BackgroundScene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@property(nonatomic, strong) ImMessageMenu *menu;
@end
@implementation BackgroundScene
- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
                 options:(UISceneConnectionOptions *)options {
    self.window = [[UIWindow alloc]
        initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = [UIViewController new];
    [self.window makeKeyAndVisible];
    UIView *host = self.window.rootViewController.view;
    host.backgroundColor = UIColor.systemBackgroundColor;
    NSMutableArray *labels = [NSMutableArray array];
    NSArray *texts = @[@"hello 🌍", @"bottom message",
        [@"long message line\n" stringByPaddingToLength:4000
            withString:@"long message line\n" startingAtIndex:0], @"Bob"];
    CGFloat ys[] = {120, host.bounds.size.height - 100,
                    host.bounds.size.height / 2, 240};
    for (NSUInteger i = 0; i < texts.count; i++) {
        UILabel *label = [[UILabel alloc]
            initWithFrame:CGRectMake(24, ys[i], 220, 64)];
        label.text = texts[i];
        label.tag = i;
        if (i == 3) {
            label.frame = CGRectMake(24, ys[i],
                host.bounds.size.width - 48, 64);
            label.autoresizingMask = UIViewAutoresizingFlexibleWidth;
            label.text = @"        Bob";
            UIView *avatar = [[UIView alloc]
                initWithFrame:CGRectMake(8, 10, 44, 44)];
            avatar.backgroundColor = [UIColor colorWithRed:1 green:0.3
                blue:0 alpha:1];
            avatar.layer.cornerRadius = 22;
            [label addSubview:avatar];
        }
        label.numberOfLines = 2;
        label.backgroundColor = UIColor.secondarySystemBackgroundColor;
        label.accessibilityIdentifier = [NSString
            stringWithFormat:@"fixture-message-%lu", (unsigned long)i];
        [host addSubview:label];
        [labels addObject:label];
    }
    fixtureMessages = labels;
    UITextField *composer = [[UITextField alloc]
        initWithFrame:CGRectMake(24, 320, 260, 44)];
    composer.borderStyle = UITextBorderStyleRoundedRect;
    composer.accessibilityIdentifier = @"fixture-composer";
    [host addSubview:composer];
    self.menu = [[ImMessageMenu alloc]
        initWithView:host window:(__bridge void *)host];
}
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, @"BackgroundHost");
    }
}
