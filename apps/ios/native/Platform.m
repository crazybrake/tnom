#import "Bridge.h"
#import <Security/Security.h>
#import <LocalAuthentication/LocalAuthentication.h>

static NSMutableDictionary *query(const char *account) {
    NSString *name = [NSString stringWithUTF8String:account];
    return [@{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: @"local.im.client.profile",
        (__bridge id)kSecAttrAccount: name,
        (__bridge id)kSecAttrSynchronizable: @NO
    } mutableCopy];
}

static int status(OSStatus result) {
    if (result == errSecSuccess) return 0;
    if (result == errSecItemNotFound) return 1;
    if (result == errSecUserCanceled) return 2;
    if (result == errSecAuthFailed) return 3;
    return 4;
}

// The scene state and current read context belong to the main queue.
static bool biometryActive;
static bool protectedDataLocking;
static LAContext *biometryRead;

bool im_native_biometry_active(bool active) {
    biometryActive = active && !protectedDataLocking
        && UIApplication.sharedApplication.protectedDataAvailable;
    return biometryActive;
}

void im_native_cancel_biometry(void) {
    biometryActive = false;
    [biometryRead invalidate];
    biometryRead = nil;
}

void im_native_biometry_protected_data(bool available) {
    // The will-lock notification arrives before the UIKit flag changes.
    protectedDataLocking = !available;
    if (!available) im_native_cancel_biometry();
}

int im_native_read_password(const char *account, uint8_t *output,
                            size_t capacity, size_t *length) {
    @autoreleasepool {
        // The Rust worker waits, leaving UIKit free to cancel the read.
        __block LAContext *context = nil;
        dispatch_sync(dispatch_get_main_queue(), ^{
            UIApplication *app = UIApplication.sharedApplication;
            if (!biometryActive || !app.protectedDataAvailable
                || biometryRead) return;
            context = [LAContext new];
            context.localizedFallbackTitle = @"";
            context.touchIDAuthenticationAllowableReuseDuration = 0;
            biometryRead = context;
        });
        if (!context) return 2;

        // This is the only operation that may present Face ID. The worker
        // waits for the result while UIKit remains free to cancel it.
        dispatch_semaphore_t reply = dispatch_semaphore_create(0);
        __block BOOL authenticated = NO;
        [context evaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics
            localizedReason:@"Unlock your im profile"
            reply:^(BOOL success, NSError *error) {
                authenticated = success;
                dispatch_semaphore_signal(reply);
            }];
        dispatch_semaphore_wait(reply, DISPATCH_TIME_FOREVER);

        CFTypeRef item = NULL;
        OSStatus result = errSecUserCanceled;
        if (authenticated) {
            context.interactionNotAllowed = YES;
            NSMutableDictionary *attributes = query(account);
            attributes[(__bridge id)kSecUseAuthenticationContext] = context;
            attributes[(__bridge id)kSecReturnData] = @YES;
            result = SecItemCopyMatching(
                (__bridge CFDictionaryRef)attributes, &item);
        }

        __block bool current = false;
        dispatch_sync(dispatch_get_main_queue(), ^{
            current = biometryRead == context
                && UIApplication.sharedApplication.protectedDataAvailable;
            if (biometryRead == context) biometryRead = nil;
        });
        if (!current || result != errSecSuccess) {
            if (item) CFRelease(item);
            return current ? status(result) : 2;
        }
        NSData *data = CFBridgingRelease(item);
        if (![data isKindOfClass:NSData.class] || data.length > capacity)
            return 4;
        *length = data.length;
        memcpy(output, data.bytes, data.length);
        return 0;
    }
}

