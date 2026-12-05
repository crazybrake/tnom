#import <UIKit/UIKit.h>

BOOL probeOpen;
BOOL probeNotice;
BOOL probeNetwork;
NSUInteger probeCloses;
int64_t probeUnread;
int64_t im_ios_unread_count(void) { return probeUnread; }

bool im_ios_session_open(void) { return probeOpen; }
bool im_ios_take_notice(void) {
    BOOL value = probeNotice;
    probeNotice = NO;
    return value;
}
void im_ios_network(bool active) { probeNetwork = active; }
void im_ios_close_profile(void) { probeCloses++; }

@interface BackgroundHost : UIResponder <UIApplicationDelegate>
@end
@implementation BackgroundHost
@end

@interface BackgroundScene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end
@implementation BackgroundScene
- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
                 options:(UISceneConnectionOptions *)options {
    self.window = [[UIWindow alloc]
        initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = [UIViewController new];
    [self.window makeKeyAndVisible];
}
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, @"BackgroundHost");
    }
}
