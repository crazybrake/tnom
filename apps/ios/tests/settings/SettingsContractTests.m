#import <XCTest/XCTest.h>
#import "../../native/Settings.h"
extern ImSettings *fixtureSettings;
extern UINavigationController *fixtureNavigation;
extern NSMutableDictionary *fixtureData;
void FixtureInvalidate(void);
@interface SettingsContractTests : XCTestCase
@end
@implementation SettingsContractTests
- (void)waitForRoot {
    XCTNSPredicateExpectation *ready = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithBlock:
            ^BOOL(id object, NSDictionary *bindings) {
                return fixtureNavigation.viewControllers.count == 1 &&
                    !fixtureNavigation.transitionCoordinator;
            }] object:nil];
    [self waitForExpectations:@[ready] timeout:5];
}
- (void)setUp {
    self.continueAfterFailure = NO;
    [fixtureSettings close]; [self waitForRoot];
    fixtureData[@"code_warning"] = @YES;
    fixtureData[@"theme"] = @0;
}
- (void)waitForNavigation {
    XCTNSPredicateExpectation *ready = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithBlock:
            ^BOOL(id object, NSDictionary *bindings) {
                return !fixtureNavigation.transitionCoordinator;
            }] object:nil];
    [self waitForExpectations:@[ready] timeout:5];
}
- (void)tearDown { [fixtureSettings close]; [self waitForRoot]; }
- (void)testSettingsUsesGroupedNavigationAndRetainsItsController {
    [fixtureSettings openSource:42];
    XCTAssertTrue(fixtureSettings.isShowing);
    UITableViewController *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqual(page.tableView.style, UITableViewStyleInsetGrouped);
    for (int n = 0; n < 5; ++n) [fixtureSettings poll];
    XCTAssertEqual(fixtureNavigation.topViewController, page);
    XCTAssertEqual(fixtureNavigation.viewControllers.count, 2u);
}
- (void)testInvalidatedSnapshotClosesTheFlow {
    [fixtureSettings openSource:42];
    FixtureInvalidate();
    [fixtureSettings poll];
    XCTAssertFalse(fixtureSettings.isShowing);
    [self waitForRoot];
    XCTAssertEqual(fixtureNavigation.viewControllers.count, 1u);
}
- (void)testOpeningSettingsDoesNotOpenNotificationConsent {
    fixtureData[@"notification_opened"] = @NO;
    [fixtureSettings openSource:42];
    [fixtureSettings poll];
    XCTAssertFalse([fixtureData[@"notification_opened"] boolValue]);
}
- (void)testConnectionEditKeepsTextAndFocusWhenStatusChanges {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"connection"]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertNotNil(page.bridgeLine);
    page.bridgeLine.text = @"unfinished bridge line";
    XCTAssertTrue([page.bridgeLine becomeFirstResponder]);
    UITextField *field = page.bridgeLine;
    fixtureData[@"connection"] = @"Checking connection";
    [fixtureSettings poll];
    XCTAssertEqual(page.bridgeLine, field);
    XCTAssertEqualObjects(field.text, @"unfinished bridge line");
    XCTAssertTrue(field.isFirstResponder);
}
- (void)testCodeWarningUsesAnExplicitNativeSwitch {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    UITableViewCell *cell = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:4 inSection:0]];
    XCTAssertTrue([cell.accessoryView isKindOfClass:UISwitch.class]);
    UISwitch *toggle = (id)cell.accessoryView;
    toggle.on = NO;
    [toggle sendActionsForControlEvents:UIControlEventValueChanged];
    XCTAssertFalse([fixtureData[@"code_warning"] boolValue]);
    XCTAssertFalse(toggle.on);
}
@end