int im_native_save_password(const char *account, const uint8_t *data,
                            size_t length) {
    @autoreleasepool {
        LAContext *context = [LAContext new];
        if (![context canEvaluatePolicy:
                LAPolicyDeviceOwnerAuthenticationWithBiometrics
                                  error:nil]) return 4;
        CFErrorRef error = NULL;
        SecAccessControlRef access = SecAccessControlCreateWithFlags(
            NULL, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly,
            kSecAccessControlBiometryCurrentSet, &error);
        if (!access) {
            if (error) CFRelease(error);
            return 4;
        }
        NSMutableDictionary *attributes = query(account);
        attributes[(__bridge id)kSecAttrAccessControl] =
            (__bridge id)access;
        // NSData references the caller's zeroizing buffer only here.
        attributes[(__bridge id)kSecValueData] =
            [NSData dataWithBytesNoCopy:(void *)data length:length
                          freeWhenDone:NO];
        OSStatus result = SecItemAdd(
            (__bridge CFDictionaryRef)attributes, NULL);
        if (result == errSecDuplicateItem) {
            NSDictionary *value = @{
                (__bridge id)kSecValueData:
                    attributes[(__bridge id)kSecValueData],
                (__bridge id)kSecAttrAccessControl: (__bridge id)access
            };
            context.interactionNotAllowed = YES;
            NSMutableDictionary *find = query(account);
            find[(__bridge id)kSecUseAuthenticationContext] = context;
            result = SecItemUpdate((__bridge CFDictionaryRef)find,
                                   (__bridge CFDictionaryRef)value);
        }
        CFRelease(access);
        return status(result);
    }
}

void im_native_delete_password(const char *account) {
    @autoreleasepool {
        SecItemDelete((__bridge CFDictionaryRef)query(account));
    }
}

@interface UITextView (ImComposition)
- (void)gpuiResetComposition;
@end

static void replace_input(bool secure) {
    void *window = gpui_ios_get_window();
    UITextView *old = (__bridge UITextView *)
        gpui_ios_text_input_view(window);
    if (!old || old.secureTextEntry == secure) return;

    // UIKit keeps password suggestions on a reused UITextView even
    // after secureTextEntry and textContentType have been cleared.
    UITextView *input = [[[old class] alloc] initWithFrame:old.frame];
    input.alpha = old.alpha;
    input.userInteractionEnabled = old.userInteractionEnabled;
    input.scrollEnabled = old.scrollEnabled;
    input.keyboardType = old.keyboardType;
    input.autocorrectionType = old.autocorrectionType;
    input.autocapitalizationType = old.autocapitalizationType;
    input.secureTextEntry = secure;
    input.textContentType = secure ? UITextContentTypePassword : nil;

    // Discard composition before resigning: the current GPUI handler
    // can already belong to the next logical field.
    [NSObject cancelPreviousPerformRequestsWithTarget:old];
    [old gpuiResetComposition];
    [old resignFirstResponder];
    UIView *parent = old.superview;
    gpui_ios_set_text_input_view(window, (__bridge void *)input);
    [old removeFromSuperview];
    [parent addSubview:input];
}

void im_native_password_input(bool secure) {
    // Shared views call this only from the UIKit main thread.
    static bool requested;
    static bool pending;
    requested = secure;
    if (pending) return;
    pending = true;
    // UIKit focus callbacks must run outside GPUI's entity borrow.
    dispatch_async(dispatch_get_main_queue(), ^{
        pending = false;
        replace_input(requested);
    });
}

void im_native_menu_feedback(void) {
    if (!NSThread.isMainThread) {
        dispatch_async(dispatch_get_main_queue(), ^{
            im_native_menu_feedback();
        });
        return;
    }
    if (UIApplication.sharedApplication.applicationState
        != UIApplicationStateActive) return;
    void *window = gpui_ios_get_window();
    if (!window) return;
    UIViewController *controller = (__bridge UIViewController *)
        gpui_ios_view_controller(window);
    UIView *view = controller.viewIfLoaded;
    if (!view.window || view.window.windowScene.activationState
        != UISceneActivationStateForegroundActive) return;

    static UIImpactFeedbackGenerator *feedback;
    static __weak UIView *feedbackView;
    if (!feedback || feedbackView != view) {
        if (@available(iOS 17.5, *)) {
            [feedbackView removeInteraction:feedback];
            feedback = [UIImpactFeedbackGenerator
                feedbackGeneratorWithStyle:UIImpactFeedbackStyleMedium
                forView:view];
        } else {
            feedback = [[UIImpactFeedbackGenerator alloc]
                initWithStyle:UIImpactFeedbackStyleMedium];
        }
        feedbackView = view;
    }
    [feedback impactOccurred];
}

@interface ImEditMenu () <UIEditMenuInteractionDelegate,
                          UIGestureRecognizerDelegate>
@property(nonatomic, assign) void *gpuiWindow;
@property(nonatomic, strong) UIEditMenuInteraction *menu;
@property(nonatomic, assign) CGRect target;
@end

