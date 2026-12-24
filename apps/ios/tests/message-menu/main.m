#import "../../native/HeaderMenus.h"
#import <UIKit/UIKit.h>

#import "../../native/MessageMenu.h"
bool im_ios_header_colors(ImHeaderColors *colors) {
    *colors = (ImHeaderColors){{0.23, 0.51, 0.96, 1}, {1, 1, 1, 1}};
    return true;
}
BOOL probeValid = YES;
BOOL probeDelete = YES;
uint32_t probeKind;
uint32_t probeDisabled;
uint64_t probeToken = 7;
NSArray<UILabel *> *fixtureMessages;
BOOL listSearchProbeVisible = NO;
BOOL listSearchProbeActive = YES;
CGFloat listSearchProbeHeight = 44;
CGRect listSearchProbeClip = {0, 0, 400, 900};
NSString *listSearchProbeText = @"";
size_t im_ios_list_search(ImListSearchTarget *target, uint8_t *text,
                          size_t capacity) {
    if (!listSearchProbeVisible) return 0;
    *target = (ImListSearchTarget){
        .x = 16, .y = listSearchProbeActive ? 80 : 140,
        .width = 350, .height = listSearchProbeHeight,
        .clipX = listSearchProbeClip.origin.x,
        .clipY = listSearchProbeClip.origin.y,
        .clipWidth = listSearchProbeClip.size.width,
        .clipHeight = listSearchProbeClip.size.height,
        .active = listSearchProbeActive};
    NSData *data = [listSearchProbeText
        dataUsingEncoding:NSUTF8StringEncoding];
    if (text && capacity >= data.length + 1) {
        memcpy(text, data.bytes, data.length);
        text[data.length] = 0;
    }
    return data.length + 1;
}
bool im_ios_list_search_edit(const uint8_t *text, size_t length,
                             uint32_t command) {
    if (!listSearchProbeVisible) return false;
    if (command == 3) listSearchProbeActive = YES;
    else if (command == 0)
        listSearchProbeText = [[NSString alloc] initWithBytes:text
            length:length encoding:NSUTF8StringEncoding];
    else listSearchProbeVisible = NO;
    return true;
}
BOOL headerProbeVisible = NO;
uint64_t headerProbeToken = 9001;
uint32_t headerProbeSlot = 1, headerProbeKind = 5;
uint32_t headerProbeActions = 0x3e, headerProbeDisabled = 0;
CGRect headerProbeFrame;
size_t im_ios_header_menu(uint32_t slot, ImMessageTarget *target,
                          uint8_t *text, size_t capacity) {
    if (!headerProbeVisible || slot != headerProbeSlot) return 0;
    const char *title = headerProbeKind == 5 ? "Chats" : "Team";
    size_t length = strlen(title);
    *target = (ImMessageTarget){headerProbeFrame.origin.x, headerProbeFrame.origin.y,
        headerProbeFrame.size.width, headerProbeFrame.size.height,
        headerProbeToken, false, headerProbeActions, headerProbeDisabled, headerProbeKind, false};
    if (text && capacity >= length) memcpy(text, title, length);
    return length;
}
bool im_ios_header_action(uint64_t token, uint32_t action) {
    if (!headerProbeVisible || token != headerProbeToken) return false;
    if (action == 0) return true;
    if (action > 7 || !(headerProbeActions & (1u << action)) || (headerProbeDisabled & (1u << action))) return false;
    fixtureMessages.firstObject.accessibilityValue = [NSString stringWithFormat:@"header chosen %u", action];
    headerProbeVisible = NO;
    return true;
}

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
    BOOL participant = probeKind == 3 || chosen.tag == 4;
    BOOL chat = !participant && ((probeKind == 1 || probeKind == 2) || chosen.tag == 3);
    const char *sample = participant
        ? "{\"name\":\"Amy\",\"title\":\"Amy\","
          "\"reasons\":{\"10\":\"No invitations left\"}}"
        : chosen ? chosen.text.UTF8String : chat ? "Bob" : "hello 🌍";
    size_t length = strlen(sample);
    CGRect rect = chosen ? chosen.frame : CGRectMake(20, 20, 180, 64);
    *target = (ImMessageTarget){rect.origin.x, rect.origin.y,
        rect.size.width, rect.size.height, probeToken, probeDelete};
    target->kind = participant ? 3 : probeKind == 4 ? 4 : chat ? (probeKind ?: 1) : 0;
    target->chatActions = chat ? (1 << 1) | (1 << 4) | (1 << 7) : 0;
    if (participant) target->chatActions = (1 << 1) | (1 << 4)
        | (1 << 8) | (1 << 10) | (1 << 11);
    target->disabledActions = probeDisabled;
    target->leaveBlocked = probeDisabled != 0;
    if (capacity >= length) memcpy(text, sample, length);
    return length;
}
size_t im_ios_member_menu(uint64_t token, ImMessageTarget *target,
                           uint8_t *text, size_t capacity) {
    if (!probeValid || token != probeToken) return 0;
    uint32_t previous = probeKind;
    probeKind = 3;
    size_t length = im_ios_message_menu(40, 40, target, text, capacity);
    probeKind = previous;
    target->x = 24; target->y = 410;
    target->width = 220; target->height = 44;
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
@property(nonatomic, strong) ImHeaderMenus *headers;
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
            withString:@"long message line\n" startingAtIndex:0],
            @"Bob", @"Amy"];
    CGFloat ys[] = {120, host.bounds.size.height - 100,
                    host.bounds.size.height / 2, 240, 520};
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
    UIButton *sender = [UIButton buttonWithType:UIButtonTypeSystem];
    sender.frame = CGRectMake(24, 410, 220, 44);
    [sender setTitle:@"Amy" forState:UIControlStateNormal];
    sender.accessibilityIdentifier = @"fixture-sender";
    [sender addTarget:self action:@selector(senderTapped)
        forControlEvents:UIControlEventTouchUpInside];
    [host addSubview:sender];
    NSArray *args = NSProcessInfo.processInfo.arguments;
    BOOL revealed = [args containsObject:@"--header-search-reveal"];
    if (revealed || [args containsObject:@"--header-search"] ||
        [args containsObject:@"--header-list"] ||
        [args containsObject:@"--header-chat"]) {
        listSearchProbeVisible = revealed ||
            [args containsObject:@"--header-search"];
        listSearchProbeActive = !revealed;
        headerProbeVisible = YES;
        BOOL chat = [args containsObject:@"--header-chat"];
        headerProbeSlot = chat ? 2 : 1;
        headerProbeKind = chat ? 2 : 5;
        headerProbeActions = chat ? (1u << 1) | (1u << 7) : 0x3e;
        headerProbeFrame =
            CGRectMake(host.bounds.size.width - 64, 72, 44, 44);
        self.headers = [[ImHeaderMenus alloc] initWithView:host];
        [self.headers poll];
        [NSTimer scheduledTimerWithTimeInterval:1.0 / 60.0
            target:self selector:@selector(pollHeaders:)
            userInfo:nil repeats:YES];
        UIButton *open = [UIButton buttonWithType:UIButtonTypeSystem];
        open.frame = CGRectMake(24, 610, 250, 44);
        [open setTitle:@"Open header menu" forState:UIControlStateNormal];
        [open addTarget:self action:@selector(openHeader)
            forControlEvents:UIControlEventTouchUpInside];
        [host addSubview:open];
    }
}
- (void)pollHeaders:(NSTimer *)timer { [self.headers poll]; }
- (void)openHeader { [self.headers openToken:headerProbeToken]; }
- (void)senderTapped { [self.menu presentMember:probeToken]; }
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, @"BackgroundHost");
    }
}

void gpui_ios_handle_touch(void *window, void *touch, void *event) {}
