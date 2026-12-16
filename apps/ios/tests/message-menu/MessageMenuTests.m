#import <XCTest/XCTest.h>
#import "../../native/MessageMenu.h"
extern BOOL probeValid;
extern BOOL probeDelete;
extern uint64_t probeToken;
extern uint32_t probeKind;
extern uint32_t probeDisabled;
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
    probeKind = 0;
    probeDisabled = 0;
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
- (void)testSavedMessagesUsesDeleteWithoutForAllAndKeepsMessagePreview {
    probeValid = YES;
    probeKind = 4;
    probeDisabled = 0;
    probeDelete = YES;
    ImMessageMenu *owner = [[ImMessageMenu alloc] initWithView:self.host window:NULL];
    XCTAssertNotNil([owner contextMenuInteraction:owner.interaction
        configurationForMenuAtLocation:CGPointMake(40, 40)]);
    UIMenu *menu = [owner menuForToken:probeToken];
    XCTAssertEqual(menu.children.count, 2u);
    if (menu.children.count == 2) {
        XCTAssertEqualObjects(((UIAction *)menu.children[0]).title, @"Copy");
        XCTAssertEqualObjects(((UIAction *)menu.children[1]).title, @"Delete");
    }
    UITargetedPreview *preview = [owner previewForToken:probeToken];
    XCTAssertEqual(preview.view.bounds.size.width, 180);
    [owner dismiss];
    probeKind = 0;
}
- (void)testParticipantActionsShareNativeMenuAndDisabledReason {
    probeValid = YES;
    probeKind = 3;
    probeDisabled = 1 << 10;
    ImMessageMenu *owner = [[ImMessageMenu alloc]
        initWithView:self.host window:NULL];
    UIContextMenuConfiguration *config = [owner
        contextMenuInteraction:owner.interaction
        configurationForMenuAtLocation:CGPointMake(40, 40)];
    XCTAssertNotNil(config);
    UIMenu *menu = [owner menuForToken:probeToken];
    XCTAssertEqualObjects(menu.title, @"Amy");
    XCTAssertEqual(menu.children.count, 5u);
    if (menu.children.count == 5) {
        XCTAssertEqualObjects(((UIAction *)menu.children[0]).title,
            @"Verify");
        XCTAssertEqualObjects(((UIAction *)menu.children[1]).title,
            @"Make Owner");
        UIAction *remove = (id)menu.children[2];
        XCTAssertTrue(remove.attributes
            & UIMenuElementAttributesDestructive);
        UIAction *access = (id)menu.children[3];
        XCTAssertTrue(access.attributes & UIMenuElementAttributesDisabled);
        XCTAssertEqualObjects(access.subtitle, @"No invitations left");
    }
    XCTAssertEqualObjects([owner previewForToken:probeToken]
        .view.accessibilityLabel, @"Amy");
    [owner dismiss];
    probeKind = probeDisabled = 0;
}
- (void)testPermissionAndInvalidationRemoveActionsAndPreview {
    probeValid = YES;
    probeKind = 0;
    probeDisabled = 0;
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
- (void)testChatRowUsesSamePreviewAndKeepsBlockedLeaveDisabled {
    probeValid = YES;
    probeKind = 2;
    probeDisabled = 1 << 7;
    ImMessageMenu *owner = [[ImMessageMenu alloc]
        initWithView:self.host window:NULL];
    UIContextMenuConfiguration *config = [owner
        contextMenuInteraction:owner.interaction
        configurationForMenuAtLocation:CGPointMake(40, 40)];
    XCTAssertNotNil(config);
    NSArray *items = [owner menuForToken:probeToken].children;
    XCTAssertEqual(items.count, 3u);
    if (items.count == 3) {
        XCTAssertEqualObjects(((UIAction *)items[0]).title, @"Info");
        XCTAssertEqualObjects(((UIAction *)items[1]).title, @"Rename…");
        UIAction *leave = items[2];
        XCTAssertEqualObjects(leave.title, @"Leave group");
        XCTAssertTrue(leave.attributes & UIMenuElementAttributesDisabled);
        XCTAssertTrue(leave.attributes
            & UIMenuElementAttributesDestructive);
    }
    UITargetedPreview *preview = [owner previewForToken:probeToken];
    XCTAssertNotNil(preview);
    XCTAssertEqual(preview.target.center.y, 52);
    [owner dismiss];
    XCTAssertTrue(preview.view.hidden);
    probeKind = 0;
    probeDisabled = 0;
}
@end
