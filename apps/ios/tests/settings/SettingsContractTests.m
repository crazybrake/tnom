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
- (void)setUp { [fixtureSettings close]; [self waitForRoot]; }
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
@end
