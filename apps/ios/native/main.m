#import "Bridge.h"
#import "Settings.h"
#import "Background.h"
#import "ScreenMask.h"
#import "MessageMenu.h"
#import "HeaderMenus.h"
#import "Participant.h"
#import <QuartzCore/QuartzCore.h>
#import <math.h>

void im_native_member_menu(uint64_t token);

@interface ImApp : UIResponder <UIApplicationDelegate,
                              UIGestureRecognizerDelegate>
@property(nonatomic, strong) ImBackground *background;
@property(nonatomic, strong) ImScreenMask *screenMask;
@property(nonatomic, strong) CADisplayLink *frames;
@property(nonatomic, strong) NSTimer *pump;
@property(nonatomic, strong) UIView *cover;
@property(nonatomic, assign) CFTimeInterval backSettling;
@property(nonatomic, assign) CGFloat backFrom;
@property(nonatomic, strong) UIPanGestureRecognizer *searchPull;
@property(nonatomic, strong) ImEditMenu *editMenu;
@property(nonatomic, strong) ImMessageMenu *messageMenu;
@property(nonatomic, strong) ImHeaderMenus *headerMenus;
@property(nonatomic, strong) ImParticipant *participant;
@property(nonatomic, strong) ImSettings *settings;
@property(nonatomic, strong) ImComposer *composer;
@property(nonatomic, assign) CGFloat searchStartY;
@property(nonatomic, assign) BOOL backCommits;
@property(nonatomic, strong) UIWindow *window;
@property(nonatomic, assign) void *gpuiWindow;
@property(nonatomic, assign) CGRect keyboard;
@property(nonatomic, assign) UIBackgroundTaskIdentifier closing;
@property(nonatomic, assign) BOOL active;
@property(nonatomic, assign) BOOL closingProfile;
- (void)connectScene:(UIWindowScene *)scene;
- (void)startProfile;
- (void)resignActive;
- (void)enterBackground;
- (void)enterForeground;
- (void)becomeActive;
- (void)activate;
- (void)textSizeChanged:(NSNotification *)notification;
@end

@interface ImWindow : UIWindow
@end

static UIKeyCommand *keyCommand(NSString *input, UIKeyboardHIDUsage key,
                                UIKeyModifierFlags modifiers, SEL action) {
    UIKeyCommand *command = [UIKeyCommand commandWithTitle:@"" image:nil
        action:action input:input modifierFlags:modifiers propertyList:@(key)];
    command.wantsPriorityOverSystemBehavior = YES;
    command.allowsAutomaticMirroring = NO;
    return command;
}

