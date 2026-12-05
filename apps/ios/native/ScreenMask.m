#import "ScreenMask.h"
#import <QuartzCore/QuartzCore.h>

extern void im_ios_mask_profile(const ImScreenBand *, size_t, float, float);

NSData *ImScreenMaskProfile(CGSize size, CGFloat scale, CGFloat radius) {
    if (size.width <= 0 || size.height <= 0 || scale <= 0) return nil;
    if (radius <= 0) {
        ImScreenBand band = {0, 0, size.width, size.height, 1};
        return [NSData dataWithBytes:&band length:sizeof(band)];
    }
    size_t width = ceil(size.width * scale);
    size_t height = ceil(size.height * scale);
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    CGContextRef context = CGBitmapContextCreate(NULL, width, height, 8,
        width * 4, space, kCGImageAlphaPremultipliedLast
                         | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    if (!context) return nil;
    CGContextClearRect(context, CGRectMake(0, 0, width, height));
    CGContextScaleCTM(context, scale, scale);
    CALayer *layer = [CALayer layer];
    layer.bounds = (CGRect){CGPointZero, size};
    layer.backgroundColor = UIColor.whiteColor.CGColor;
    layer.cornerRadius = MIN(radius, MIN(size.width, size.height) / 2);
    layer.cornerCurve = kCACornerCurveContinuous;
    layer.masksToBounds = YES;
    [layer renderInContext:context];
    const uint8_t *pixels = CGBitmapContextGetData(context);
    NSMutableData *bands = [NSMutableData new];
    for (size_t y = 0; y < height; y++) {
        size_t x = 0;
        while (x < width) {
            uint8_t alpha = pixels[(y * width + x) * 4 + 3];
            size_t start = x++;
            while (x < width
                && pixels[(y * width + x) * 4 + 3] == alpha) x++;
            if (!alpha) continue;
            CGFloat left = start / scale;
            CGFloat top = y / scale;
            CGFloat right = MIN(x / scale, size.width);
            CGFloat bottom = MIN((y + 1) / scale, size.height);
            if (right <= left || bottom <= top) continue;
            ImScreenBand band = {left, top, right - left, bottom - top,
                alpha / 255.0f};
            NSUInteger count = bands.length / sizeof(ImScreenBand);
            ImScreenBand *previous = count
                ? ((ImScreenBand *)bands.mutableBytes) + count - 1 : NULL;
            if (previous && previous->x == band.x
                && previous->width == band.width
                && previous->opacity == band.opacity
                && fabs(previous->y + previous->height - band.y) < 0.001) {
                previous->height = band.y + band.height - previous->y;
            } else {
                [bands appendBytes:&band length:sizeof(band)];
            }
        }
    }
    CGContextRelease(context);
    return bands;
}

@interface ImScreenMask ()
@property(nonatomic, strong) UIView *probe;
@property(nonatomic, assign) CGSize size;
@property(nonatomic, assign) CGFloat scale;
@property(nonatomic, assign) CGFloat radius;
@end

@implementation ImScreenMask
- (void)updateInWindow:(UIWindow *)window {
    if (!window) return;
    CGSize size = window.bounds.size;
    CGFloat scale = window.screen.scale;
    CGFloat radius = 0;
    if (@available(iOS 26.0, *)) {
        if (!self.probe) {
            self.probe = [UIView new];
            self.probe.hidden = YES;
            self.probe.userInteractionEnabled = NO;
            self.probe.cornerConfiguration = [UICornerConfiguration
                configurationWithRadius:
                    UICornerRadius.containerConcentricRadius];
        }
        if (self.probe.superview != window) {
            [window insertSubview:self.probe atIndex:0];
        }
        self.probe.frame = window.bounds;
        radius = [self.probe
            effectiveRadiusForCorner:UIRectCornerAllCorners];
    } else {
        // Older UIKit has no public display-corner geometry API.
        UIEdgeInsets safe = window.safeAreaInsets;
        CGFloat edge = MAX(safe.top, MAX(safe.left, safe.right));
        if (safe.bottom > 0) {
            radius = window.traitCollection.userInterfaceIdiom
                == UIUserInterfaceIdiomPad ? 18 : MAX(0, edge - 4);
        }
    }
    if (CGSizeEqualToSize(size, self.size)
        && scale == self.scale && radius == self.radius) return;
    self.size = size;
    self.scale = scale;
    self.radius = radius;
    NSData *profile = ImScreenMaskProfile(size, scale, radius);
    im_ios_mask_profile(profile.bytes,
        profile.length / sizeof(ImScreenBand), size.width, size.height);
}
@end
