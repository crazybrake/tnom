#import "../native/Bridge.h"
#import <LocalAuthentication/LocalAuthentication.h>
#import <objc/runtime.h>

static NSUInteger rejectedEvaluations;

// Replace only the system prompt in this isolated test host. The native
// bridge still owns the context and handles the authentication result.
@interface LAContext (ImBiometryProbe)
- (void)im_rejectPolicy:(LAPolicy)policy
        localizedReason:(NSString *)reason
                   reply:(void (^)(BOOL, NSError *))reply;
@end
@implementation LAContext (ImBiometryProbe)
- (void)im_rejectPolicy:(LAPolicy)policy
        localizedReason:(NSString *)reason
                   reply:(void (^)(BOOL, NSError *))reply {
    rejectedEvaluations++;
    reply(NO, [NSError errorWithDomain:LAErrorDomain
                                  code:LAErrorAuthenticationFailed
                              userInfo:nil]);
}
@end

@class ProbeController;
static __weak ProbeController *host;
static void record_edit(void);
static void record_paste(NSString *text);

// Model the backend's scratch buffer, with no profile or network.
@interface ProbeInput : UITextView
@end
@implementation ProbeInput
- (void)insertText:(NSString *)text {
    [super insertText:text];
    self.text = @"";
    record_edit();
}
- (void)gpuiResetComposition {
    self.text = @"";
    [self unmarkText];
}
@end

@interface ProbeController : UIViewController
@property(nonatomic, strong) UITextView *input;
@property(nonatomic, strong) UILabel *status;
@property(nonatomic, strong) UIButton *pasteField;
@property(nonatomic, strong) ImEditMenu *editMenu;
@property(nonatomic, copy) NSString *pasted;
@property(nonatomic, assign) BOOL passwordMode;
@property(nonatomic, assign) NSUInteger edits;
@property(nonatomic, assign) NSUInteger replacements;
- (void)showStatus;
@end

// Substitute only GPUI's pointer ownership at the FFI boundary.
// The production adapter performs the actual UIKit lifecycle changes.
void *gpui_ios_view_controller(void *window) {
    return (__bridge void *)host;
}
void *gpui_ios_get_window(void) {
    return (__bridge void *)host;
}
void *gpui_ios_text_input_view(void *window) {
    return (__bridge void *)host.input;
}
void gpui_ios_set_text_input_view(void *window, void *input) {
    host.input = (__bridge UITextView *)input;
    host.replacements++;
}
bool im_ios_can_paste(void) {
    return YES;
}
void im_ios_paste(void) {
    record_paste(UIPasteboard.generalPasteboard.string);
}
bool gpui_ios_caret_rect(void *window, CGRect *rect) {
    if (!host.pasteField) return false;
    CGRect field = [host.pasteField convertRect:host.pasteField.bounds
                                         toView:host.view];
    *rect = CGRectMake(CGRectGetMidX(field), CGRectGetMidY(field) - 8,
                       2, 16);
    return true;
}
static void record_edit(void) {
    host.edits++;
    im_native_password_input(host.passwordMode);
    [host showStatus];
}
static void record_paste(NSString *text) {
    host.pasted = text;
    [host showStatus];
}