@implementation ImWindow
- (void)sendEvent:(UIEvent *)event {
    ImApp *app = (ImApp *)UIApplication.sharedApplication.delegate;
    [app.composer handleEvent:event];
    [super sendEvent:event];
}
- (NSArray<UIKeyCommand *> *)keyCommands {
    ImApp *app = (ImApp *)UIApplication.sharedApplication.delegate;
    if (app.participant.isShowing || app.settings.isShowing)
        return [super keyCommands];
    static NSArray<UIKeyCommand *> *commands;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        SEL chat = @selector(chatShortcut:);
        SEL edit = @selector(textShortcut:);
        UIKeyModifierFlags shift = UIKeyModifierShift;
        UIKeyModifierFlags cmd = UIKeyModifierCommand;
        UIKeyModifierFlags alt = UIKeyModifierAlternate;
        UIKeyModifierFlags ctrl = UIKeyModifierControl;
        NSMutableArray<UIKeyCommand *> *keys = [NSMutableArray arrayWithArray:@[
            keyCommand(UIKeyInputEscape, UIKeyboardHIDUsageKeyboardEscape,
                       0, chat),
            keyCommand(@"\r", UIKeyboardHIDUsageKeyboardReturnOrEnter,
                       cmd, chat),
            keyCommand(@"\r", UIKeyboardHIDUsageKeyboardReturnOrEnter,
                       0, edit),
            keyCommand(@"a", UIKeyboardHIDUsageKeyboardA, cmd, edit)
        ]];
        NSArray<NSString *> *arrows = @[UIKeyInputLeftArrow,
            UIKeyInputRightArrow, UIKeyInputUpArrow, UIKeyInputDownArrow,
            UIKeyInputHome, UIKeyInputEnd];
        const UIKeyboardHIDUsage codes[] = {
            UIKeyboardHIDUsageKeyboardLeftArrow,
            UIKeyboardHIDUsageKeyboardRightArrow,
            UIKeyboardHIDUsageKeyboardUpArrow,
            UIKeyboardHIDUsageKeyboardDownArrow,
            UIKeyboardHIDUsageKeyboardHome, UIKeyboardHIDUsageKeyboardEnd
        };
        for (NSUInteger i = 0; i < arrows.count; ++i) {
            [keys addObject:keyCommand(arrows[i], codes[i], 0, edit)];
            [keys addObject:keyCommand(arrows[i], codes[i], shift, edit)];
            UIKeyModifierFlags modifier = i < 4 ? cmd : ctrl;
            [keys addObject:keyCommand(arrows[i], codes[i], modifier, edit)];
            [keys addObject:keyCommand(arrows[i], codes[i],
                                       modifier | shift, edit)];
            if (i < 2) {
                [keys addObject:keyCommand(arrows[i], codes[i], alt, edit)];
                [keys addObject:keyCommand(arrows[i], codes[i],
                                           alt | shift, edit)];
            }
        }
        commands = [keys copy];
    });
    return commands;
}
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    if (action == @selector(textShortcut:)) {
        ImApp *app = (ImApp *)UIApplication.sharedApplication.delegate;
        if (app.composer.isFocused) return NO;
        UITextView *input = (__bridge UITextView *)
            gpui_ios_text_input_view(app.gpuiWindow);
        return app.active && input.isFirstResponder && !input.markedTextRange;
    }
    return [super canPerformAction:action withSender:sender];
}
- (void)textShortcut:(UIKeyCommand *)command {
    [self chatShortcut:command];
}
- (void)chatShortcut:(UIKeyCommand *)command {
    ImApp *app = (ImApp *)UIApplication.sharedApplication.delegate;
    if (!app.active || !app.gpuiWindow || app.participant.isShowing ||
        app.settings.isShowing) {
        return;
    }
    [app.composer flush];
    NSNumber *key = command.propertyList;
    if (app.composer.isFocused && key.unsignedIntValue ==
        UIKeyboardHIDUsageKeyboardReturnOrEnter) {
        [app.composer send];
        return;
    }
    gpui_ios_handle_key_event(app.gpuiWindow, key.unsignedIntValue,
                              (uint32_t)command.modifierFlags, true);
}
@end

@interface ImScene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

