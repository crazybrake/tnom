#import <XCTest/XCTest.h>
@interface ServersUITests : XCTestCase
@end
@implementation ServersUITests
- (void)testServersListOpensOneServerAndReturns {
    self.continueAfterFailure = NO;
    XCUIApplication *app = [XCUIApplication new];
    [app launch];
    [app.buttons[@"fixture-open-settings"] tap];
    [app.cells[@"settings-connection"] tap];
    [app.cells[@"settings-connection-summary"] tap];
    XCTAssertTrue([app.navigationBars[@"Servers"]
        waitForExistenceWithTimeout:5]);
    XCTAssertTrue(app.staticTexts[@"Connected"].exists);
    XCTAssertTrue(app.staticTexts[@"Second server"].exists);
    XCTAssertFalse(app.staticTexts[@"first.example:443"].exists);
    XCUIElementQuery *servers = [app.cells containingPredicate:
        [NSPredicate predicateWithFormat:
            @"identifier BEGINSWITH 'server-'"]];
    XCUIElement *first = [servers elementBoundByIndex:0];
    [first tap];
    XCTAssertTrue([app.cells[@"settings-server-address"]
        waitForExistenceWithTimeout:5]);
    XCTAssertTrue(app.staticTexts[@"first.example:443"].exists);
    XCTAssertFalse(app.staticTexts[@"second.onion:443"].exists);
    [app.cells[@"settings-server-reconnect"] tap];
    XCTAssertTrue(app.navigationBars[@"Server"].exists);
    [app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue(app.navigationBars[@"Servers"].exists);
    XCTAssertTrue(app.staticTexts[@"Second server"].exists);
}
@end
