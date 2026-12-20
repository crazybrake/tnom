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
- (void)testAppearanceUsesNativeThemeChoices {
    [self.app.buttons[@"fixture-open-settings"] tap];
    [self.app.cells[@"settings-appearance"] tap];
    XCUIElement *dark = self.app.cells[@"settings-theme-dark"];
    XCTAssertTrue([dark waitForExistenceWithTimeout:5]);
    [dark tap];
    XCTAssertTrue(self.app.cells[@"settings-theme-system"].exists);
    XCTAssertTrue(self.app.cells[@"settings-theme-light"].exists);
}
- (void)testBridgeReturnUsesTheAddAction {
    [self.app.buttons[@"fixture-open-settings"] tap];
    [self.app.cells[@"settings-connection"] tap];
    XCUIElement *field = self.app.textFields[@"settings-bridge-input"];
    XCTAssertTrue([field waitForExistenceWithTimeout:5]);
    [field tap]; [field typeText:@"obfs4 fixture\n"];
    XCTAssertTrue([self.app.staticTexts[@"Bridge line added"]
        waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(field.value, @"obfs4 ... or webtunnel ...");
}
@end
