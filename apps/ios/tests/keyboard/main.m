#import <UIKit/UIKit.h>
#import <QuartzCore/QuartzCore.h>

extern void im_keyboard_fixture_start(void);
extern void im_keyboard_fixture_text(uint8_t *, size_t);
extern void *gpui_ios_get_window(void);
extern void *gpui_ios_text_input_view(void *);
extern bool gpui_ios_request_frame(void *);
extern void gpui_ios_handle_key_event(void *, uint32_t, uint32_t, bool);
extern void gpui_ios_did_become_active(void *);
extern void gpui_ios_will_resign_active(void *);
extern void gpui_ios_did_enter_background(void *);
extern void gpui_ios_will_enter_foreground(void *);

@interface KeyboardApp : UIResponder <UIApplicationDelegate>
@property(nonatomic, strong) CADisplayLink *frames;
@property(nonatomic, assign) void *gpuiWindow;
@property(nonatomic, strong) UILabel *gpuiValue;
@property(nonatomic, strong) UILabel *nativeValue;
@end

@implementation KeyboardApp
- (UITextView *)input {
    return (__bridge UITextView *)
        gpui_ios_text_input_view(self.gpuiWindow);
}
- (UILabel *)label:(NSString *)identifier y:(CGFloat)y {
    UILabel *label = [[UILabel alloc]
        initWithFrame:CGRectMake(8, y, 370, 20)];
    label.accessibilityIdentifier = identifier;
    label.font = [UIFont systemFontOfSize:12];
    label.backgroundColor = UIColor.whiteColor;
    label.textColor = UIColor.blackColor;
    return label;
}
- (BOOL)application:(UIApplication *)app
    didFinishLaunchingWithOptions:(NSDictionary *)options {
    im_keyboard_fixture_start();
    self.gpuiWindow = gpui_ios_get_window();
    UIWindow *window = app.keyWindow;
    self.gpuiValue = [self label:@"GPUI value" y:42];
    self.nativeValue = [self label:@"Native value" y:64];
    [window addSubview:self.gpuiValue];
    [window addSubview:self.nativeValue];
    UITextView *reference = [[UITextView alloc]
        initWithFrame:CGRectMake(8, 320, 370, 44)];
    reference.accessibilityIdentifier = @"Native reference";
    reference.backgroundColor = UIColor.whiteColor;
    reference.autocorrectionType = UITextAutocorrectionTypeYes;
    reference.autocapitalizationType = UITextAutocapitalizationTypeNone;
    reference.smartDashesType = UITextSmartDashesTypeYes;
    [window addSubview:reference];
    for (NSString *title in @[@"Focus GPUI", @"Prepared replacement"]) {
        UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
        BOOL focus = [title isEqualToString:@"Focus GPUI"];
        button.frame = CGRectMake(focus ? 8 : 168, 380,
                                   focus ? 150 : 210, 44);
        [button setTitle:title forState:UIControlStateNormal];
        [button addTarget:self action:focus ? @selector(focusInput)
                                            : @selector(replaceDash)
            forControlEvents:UIControlEventTouchUpInside];
        [window addSubview:button];
    }
    for (NSString *title in @[@"GPUI left", @"Left and type"]) {
        UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
        BOOL left = [title isEqualToString:@"GPUI left"];
        button.frame = CGRectMake(left ? 8 : 168, 430,
                                   left ? 150 : 210, 44);
        [button setTitle:title forState:UIControlStateNormal];
        [button addTarget:self action:left ? @selector(moveLeft)
                                           : @selector(leftAndType)
            forControlEvents:UIControlEventTouchUpInside];
        [window addSubview:button];
    }
    UIButton *compose = [UIButton buttonWithType:UIButtonTypeSystem];
    compose.frame = CGRectMake(8, 478, 370, 44);
    [compose setTitle:@"Compose locally" forState:UIControlStateNormal];
    [compose addTarget:self action:@selector(compose)
        forControlEvents:UIControlEventTouchUpInside];
    [window addSubview:compose];
    self.frames = [CADisplayLink displayLinkWithTarget:self
                                            selector:@selector(frame)];
    [self.frames addToRunLoop:NSRunLoop.mainRunLoop
                     forMode:NSRunLoopCommonModes];
    return self.gpuiWindow != NULL;
}
- (void)focusInput { [self.input becomeFirstResponder]; }
- (void)replaceDash {
    [self.input insertText:@"-"];
    self.input.selectedRange = NSMakeRange(0, 1);
    [self.input insertText:@"—"];
}
- (void)moveLeft {
    gpui_ios_handle_key_event(self.gpuiWindow, 0x50, 0, true);
}
- (void)leftAndType {
    gpui_ios_handle_key_event(self.gpuiWindow, 0x50, 0, true);
    [self.input insertText:@"X"];
}
- (void)compose {
    [self.input setMarkedText:@"n" selectedRange:NSMakeRange(1, 0)];
    [self.input setMarkedText:@"ni" selectedRange:NSMakeRange(2, 0)];
    [self.input setMarkedText:@"你" selectedRange:NSMakeRange(1, 0)];
    [self.input unmarkText];
}
- (void)frame {
    if (!self.gpuiWindow) return;
    gpui_ios_request_frame(self.gpuiWindow);
    uint8_t bytes[1024];
    im_keyboard_fixture_text(bytes, sizeof(bytes));
    self.gpuiValue.text = [NSString stringWithUTF8String:(char *)bytes];
    self.nativeValue.text = self.input.text;
}
- (void)applicationDidBecomeActive:(UIApplication *)app {
    gpui_ios_did_become_active(NULL);
    self.frames.paused = NO;
}
- (void)applicationWillResignActive:(UIApplication *)app {
    gpui_ios_will_resign_active(NULL);
}
- (void)applicationDidEnterBackground:(UIApplication *)app {
    gpui_ios_did_enter_background(NULL);
    self.frames.paused = YES;
}
- (void)applicationWillEnterForeground:(UIApplication *)app {
    gpui_ios_will_enter_foreground(NULL);
}
@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil,
                                 NSStringFromClass(KeyboardApp.class));
    }
}
