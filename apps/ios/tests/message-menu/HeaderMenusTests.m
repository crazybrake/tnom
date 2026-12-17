#import <XCTest/XCTest.h>
#import "../../native/HeaderMenus.h"
extern BOOL headerProbeVisible;
extern uint64_t headerProbeToken;
extern uint32_t headerProbeSlot, headerProbeKind, headerProbeActions, headerProbeDisabled;
extern CGRect headerProbeFrame;
@interface HeaderMenusTests : XCTestCase
@end
@implementation HeaderMenusTests
- (UIView *)host {
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes)
        if ([scene isKindOfClass:UIWindowScene.class])
            return ((UIWindowScene *)scene).windows.firstObject.rootViewController.view;
    return nil;
}
- (UIButton *)button:(NSString *)identifier {
    for (UIView *view in self.host.subviews)
        if ([view.accessibilityIdentifier isEqual:identifier] && [view isKindOfClass:UIButton.class])
            return (UIButton *)view;
    return nil;
}
- (void)setUp {
    headerProbeVisible = YES;
    headerProbeToken = 9001;
    headerProbeSlot = 1;
    headerProbeKind = 5;
    headerProbeActions = 0x3e;
    headerProbeDisabled = 0;
    headerProbeFrame = CGRectMake(240, 80, 44, 44);
}
- (void)tearDown { headerProbeVisible = NO; }
- (void)testHeaderListUsesNativeMenuAndHidesWhenSourceDisappears {
    ImHeaderMenus *menus = [[ImHeaderMenus alloc] initWithView:self.host];
    [menus poll];
    UIButton *button = [self button:@"header-menu-list"];
    XCTAssertNotNil(button);
    XCTAssertTrue(button.showsMenuAsPrimaryAction);
    XCTAssertEqual(button.menu.children.count, 5u);
    if (button.menu.children.count == 5)
        XCTAssertEqualObjects(((UIAction *)button.menu.children[4]).title, @"Settings");
    CGRect frame = button.frame;
    [menus poll];
    XCTAssertEqualObjects(button, [self button:@"header-menu-list"]);
    XCTAssertTrue(CGRectEqualToRect(frame, button.frame));
    headerProbeVisible = NO;
    [menus poll];
    XCTAssertNil(button.superview);
    [menus suspend];
}
- (void)testHeaderChatUsesOnlyCurrentRoleActions {
    headerProbeSlot = 2;
    headerProbeKind = 2;
    headerProbeActions = (1u << 1) | (1u << 7);
    ImHeaderMenus *menus = [[ImHeaderMenus alloc] initWithView:self.host];
    [menus poll];
    UIButton *button = [self button:@"header-menu-chat"];
    XCTAssertEqual(button.menu.children.count, 2u);
    if (button.menu.children.count == 2) {
        XCTAssertEqualObjects(((UIAction *)button.menu.children[0]).title, @"Info");
        XCTAssertEqualObjects(((UIAction *)button.menu.children[1]).title, @"Leave group");
    }
    headerProbeDisabled = 1u << 7;
    headerProbeToken++;
    [menus poll];
    if (button.menu.children.count == 2)
        XCTAssertTrue(((UIAction *)button.menu.children[1]).attributes & UIMenuElementAttributesDisabled);
    [menus suspend];
}
- (void)testHeaderRejectsAnOffscreenSource {
    headerProbeFrame = CGRectMake(-200, 80, 44, 44);
    ImHeaderMenus *menus = [[ImHeaderMenus alloc] initWithView:self.host];
    [menus poll];
    XCTAssertNil([self button:@"header-menu-list"]);
    [menus suspend];
}
@end