// Reserve a narrow strip at the right edge for other gestures.
static const CGFloat backStartFraction = 0.90;
static const CGFloat backDirectionRatio = 1.5;
static const CGFloat selectionHandleMargin = 12;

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
    self.screenMask = [ImScreenMask new];
    self.background = [ImBackground new];
    [self.background registerTasks];
    return YES;
}
- (void)connectScene:(UIWindowScene *)scene {
    // Keep the one GPUI session if UIKit reconnects its scene.
    if (self.window) {
        self.window.windowScene = scene;
        [self.window makeKeyAndVisible];
        return;
    }
    self.window = [[ImWindow alloc] initWithWindowScene:scene];
    gpui_ios_set_embedded();
    self.window.rootViewController = [UIViewController new];
    [self.window makeKeyAndVisible];
    NSURL *support = [NSFileManager.defaultManager
        URLsForDirectory:NSApplicationSupportDirectory
        inDomains:NSUserDomainMask].firstObject;
    self.background.profileRoot = [support
        URLByAppendingPathComponent:@"im" isDirectory:YES];
    __weak ImApp *weakSelf = self;
    [self.background prepareStorage:^(BOOL ok) {
        if (!ok) {
            [weakSelf showFailure];
            return;
        }
        [weakSelf startProfile];
    }];
}
- (void)startProfile {
    NSURL *profile = [self.background.profileRoot
        URLByAppendingPathComponent:@"default"];
    if (im_ios_start(profile.path.UTF8String) != 0) {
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
    UINavigationController *navigation = [[UINavigationController alloc]
        initWithRootViewController:controller];
    navigation.navigationBarHidden = YES;
    self.window.rootViewController = navigation;
    self.participant = [[ImParticipant alloc]
        initWithNavigation:navigation];
    self.settings = [[ImSettings alloc] initWithNavigation:navigation];
    self.background.presenter = navigation;
    self.window.backgroundColor = UIColor.systemBackgroundColor;
    self.editMenu = [[ImEditMenu alloc] initWithView:controller.view
                                             window:self.gpuiWindow];
    self.composer = [[ImComposer alloc]
        initWithView:controller.view window:self.gpuiWindow];
    self.messageMenu = [[ImMessageMenu alloc]
        initWithView:controller.view window:self.gpuiWindow];
    self.headerMenus = [[ImHeaderMenus alloc] initWithView:controller.view];
    self.headerMenus.gpuiWindow = self.gpuiWindow;
    __weak ImApp *settingsApp = self;
    self.headerMenus.settingsOpen = ^(uint64_t source) {
        ImApp *app = settingsApp;
        if (app.active && !app.participant.isShowing)
            [app.settings openSource:source];
    };
    self.messageMenu.participantOpen = ^(uint64_t source) {
        im_native_member_menu(source);
    };
    UIPanGestureRecognizer *back = [[UIPanGestureRecognizer alloc]
        initWithTarget:self action:@selector(edgeBack:)];
    back.maximumNumberOfTouches = 1;
    back.delegate = self;
    [controller.view addGestureRecognizer:back];
    self.searchPull = [[UIPanGestureRecognizer alloc]
        initWithTarget:self action:@selector(pullSearch:)];
    self.searchPull.maximumNumberOfTouches = 1;
    // Keep vertical touch events available to GPUI's list scroller.
    self.searchPull.cancelsTouchesInView = NO;
    self.searchPull.delegate = self;
    [controller.view addGestureRecognizer:self.searchPull];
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
    [NSNotificationCenter.defaultCenter addObserver:self
        selector:@selector(textSizeChanged:)
        name:UIContentSizeCategoryDidChangeNotification object:nil];
    [self textSizeChanged:nil];
    if (self.window.windowScene.activationState
        == UISceneActivationStateForegroundActive) [self becomeActive];
}
- (BOOL)gestureRecognizer:(UIGestureRecognizer *)gesture
       shouldReceiveTouch:(UITouch *)touch {
    if (!self.active || self.backSettling != 0) return NO;
    if (gesture == self.searchPull) {
        self.searchStartY = [touch locationInView:self.window].y;
        return im_ios_pull_search(self.searchStartY, false, false)
            || im_ios_pull_search(self.searchStartY, true, false);
    }
    UIView *view = gesture.view;
    CGPoint start = [touch locationInView:view];
    CGRect field;
    if (gpui_ios_focused_input_rect(self.gpuiWindow, &field)
        && CGRectContainsPoint(CGRectInset(field, -selectionHandleMargin,
                                           -selectionHandleMargin), start))
        return NO;
    return start.x >= 0
        && start.x < CGRectGetWidth(view.bounds) * backStartFraction
        && im_ios_back_touch_allowed((float)start.x, (float)start.y);
}
- (BOOL)gestureRecognizerShouldBegin:(UIGestureRecognizer *)gesture {
    UIPanGestureRecognizer *back = (UIPanGestureRecognizer *)gesture;
    CGPoint speed = [back velocityInView:back.view];
    if (gesture == self.searchPull) {
        return self.active && fabs(speed.y) > fabs(speed.x)
            && im_ios_pull_search(self.searchStartY, speed.y < 0, false);
    }
    return self.active && speed.x > fabs(speed.y) * backDirectionRatio
        && im_ios_back(false, 0);
}
- (void)pullSearch:(UIPanGestureRecognizer *)pan {
    if (!self.active || pan.state != UIGestureRecognizerStateEnded)
        return;
    CGPoint shift = [pan translationInView:self.window];
    if (fabs(shift.y) >= 32 && fabs(shift.y) > fabs(shift.x))
        im_ios_pull_search(self.searchStartY, shift.y < 0, true);
}
- (void)edgeBack:(UIPanGestureRecognizer *)back {
    if (!self.active) return;
    CGPoint offset = [back translationInView:self.window];
    CGFloat width = self.window.bounds.size.width;
    CGFloat shift = MIN(width, MAX(0, offset.x));
    BOOL reduce = UIAccessibilityIsReduceMotionEnabled();
    switch (back.state) {
        case UIGestureRecognizerStateBegan:
        case UIGestureRecognizerStateChanged:
            if (!reduce) im_ios_back(false, shift);
            break;
        case UIGestureRecognizerStateEnded:
        case UIGestureRecognizerStateCancelled:
        case UIGestureRecognizerStateFailed: {
            BOOL goBack = back.state == UIGestureRecognizerStateEnded
                && offset.x >= 44
                && offset.x > fabs(offset.y) * backDirectionRatio;
            if (reduce || shift == 0 || !im_ios_back(false, shift)) {
                im_ios_back(goBack, 0);
                break;
            }
            self.backFrom = shift;
            self.backCommits = goBack;
            self.backSettling = CACurrentMediaTime();
            self.frames.paused = NO;
            break;
        }
        default:
            break;
    }
}
- (void)settleBack {
    if (self.backSettling == 0) return;
    CFTimeInterval elapsed = CACurrentMediaTime() - self.backSettling;
    CGFloat progress = MIN(1, elapsed / 0.18);
    if (progress == 1) {
        self.backSettling = 0;
        im_ios_back(self.backCommits, 0);
    } else {
        CGFloat goal = self.backCommits ? self.window.bounds.size.width : 0;
        CGFloat eased = 1 - pow(1 - progress, 3);
        im_ios_back(false, self.backFrom + (goal - self.backFrom) * eased);
    }
}
- (void)geometry {
    UIWindow *window = self.window;
    if (!window) return;
    [self.screenMask updateInWindow:window];
    UIEdgeInsets safe = window.safeAreaInsets;
    id<UICoordinateSpace> space = window.screen.coordinateSpace;
    CGRect keyboard = [window convertRect:self.keyboard
                         fromCoordinateSpace:space];
    CGRect overlap = CGRectIntersection(window.bounds, keyboard);
    CGFloat height = CGRectIsNull(overlap) ? 0 : overlap.size.height;
    im_ios_metrics(safe.top, safe.bottom, safe.left, safe.right,
                   height, UIAccessibilityIsReduceMotionEnabled());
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
- (void)textSizeChanged:(NSNotification *)notification {
    UIContentSizeCategory category =
        notification.userInfo[UIContentSizeCategoryNewValueKey]
        ?: self.window.traitCollection.preferredContentSizeCategory;
    UITraitCollection *traits =
        [UITraitCollection traitCollectionWithPreferredContentSizeCategory:category];
    im_ios_text_sizes(
        [UIFont preferredFontForTextStyle:UIFontTextStyleBody
            compatibleWithTraitCollection:traits].pointSize,
        [UIFont preferredFontForTextStyle:UIFontTextStyleFootnote
            compatibleWithTraitCollection:traits].pointSize,
        [UIFont preferredFontForTextStyle:UIFontTextStyleSubheadline
            compatibleWithTraitCollection:traits].pointSize,
        [UIFont preferredFontForTextStyle:UIFontTextStyleHeadline
            compatibleWithTraitCollection:traits].pointSize,
        UIContentSizeCategoryIsAccessibilityCategory(category));
}
- (void)frame {
    if (self.gpuiWindow && self.active) {
        [self settleBack];
        BOOL needsFrame = gpui_ios_request_frame(self.gpuiWindow);
        [self.headerMenus poll];
        [self.composer poll];
        self.frames.paused = !needsFrame && self.backSettling == 0;
    }
}
- (void)poll {
    if (!self.gpuiWindow) return;
    if (self.active) [self geometry];
    BOOL locking = im_ios_poll();
    [self.messageMenu validate];
    if (self.active && !locking) [self.headerMenus poll];
    else [self.headerMenus suspend];
    if (locking) {
        [self.participant close];
        [self.settings close];
    } else if (self.active) {
        if (!self.participant.isShowing && !self.settings.isShowing) {
            uint64_t source = im_ios_settings_pending();
            if (source) [self.settings openSource:source];
        }
        [self.participant poll];
        [self.settings poll];
    }
    if (self.active && !locking) [self.composer poll];
    else [self.composer suspend:locking || !im_ios_session_open()];
    [self.background poll];
    if (!locking && (self.closingProfile || self.active)) {
        self.closingProfile = NO;
        [self endClosing];
    }
    // Nothing to show in the background: poll each second, but at the
    // full rate while the profile closes or a background check runs.
    if (!self.active && !locking && !self.closingProfile
        && !self.background.refreshing
        && UIApplication.sharedApplication.applicationState
            == UIApplicationStateBackground) {
        self.pump.fireDate = [NSDate dateWithTimeIntervalSinceNow:1];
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
    [self.composer suspend:!im_ios_session_open()];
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
    [self.composer flush];
    if (!self.gpuiWindow) return;
    self.active = NO;
    [self.editMenu dismiss];
    [self.messageMenu dismiss];
    [self.headerMenus suspend];
    im_native_biometry_active(false);
    [self hideContents];
    self.backSettling = 0;
    im_ios_back(false, 0);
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
    im_native_cancel_biometry();
    [self.settings suspend];
    self.background.retained = im_ios_background();
    self.closingProfile = !self.background.retained;
    [self.background suspend];
    if (self.background.retained) [self endClosing];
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
    if (!self.gpuiWindow || self.active) return;
    if (self.background.retained) {
        [self hideContents];
        __weak ImApp *weakSelf = self;
        void (^activate)(void) = ^{ [weakSelf activate]; };
        [self.background showUnlockButtonIn:self.cover
            completion:activate close:activate];
        [self.background authenticate:activate];
        return;
    }
    [self activate];
}
- (void)activate {
    UIWindowScene *scene = self.window.windowScene;
    if (!self.gpuiWindow || self.active || !scene
        || scene.activationState
            != UISceneActivationStateForegroundActive) return;
    if (!im_native_biometry_active(true)) return;
    [self.background foreground];
    self.active = YES;
    [self textSizeChanged:nil];
    im_ios_active(true);
    im_ios_network(true);
    gpui_ios_did_become_active(NULL);
    self.frames.paused = NO;
    self.pump.fireDate = [NSDate date];
    [self poll];
    [self geometry];
    gpui_ios_request_frame(self.gpuiWindow);
    [self.cover removeFromSuperview];
}
- (void)applicationProtectedDataWillBecomeUnavailable:
    (UIApplication *)app {
    im_native_biometry_protected_data(false);
    [self.settings suspend];
    if (!self.gpuiWindow) return;
    self.active = NO;
    [self.editMenu dismiss];
    [self.messageMenu dismiss];
    [self.headerMenus suspend];
    self.backSettling = 0;
    [self hideContents];
    self.background.retained = im_ios_background();
    self.closingProfile = !self.background.retained;
    [self.background suspend];
    [self poll];
}
- (void)applicationProtectedDataDidBecomeAvailable:(UIApplication *)app {
    im_native_biometry_protected_data(true);
    if (self.window.windowScene.activationState ==
        UISceneActivationStateForegroundActive) [self becomeActive];
}
@end

void im_native_header_menu(uint64_t token) {
    dispatch_async(dispatch_get_main_queue(), ^{
        ImApp *app = (ImApp *)UIApplication.sharedApplication.delegate;
        if (app.active) [app.headerMenus openToken:token];
    });
}

void im_native_member_menu(uint64_t token) {
    dispatch_async(dispatch_get_main_queue(), ^{
        ImApp *app = (ImApp *)UIApplication.sharedApplication.delegate;
        if (app.active) [app.participant openSource:token];
    });
}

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
    [self scene:scene openURLContexts:options.URLContexts];
}
- (void)scene:(UIScene *)scene
    openURLContexts:(NSSet<UIOpenURLContext *> *)contexts {
    for (UIOpenURLContext *context in contexts) {
        NSURL *url = context.URL;
        if (![url.scheme isEqualToString:@"tnom"]) continue;
        NSString *text = url.absoluteString;
        if (text.length > 4096) continue;
        NSData *bytes = [text dataUsingEncoding:NSUTF8StringEncoding];
        if (bytes) im_ios_open_url(bytes.bytes, bytes.length);
        break;
    }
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
