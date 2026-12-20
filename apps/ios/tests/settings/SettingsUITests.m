#import <XCTest/XCTest.h>
@interface SettingsUITests : XCTestCase
@property XCUIApplication *app;
@end
@implementation SettingsUITests
- (void)setUp {
    self.continueAfterFailure = NO;
    self.app = [XCUIApplication new];
    [self.app launch];
}
- (void)testSettingsNavigatesAndReturnsToThePreviousScreen {
    [self.app.buttons[@"fixture-open-settings"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Settings"]
        waitForExistenceWithTimeout:5]);
    [self.app.cells[@"settings-connection"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Connection"]
        waitForExistenceWithTimeout:5]);
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue(self.app.buttons[@"fixture-open-settings"].exists);
}
@end
