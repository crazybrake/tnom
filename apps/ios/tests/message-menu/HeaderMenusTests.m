#import <XCTest/XCTest.h>
#import "../../native/HeaderMenus.h"
extern BOOL listSearchProbeVisible;
extern BOOL listSearchProbeActive;
extern CGFloat listSearchProbeHeight;
extern CGRect listSearchProbeClip;
extern NSString *listSearchProbeText;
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
- (UIButton *)findButton:(NSString *)identifier in:(UIView *)parent {
    for (UIView *view in parent.subviews) {
        if ([view.accessibilityIdentifier isEqual:identifier] &&
            [view isKindOfClass:UIButton.class]) return (id)view;
        UIButton *found = [self findButton:identifier in:view];
        if (found) return found;
    }
    return nil;
}
- (UIButton *)button:(NSString *)identifier {
    return [self findButton:identifier in:self.host];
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
- (void)tearDown {
    headerProbeVisible = NO;
    listSearchProbeVisible = NO;
    listSearchProbeActive = YES;
    listSearchProbeHeight = 44;
    listSearchProbeClip = CGRectMake(0, 0, 400, 900);
}
- (void)testHeaderListUsesNativeMenuAndHidesWhenSourceDisappears {
    ImHeaderMenus *menus = [[ImHeaderMenus alloc] initWithView:self.host];
    [menus poll];
    UIButton *button = [self button:@"header-menu-list"];
    XCTAssertNotNil(button);
    XCTAssertTrue(button.showsMenuAsPrimaryAction);
    XCTAssertTrue(button.automaticallyUpdatesConfiguration);
    XCTAssertEqual(button.buttonType, UIButtonTypeSystem);
    XCTAssertNotNil(button.configuration.image);
    XCTAssertNotNil(button.menu);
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
    XCTAssertEqual(button.buttonType, UIButtonTypeSystem);
    XCTAssertNotNil(button.configuration.image);
    XCTAssertNotNil(button.menu);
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
- (void)testBothHeadersKeepStandardButtonBehaviorDuringPolling {
    for (uint32_t slot = 1; slot <= 2; slot++) {
        headerProbeVisible = YES;
        headerProbeSlot = slot;
        headerProbeKind = slot == 1 ? 5 : 2;
        ImHeaderMenus *menus = [[ImHeaderMenus alloc]
            initWithView:self.host];
        [menus poll];
        UIButton *button = [self button:slot == 1
            ? @"header-menu-list" : @"header-menu-chat"];
        XCTAssertTrue(button.automaticallyUpdatesConfiguration);
        XCTAssertTrue(button.showsMenuAsPrimaryAction);
        UIColor *normal = button.configuration.baseBackgroundColor;
        UIImage *image = button.configuration.image;
        for (NSUInteger tick = 0; tick < 10; tick++) {
            [menus poll];
            [button layoutIfNeeded];
            XCTAssertEqualObjects(button.configuration.baseBackgroundColor,
                normal);
            XCTAssertEqualObjects(button.configuration.image, image);
        }
        [menus suspend];
    }
}
- (void)testRevealedSearchKeepsHeaderAndWaitsForTap {
    listSearchProbeVisible = YES;
    listSearchProbeActive = NO;
    listSearchProbeText = @"";
    ImHeaderMenus *menus = [[ImHeaderMenus alloc] initWithView:self.host];
    [menus poll];
    UIButton *reveal = [self button:@"reveal-chat-list-search"];
    XCTAssertNotNil(reveal);
    XCTAssertEqual(reveal.buttonType, UIButtonTypeSystem);
    XCTAssertEqual(reveal.titleLabel.numberOfLines, 1);
    XCTAssertNotNil([self button:@"header-menu-list"]);
    XCTAssertNil([menus valueForKey:@"searchBar"]);
    for (NSUInteger tick = 0; tick < 5; tick++) {
        [menus poll];
        XCTAssertEqual([self button:@"reveal-chat-list-search"], reveal);
    }
    [reveal sendActionsForControlEvents:
        UIControlEventPrimaryActionTriggered];
    [menus poll];
    UISearchBar *bar = [menus valueForKey:@"searchBar"];
    XCTAssertNotNil(bar);
    XCTAssertTrue(bar.searchTextField.isFirstResponder);
    XCTAssertNil([self button:@"header-menu-list"]);
    XCTAssertNil(reveal.superview);
    XCTAssertLessThan(bar.frame.origin.y, 140);
    [menus suspend];
}
- (void)testSearchListRowClipsBelowTheFixedHeader {
    listSearchProbeVisible = YES;
    listSearchProbeActive = NO;
    listSearchProbeClip = CGRectMake(0, 150, 400, 500);
    ImHeaderMenus *menus = [[ImHeaderMenus alloc] initWithView:self.host];
    [menus poll];
    UIButton *reveal = [self button:@"reveal-chat-list-search"];
    XCTAssertNotNil(reveal);
    XCTAssertTrue(reveal.superview.clipsToBounds);
    XCTAssertEqualWithAccuracy(reveal.superview.frame.origin.y, 150, .1);
    XCTAssertEqualWithAccuracy(reveal.superview.frame.size.height, 34, .1);
    XCTAssertEqualWithAccuracy(reveal.frame.origin.y, -10, .1);
    [menus suspend];
    XCTAssertNil(reveal.superview);
}
- (void)testTallSearchKeepsTheStandardCloseSize {
    listSearchProbeVisible = YES;
    listSearchProbeActive = YES;
    listSearchProbeHeight = 88;
    ImHeaderMenus *menus = [[ImHeaderMenus alloc] initWithView:self.host];
    [menus poll];
    UISearchBar *bar = [menus valueForKey:@"searchBar"];
    UIButton *close = [self button:@"close-list-search"];
    XCTAssertEqualWithAccuracy(bar.frame.size.height, 88, .1);
    XCTAssertEqualWithAccuracy(close.frame.size.height, 44, .1);
    XCTAssertEqualWithAccuracy(CGRectGetMidY(close.frame),
        CGRectGetMidY(bar.frame), .1);
    XCTAssertLessThanOrEqual(CGRectGetMaxX(bar.frame),
        CGRectGetMinX(close.frame));
    [menus suspend];
}
- (void)testNativeSearchReplacesHeaderWithMatchingCloseButton {
    ImHeaderMenus *baseline = [[ImHeaderMenus alloc]
        initWithView:self.host];
    [baseline poll];
    CGSize menuSize = [self button:@"header-menu-list"].frame.size;
    [baseline suspend];
    listSearchProbeVisible = YES;
    listSearchProbeText = @"";
    ImHeaderMenus *menus = [[ImHeaderMenus alloc] initWithView:self.host];
    [menus poll];
    UISearchBar *bar = [menus valueForKey:@"searchBar"];
    XCTAssertNotNil(bar);
    XCTAssertNil([self button:@"header-menu-list"]);
    UIButton *close = [self button:@"close-list-search"];
    XCTAssertTrue(CGSizeEqualToSize(close.frame.size, menuSize));
    [bar.delegate searchBar:bar textDidChange:@"שלום" ];
    XCTAssertEqualObjects(listSearchProbeText, @"שלום");
    [close sendActionsForControlEvents:UIControlEventTouchUpInside];
    XCTAssertFalse(listSearchProbeVisible);
    XCTAssertNil(bar.superview);
    [menus poll];
    XCTAssertNotNil([self button:@"header-menu-list"]);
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
