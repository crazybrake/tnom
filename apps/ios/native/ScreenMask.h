#import <UIKit/UIKit.h>

typedef struct {
    float x, y, width, height, opacity;
} ImScreenBand;

NSData *ImScreenMaskProfile(CGSize size, CGFloat scale, CGFloat radius);

@interface ImScreenMask : NSObject
- (void)updateInWindow:(UIWindow *)window;
@end