@implementation ProbeController
- (void)viewDidLoad {
    [super viewDidLoad];
    host = self;
    self.view.backgroundColor = UIColor.systemBackgroundColor;
    self.input = [[ProbeInput alloc]
        initWithFrame:CGRectMake(0, 0, 1, 1)];
    self.input.alpha = 0.01;
    self.input.autocorrectionType = UITextAutocorrectionTypeNo;
    self.input.autocapitalizationType = UITextAutocapitalizationTypeNone;
    [self.view addSubview:self.input];

    UIStackView *stack = [UIStackView new];
    stack.axis = UILayoutConstraintAxisVertical;
    stack.spacing = 20;
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:stack];
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    [NSLayoutConstraint activateConstraints:@[
        [stack.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor
                                           constant:20],
        [stack.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor
                                            constant:-20],
        [stack.topAnchor constraintEqualToAnchor:safe.topAnchor
                                       constant:20]
    ]];
    for (NSString *title in
         @[@"Password", @"Message", @"Password screen"]) {
        UIButton *button =
            [UIButton buttonWithType:UIButtonTypeSystem];
        [button setTitle:title forState:UIControlStateNormal];
        button.accessibilityIdentifier = title;
        [button addTarget:self action:@selector(mode:)
            forControlEvents:UIControlEventTouchUpInside];
        [stack addArrangedSubview:button];
    }
    UIButton *read = [UIButton buttonWithType:UIButtonTypeSystem];
    [read setTitle:@"Read while inactive" forState:UIControlStateNormal];
    [read addTarget:self action:@selector(readWhileInactive)
        forControlEvents:UIControlEventTouchUpInside];
    [stack addArrangedSubview:read];
    UIButton *reject = [UIButton buttonWithType:UIButtonTypeSystem];
    [reject setTitle:@"Reject biometrics" forState:UIControlStateNormal];
    [reject addTarget:self action:@selector(readWithRejectedBiometrics)
        forControlEvents:UIControlEventTouchUpInside];
    [stack addArrangedSubview:reject];
    UIButton *lock = [UIButton buttonWithType:UIButtonTypeSystem];
    [lock setTitle:@"Lock transition" forState:UIControlStateNormal];
    [lock addTarget:self action:@selector(lockTransition)
        forControlEvents:UIControlEventTouchUpInside];
    [stack addArrangedSubview:lock];
    self.pasteField = [UIButton buttonWithType:UIButtonTypeSystem];
    [self.pasteField setTitle:@"Paste field" forState:UIControlStateNormal];
    [self.pasteField addTarget:self action:@selector(focusPasteField)
              forControlEvents:UIControlEventTouchUpInside];
    [stack addArrangedSubview:self.pasteField];
    if ([NSUserDefaults.standardUserDefaults boolForKey:@"imPasteProbe"]) {
        UIPasteboard.generalPasteboard.string = @"sample clipboard text";
        self.editMenu = [[ImEditMenu alloc] initWithView:self.view
                                                window:(__bridge void *)self];
    }
    self.status = [UILabel new];
    self.status.accessibilityIdentifier = @"Status";
    self.status.numberOfLines = 0;
    [stack addArrangedSubview:self.status];
    [self showStatus];
}
- (void)mode:(UIButton *)button {
    self.passwordMode =
        [button.currentTitle hasPrefix:@"Password"];
    im_native_password_input(self.passwordMode);
    // A user taps the next GPUI field after its screen has rendered.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![button.currentTitle isEqualToString:@"Password screen"])
            [self.input becomeFirstResponder];
        [self showStatus];
    });
}
- (void)readWhileInactive {
    im_native_biometry_active(true);
    im_native_cancel_biometry();
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0),
                   ^{
        uint8_t bytes[1];
        size_t length = 0;
        int result = im_native_read_password("im-inactive-test", bytes,
                                             sizeof(bytes), &length);
        dispatch_async(dispatch_get_main_queue(), ^{
            self.status.text = [NSString stringWithFormat:
                @"biometry=%d bytes=%zu", result, length];
        });
    });
}
- (void)focusPasteField {
    [self.input becomeFirstResponder];
    [self showStatus];
}
- (void)readWithRejectedBiometrics {
    Method original = class_getInstanceMethod(LAContext.class,
        @selector(evaluatePolicy:localizedReason:reply:));
    Method rejection = class_getInstanceMethod(LAContext.class,
        @selector(im_rejectPolicy:localizedReason:reply:));
    rejectedEvaluations = 0;
    method_exchangeImplementations(original, rejection);
    im_native_biometry_active(true);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0),
                   ^{
        uint8_t bytes[1];
        size_t length = 0;
        int result = im_native_read_password("im-rejected-test", bytes,
                                             sizeof(bytes), &length);
        dispatch_async(dispatch_get_main_queue(), ^{
            method_exchangeImplementations(original, rejection);
            self.status.text = [NSString stringWithFormat:
                @"biometry=%d bytes=%zu attempts=%lu",
                result, length, (unsigned long)rejectedEvaluations];
        });
    });
}
- (void)lockTransition {
    BOOL initial = im_native_biometry_active(true);
    im_native_biometry_protected_data(false);
    BOOL duringLock = im_native_biometry_active(true);
    im_native_cancel_biometry();
    BOOL afterBackground = im_native_biometry_active(true);
    im_native_biometry_protected_data(true);
    BOOL afterUnlock = im_native_biometry_active(true);
    self.status.text = [NSString stringWithFormat:
        @"activation=%d,%d,%d,%d",
        initial, duringLock, afterBackground, afterUnlock];
}
- (void)showStatus {
    self.status.text = [NSString stringWithFormat:
        @"secure=%d responder=%d edits=%lu replacements=%lu pasted=%@",
        self.input.secureTextEntry, self.input.isFirstResponder,
        (unsigned long)self.edits, (unsigned long)self.replacements,
        self.pasted ?: @""];
}
@end

@interface ProbeScene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end
@implementation ProbeScene
- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
                 options:(UISceneConnectionOptions *)options {
    self.window = [[UIWindow alloc]
        initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = [ProbeController new];
    [self.window makeKeyAndVisible];
}
@end
@interface ProbeApp : UIResponder <UIApplicationDelegate>
@end
@implementation ProbeApp
@end
int main(int argc, char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil,
                                 NSStringFromClass(ProbeApp.class));
    }
}
