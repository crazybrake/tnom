#import <UIKit/UIKit.h>
#import <QuartzCore/QuartzCore.h>

extern void im_input_start(void);
extern void *gpui_ios_get_window(void);
extern bool gpui_ios_request_frame(void *window);
extern void gpui_ios_did_become_active(void *app);
extern void gpui_ios_will_resign_active(void *app);
extern void gpui_ios_did_enter_background(void *app);
extern void gpui_ios_will_enter_foreground(void *app);

@interface InputApp : UIResponder <UIApplicationDelegate>
@property(nonatomic, strong) CADisplayLink *frames;
@property(nonatomic, assign) void *gpuiWindow;
@end

@implementation InputApp
- (BOOL)application:(UIApplication *)application
    didFinishLaunchingWithOptions:(NSDictionary *)options {
    im_input_start();
    self.gpuiWindow = gpui_ios_get_window();
    self.frames = [CADisplayLink displayLinkWithTarget:self
                                            selector:@selector(frame)];
    [self.frames addToRunLoop:NSRunLoop.mainRunLoop
                     forMode:NSRunLoopCommonModes];
    return self.gpuiWindow != NULL;
}
- (void)frame {
    if (self.gpuiWindow) gpui_ios_request_frame(self.gpuiWindow);
}
- (void)applicationDidBecomeActive:(UIApplication *)application {
    gpui_ios_did_become_active(NULL);
    self.frames.paused = NO;
}
- (void)applicationWillResignActive:(UIApplication *)application {
    gpui_ios_will_resign_active(NULL);
}
- (void)applicationDidEnterBackground:(UIApplication *)application {
    gpui_ios_did_enter_background(NULL);
    self.frames.paused = YES;
}
- (void)applicationWillEnterForeground:(UIApplication *)application {
    gpui_ios_will_enter_foreground(NULL);
}
@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil,
                                 NSStringFromClass(InputApp.class));
    }
}
