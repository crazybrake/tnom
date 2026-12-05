#import <XCTest/XCTest.h>
#import "../../native/ScreenMask.h"
extern NSUInteger maskProfileCalls;
extern NSData *lastMaskProfile;
@interface MaskTests : XCTestCase
@end
@implementation MaskTests
- (CGFloat)alpha:(NSData *)data x:(CGFloat)x y:(CGFloat)y {
    const ImScreenBand *bands = data.bytes;
    for (NSUInteger n = 0; n < data.length / sizeof(*bands); n++) {
        ImScreenBand b = bands[n];
        if (x >= b.x && x < b.x + b.width
            && y >= b.y && y < b.y + b.height) return b.opacity;
    }
    return 0;
}
- (void)testContinuousContourClipsCornersAndKeepsCenter {
    NSData *data = ImScreenMaskProfile(CGSizeMake(100, 180), 2, 30);
    XCTAssertNotNil(data);
    XCTAssertEqual([self alpha:data x:0.25 y:0.25], 0);
    XCTAssertEqual([self alpha:data x:50 y:90], 1);
    const ImScreenBand *bands = data.bytes;
    BOOL partial = NO;
    for (NSUInteger n = 0; n < data.length / sizeof(*bands); n++) {
        ImScreenBand b = bands[n];
        XCTAssertGreaterThan(b.width, 0);
        XCTAssertGreaterThan(b.height, 0);
        XCTAssertGreaterThan(b.opacity, 0);
        XCTAssertLessThanOrEqual(b.opacity, 1);
        XCTAssertGreaterThanOrEqual(b.x, 0);
        XCTAssertGreaterThanOrEqual(b.y, 0);
        XCTAssertLessThanOrEqual(b.x + b.width, 100);
        XCTAssertLessThanOrEqual(b.y + b.height, 180);
        partial |= b.opacity < 1;
    }
    XCTAssertTrue(partial);
}
- (void)testSquareScreenIsOneOpaqueBand {
    NSData *data = ImScreenMaskProfile(CGSizeMake(100, 180), 2, 0);
    XCTAssertEqual(data.length, sizeof(ImScreenBand));
    XCTAssertEqual([self alpha:data x:0.25 y:0.25], 1);
    XCTAssertEqual([self alpha:data x:99.75 y:179.75], 1);
}
- (void)testProfileIsCachedForUnchangedWindowGeometry {
    UIWindow *window = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if ([scene isKindOfClass:UIWindowScene.class]) {
            window = ((UIWindowScene *)scene).windows.firstObject;
            if (window) break;
        }
    }
    XCTAssertNotNil(window);
    ImScreenMask *mask = [ImScreenMask new];
    maskProfileCalls = 0;
    [mask updateInWindow:window];
    XCTAssertEqual(maskProfileCalls, 1u);
    XCTAssertGreaterThan(lastMaskProfile.length, 0u);
    [mask updateInWindow:window];
    XCTAssertEqual(maskProfileCalls, 1u);
}
@end
