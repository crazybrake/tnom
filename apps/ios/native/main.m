#import "Bridge.h"
#import <QuartzCore/QuartzCore.h>

@interface ImApp : UIResponder <UIApplicationDelegate>
@property(nonatomic, strong) CADisplayLink *frames;
@property(nonatomic, strong) NSTimer *pump;
@property(nonatomic, strong) UIView *cover;
@property(nonatomic, strong) UIWindow *window;
@property(nonatomic, assign) void *gpuiWindow;
@property(nonatomic, assign) CGRect keyboard;
@property(nonatomic, assign) UIBackgroundTaskIdentifier closing;
@property(nonatomic, assign) BOOL active;
@property(nonatomic, assign) BOOL closingProfile;
- (void)connectScene:(UIWindowScene *)scene;
- (void)resignActive;
- (void)enterBackground;
- (void)enterForeground;
- (void)becomeActive;
@end

@interface ImScene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

static void wakeFrame(void *context) {
    ImApp *app = (__bridge ImApp *)context;
    if (app.active) app.frames.paused = NO;
}

@implementation ImApp
- (void)showFailure {
    UIViewController *controller = [UIViewController new];
    controller.view.backgroundColor = UIColor.systemBackgroundColor;
    UILabel *label = [UILabel new];
    label.text = @"im could not open its protected profile. "
                  "Restart the app.";
    label.numberOfLines = 0;
    label.textAlignment = NSTextAlignmentCenter;
    label.frame = CGRectInset(self.window.bounds, 32, 100);
    label.autoresizingMask = UIViewAutoresizingFlexibleWidth |
                            UIViewAutoresizingFlexibleHeight;
    [controller.view addSubview:label];
    self.window.rootViewController = controller;
    [self.window makeKeyAndVisible];
}
- (BOOL)application:(UIApplication *)app
    didFinishLaunchingWithOptions:(NSDictionary *)options {
    self.closing = UIBackgroundTaskInvalid;
    return YES;
}
- (void)connectScene:(UIWindowScene *)scene {
    // Keep the one GPUI session if UIKit reconnects its scene.
    if (self.window) {
        self.window.windowScene = scene;
        [self.window makeKeyAndVisible];
        return;
    }
    self.window = [[UIWindow alloc] initWithWindowScene:scene];
    gpui_ios_set_embedded();
    NSFileManager *files = NSFileManager.defaultManager;
    NSURL *support = [files URLForDirectory:NSApplicationSupportDirectory
                                 inDomain:NSUserDomainMask
                        appropriateForURL:nil create:YES error:nil];
    NSURL *parent = [support URLByAppendingPathComponent:@"im"
                                           isDirectory:YES];
    NSError *error = nil;
    BOOL made = [files createDirectoryAtURL:parent
               withIntermediateDirectories:YES attributes:@{
                   NSFileProtectionKey: NSFileProtectionComplete
               } error:&error];
    BOOL protected = made && [files setAttributes:@{
        NSFileProtectionKey: NSFileProtectionComplete
    } ofItemAtPath:parent.path error:&error];
    BOOL excluded = protected && [parent setResourceValue:@YES
        forKey:NSURLIsExcludedFromBackupKey error:&error];
    NSURL *profileURL = [parent URLByAppendingPathComponent:@"default"];
    NSString *profile = profileURL.path;
    if (!excluded || im_ios_start(profile.UTF8String) != 0) {
        [self showFailure];
        return;
    }
    self.gpuiWindow = gpui_ios_get_window();
    UIViewController *controller = (__bridge UIViewController *)
        gpui_ios_view_controller(self.gpuiWindow);
    if (!controller) {
        [self showFailure];
        return;
    }
    self.window.rootViewController = controller;
    [self.window makeKeyAndVisible];
    self.frames = [CADisplayLink displayLinkWithTarget:self
                                            selector:@selector(frame)];
    gpui_ios_set_frame_waker(self.gpuiWindow, wakeFrame,
                            (__bridge void *)self);
    [self.frames addToRunLoop:NSRunLoop.mainRunLoop
                     forMode:NSRunLoopCommonModes];
    self.pump = [NSTimer timerWithTimeInterval:0.05 target:self
        selector:@selector(poll) userInfo:nil repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:self.pump
                          forMode:NSRunLoopCommonModes];
    [NSNotificationCenter.defaultCenter addObserver:self
        selector:@selector(keyboardChanged:)
        name:UIKeyboardWillChangeFrameNotification object:nil];
    [NSNotificationCenter.defaultCenter addObserver:self
        selector:@selector(keyboardHidden:)
        name:UIKeyboardWillHideNotification object:nil];
}
- (void)geometry {
    UIWindow *window = self.window;
    if (!window) return;
    UIEdgeInsets safe = window.safeAreaInsets;
    id<UICoordinateSpace> space = window.screen.coordinateSpace;
    CGRect keyboard = [window convertRect:self.keyboard
                         fromCoordinateSpace:space];
    CGRect overlap = CGRectIntersection(window.bounds, keyboard);
    CGFloat height = CGRectIsNull(overlap) ? 0 : overlap.size.height;
    im_ios_metrics(safe.top, safe.bottom, safe.left, safe.right, height);
}
- (void)keyboardChanged:(NSNotification *)note {
    NSValue *frame = note.userInfo[UIKeyboardFrameEndUserInfoKey];
    self.keyboard = frame.CGRectValue;
    [self geometry];
}
- (void)keyboardHidden:(NSNotification *)note {
    self.keyboard = CGRectZero;
    [self geometry];
}
- (void)frame {
    if (self.gpuiWindow && self.active) {
        self.frames.paused = !gpui_ios_request_frame(self.gpuiWindow);
    }
}
- (void)poll {
    if (!self.gpuiWindow) return;
    if (self.active) [self geometry];
    if (!im_ios_poll() && (self.closingProfile || self.active)) {
        self.closingProfile = NO;
        [self endClosing];
    }
}
- (void)endClosing {
    if (self.closing != UIBackgroundTaskInvalid) {
        UIBackgroundTaskIdentifier task = self.closing;
        self.closing = UIBackgroundTaskInvalid;
        [UIApplication.sharedApplication endBackgroundTask:task];
    }
}
- (void)hideContents {
    UIWindow *window = self.window;
    if (!window) return;
    if (!self.cover) {
        self.cover = [[UIView alloc] initWithFrame:window.bounds];
        self.cover.backgroundColor = UIColor.systemBackgroundColor;
        self.cover.autoresizingMask = UIViewAutoresizingFlexibleWidth |
                                     UIViewAutoresizingFlexibleHeight;
    }
    [window addSubview:self.cover];
}
- (void)resignActive {
    if (!self.gpuiWindow) return;
    self.active = NO;
    [self hideContents];
    im_ios_active(false);
    gpui_ios_will_resign_active(NULL);
    if (self.closing == UIBackgroundTaskInvalid) {
        self.closing = [UIApplication.sharedApplication
            beginBackgroundTaskWithName:@"close profile"
            expirationHandler:^{ [self endClosing]; }];
    }
}
- (void)enterBackground {
    if (!self.gpuiWindow) return;
    self.closingProfile = YES;
    im_ios_background();
    gpui_ios_request_frame(self.gpuiWindow);
    gpui_ios_hide_keyboard(self.gpuiWindow);
    gpui_ios_did_enter_background(NULL);
    self.frames.paused = YES;
    [self poll];
}
- (void)enterForeground {
    if (!self.gpuiWindow) return;
    gpui_ios_will_enter_foreground(NULL);
}
- (void)becomeActive {
    if (!self.gpuiWindow) return;
    self.active = YES;
    im_ios_active(true);
    gpui_ios_did_become_active(NULL);
    self.frames.paused = NO;
    [self poll];
    [self geometry];
    gpui_ios_request_frame(self.gpuiWindow);
    [self.cover removeFromSuperview];
}
- (void)applicationProtectedDataWillBecomeUnavailable:
    (UIApplication *)app {
    if (!self.gpuiWindow) return;
    [self hideContents];
    self.closingProfile = YES;
    im_ios_background();
    [self poll];
}
@end

@implementation ImScene
- (ImApp *)app {
    return (ImApp *)UIApplication.sharedApplication.delegate;
}
- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
    options:(UISceneConnectionOptions *)options {
    if (![scene isKindOfClass:UIWindowScene.class]) return;
    [self.app connectScene:(UIWindowScene *)scene];
    self.window = self.app.window;
}
- (void)sceneWillResignActive:(UIScene *)scene {
    [self.app resignActive];
}
- (void)sceneDidEnterBackground:(UIScene *)scene {
    [self.app enterBackground];
}
- (void)sceneWillEnterForeground:(UIScene *)scene {
    [self.app enterForeground];
}
- (void)sceneDidBecomeActive:(UIScene *)scene {
    [self.app becomeActive];
}
- (void)sceneDidDisconnect:(UIScene *)scene {
    [self.app resignActive];
    [self.app enterBackground];
}
@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil,
                                 NSStringFromClass(ImApp.class));
    }
}
