#import <UIKit/UIKit.h>

// Main-queue owner of optional runtime and the retained-screen gate.
@interface ImBackground : NSObject
@property(nonatomic, readonly) BOOL enabled;
@property(nonatomic, assign) BOOL retained;
// A background check runs now and needs the full poll rate.
@property(nonatomic, readonly) BOOL refreshing;
@property(nonatomic, strong) NSURL *profileRoot;
@property(nonatomic, weak) UIViewController *presenter;
- (void)registerTasks;
- (void)prepareStorage:(void (^)(BOOL))completion;
- (void)suspend;
- (void)foreground;
- (void)poll;
- (void)authenticate:(void (^)(void))completion;
- (void)showUnlockButtonIn:(UIView *)cover
               completion:(void (^)(void))completion
                    close:(void (^)(void))close;
@end

bool im_native_background_enabled(void);
void im_native_notification_settings(void);
