#import <XCTest/XCTest.h>
#import "../../native/MessageMenu.h"
extern BOOL probeValid;
extern BOOL probeDelete;
extern uint64_t probeToken;
@interface ImMessageMenu (Contract)
- (UIMenu *)menuForToken:(uint64_t)token;
- (UITargetedPreview *)previewForToken:(uint64_t)token;
@end
@interface MessageMenuTests : XCTestCase
@end
@implementation MessageMenuTests
- (UIView *)host {
    for (UIScene *scene in
         UIApplication.sharedApplication.connectedScenes) {
        if ([scene isKindOfClass:UIWindowScene.class]) {
            return ((UIWindowScene *)scene).windows.firstObject
                .rootViewController.view;
        }
    }
    return nil;
}
- (void)testNativePreviewAndActionsUseSelectedMessage {
    probeValid = YES;
    probeDelete = YES;
    ImMessageMenu *owner = [[ImMessageMenu alloc]
        initWithView:self.host window:NULL];
    UIContextMenuConfiguration *config = [owner
        contextMenuInteraction:owner.interaction
        configurationForMenuAtLocation:CGPointMake(40, 40)];
    XCTAssertNotNil(config);
    UIMenu *menu = [owner menuForToken:probeToken];
    XCTAssertEqual(menu.children.count, 2u);
    XCTAssertEqualObjects(((UIAction *)menu.children[0]).title, @"Copy");
    XCTAssertTrue(((UIAction *)menu.children[1]).attributes
                  & UIMenuElementAttributesDestructive);
    UITargetedPreview *preview = [owner previewForToken:probeToken];
    XCTAssertTrue([preview isKindOfClass:UITargetedPreview.class]);
    if ([preview isKindOfClass:UITargetedPreview.class]) {
        XCTAssertEqual(preview.view.bounds.size.width, 180);
        XCTAssertEqual(preview.view.bounds.size.height, 64);
        XCTAssertEqual(preview.target.center.x, 110);
        XCTAssertEqual(preview.target.center.y, 52);
        XCTAssertEqual(preview.target.container, self.host);
    }
    XCTAssertEqualObjects(preview.view.accessibilityLabel, @"hello 🌍");
    [owner dismiss];
    XCTAssertTrue(preview.view.hidden);
    XCTAssertNil([owner previewForToken:probeToken]);
    XCTAssertNil([owner contextMenuInteraction:owner.interaction
        configurationForMenuAtLocation:CGPointZero]);
}
- (void)testPermissionAndInvalidationRemoveActionsAndPreview {
    probeValid = YES;
    probeDelete = NO;
    ImMessageMenu *owner = [[ImMessageMenu alloc]
        initWithView:self.host window:NULL];
    UIContextMenuConfiguration *config = [owner
        contextMenuInteraction:owner.interaction
        configurationForMenuAtLocation:CGPointMake(40, 40)];
    XCTAssertEqual(([owner menuForToken:probeToken]).children.count, 1u);
    probeValid = NO;
    [owner validate];
    XCTAssertNil([owner previewForToken:probeToken]);
    XCTAssertEqual(([owner menuForToken:probeToken]).children.count, 0u);
}
@end