static UICommand *paste_command(NSArray<UIMenuElement *> *actions) {
    for (UIMenuElement *action in actions) {
        if ([action isKindOfClass:UICommand.class]) {
            UICommand *command = (UICommand *)action;
            if (command.action == @selector(paste:)) return command;
        } else if ([action isKindOfClass:UIMenu.class]) {
            UICommand *command = paste_command(((UIMenu *)action).children);
            if (command) return command;
        }
    }
    return nil;
}

@implementation ImEditMenu
- (instancetype)initWithView:(UIView *)view window:(void *)window {
    self = [super initWithFrame:view.bounds];
    if (self) {
        self.gpuiWindow = window;
        self.autoresizingMask = UIViewAutoresizingFlexibleWidth |
                                UIViewAutoresizingFlexibleHeight;
        [view addSubview:self];
        self.menu = [[UIEditMenuInteraction alloc] initWithDelegate:self];
        [self addInteraction:self.menu];
        UITapGestureRecognizer *tap = [[UITapGestureRecognizer alloc]
            initWithTarget:self action:@selector(caretTapped:)];
        tap.delegate = self;
        tap.cancelsTouchesInView = NO;
        tap.allowedTouchTypes = @[@(UITouchTypeDirect)];
        [view addGestureRecognizer:tap];
    }
    return self;
}
- (BOOL)pointInside:(CGPoint)point withEvent:(UIEvent *)event {
    return NO;
}
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    if (action == @selector(paste:))
        return UIPasteboard.generalPasteboard.hasStrings;
    return [super canPerformAction:action withSender:sender];
}
- (void)paste:(id)sender {
    im_ios_paste();
}
- (BOOL)caretAt:(CGPoint)point rect:(CGRect *)rect {
    UITextView *input = (__bridge UITextView *)
        gpui_ios_text_input_view(self.gpuiWindow);
    return input.isFirstResponder && !input.markedTextRange
        && gpui_ios_caret_rect(self.gpuiWindow, rect)
        && CGRectContainsPoint(CGRectInset(*rect, -8, -2), point)
        && im_ios_can_paste();
}
- (BOOL)gestureRecognizer:(UIGestureRecognizer *)gesture
       shouldReceiveTouch:(UITouch *)touch {
    CGRect rect;
    return touch.tapCount == 1
        && [self caretAt:[touch locationInView:gesture.view] rect:&rect];
}
- (void)caretTapped:(UITapGestureRecognizer *)tap {
    CGPoint point = [tap locationInView:tap.view];
    // Let GPUI finish its ordinary touch handling and confirm focus.
    dispatch_async(dispatch_get_main_queue(), ^{
        CGRect rect;
        if (![self caretAt:point rect:&rect]) return;
        self.target = [self convertRect:rect fromView:tap.view];
        [self.menu presentEditMenuWithConfiguration:
            [UIEditMenuConfiguration configurationWithIdentifier:nil
                sourcePoint:[self convertPoint:point fromView:tap.view]]];
    });
}
- (UIMenu *)editMenuInteraction:(UIEditMenuInteraction *)interaction
           menuForConfiguration:(UIEditMenuConfiguration *)configuration
               suggestedActions:(NSArray<UIMenuElement *> *)actions {
    // The visible document belongs to GPUI. Keep the system Paste
    // command, but omit commands about the native scratch document.
    UICommand *paste = paste_command(actions);
    return [UIMenu menuWithChildren:paste ? @[paste] : @[]];
}
- (CGRect)editMenuInteraction:(UIEditMenuInteraction *)interaction
    targetRectForConfiguration:(UIEditMenuConfiguration *)configuration {
    return self.target;
}
- (void)dismiss {
    [self.menu dismissMenu];
}
@end

void im_native_theme_mode(int mode) {
    dispatch_async(dispatch_get_main_queue(), ^{
        void *window = gpui_ios_get_window();
        if (!window) return;
        UIViewController *controller = (__bridge UIViewController *)
            gpui_ios_view_controller(window);
        controller.view.window.overrideUserInterfaceStyle =
            mode == 2 ? UIUserInterfaceStyleDark
            : mode == 1 ? UIUserInterfaceStyleLight
            : UIUserInterfaceStyleUnspecified;
        [controller setNeedsStatusBarAppearanceUpdate];
    });
}
