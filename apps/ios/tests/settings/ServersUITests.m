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
    XCTAssertTrue([app.navigationBars[@"Connection"]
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
    XCTAssertTrue(app.navigationBars[@"Connection"].exists);
    XCTAssertTrue(app.staticTexts[@"Second server"].exists);
}
- (void)testOnionDetailsShowSnowflakeAndNativeActions {
    self.continueAfterFailure = NO;
    XCUIApplication *app = [XCUIApplication new];
    app.launchArguments = @[@"--snowflake",@"--connection-entry",
        @"--long-address",@"--dark-theme",@"--busy-reconnect"];
    [app launch];
    [app.buttons[@"fixture-open-settings"] tap];
    XCTAssertTrue([app.navigationBars[@"Connection"]
        waitForExistenceWithTimeout:5]);
    XCUIElementQuery *servers = [app.cells containingPredicate:
        [NSPredicate predicateWithFormat:
            @"identifier BEGINSWITH 'server-'"]];
    [[servers elementBoundByIndex:1] tap];
    XCTAssertTrue([app.switches[@"settings-bridge-snowflake"]
        waitForExistenceWithTimeout:5]);
    XCTAssertTrue(app.staticTexts[@"Snowflake"].exists);
    XCTAssertFalse(app.staticTexts[@"Chat tokens"].exists);
    XCTAssertFalse(app.staticTexts[@"Client protocol"].exists);
    XCUIElement *reconnect =
        app.cells[@"settings-server-reconnect"];
    if (!reconnect.hittable) [app.tables.firstMatch swipeUp];
    XCTAssertTrue(reconnect.hittable);
    XCTAttachment *image = [XCTAttachment
        attachmentWithScreenshot:app.screenshot];
    image.name = @"Onion server with Snowflake";
    image.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:image];
    [reconnect tap];
    XCTAssertTrue(app.navigationBars[@"Server"].exists);
    XCTAssertFalse(reconnect.enabled);
    XCTAttachment *busyImage = [XCTAttachment
        attachmentWithScreenshot:app.screenshot];
    busyImage.name = @"Server actions while reconnect is pending";
    busyImage.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:busyImage];
    [app.tables.firstMatch swipeDown];
    XCUIElement *snowflake = app.switches[@"settings-bridge-snowflake"];
    if (!snowflake.hittable) [app.tables.firstMatch swipeDown];
    [snowflake tap];
    XCTAssertEqualObjects(snowflake.value,@"0");
    [snowflake tap];
    XCTAssertEqualObjects(snowflake.value,@"1");
    XCTAssertTrue(app.navigationBars[@"Server"].exists);
    [app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue(app.navigationBars[@"Connection"].exists);
    [app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue(app.buttons[@"fixture-open-settings"].exists);
}

- (void)testServerNameEditsInlineWithPencil {
    self.continueAfterFailure = NO;
    XCUIApplication *app = [XCUIApplication new];
    [app launch];
    [app.buttons[@"fixture-open-settings"] tap];
    [app.cells[@"settings-connection"] tap];
    XCUIElementQuery *servers = [app.cells containingPredicate:
        [NSPredicate predicateWithFormat:
            @"identifier BEGINSWITH 'server-'"]];
    [[servers elementBoundByIndex:0] tap];
    [app.buttons[@"settings-server-edit-name"] tap];
    XCUIElement *name = app.textFields[@"settings-server-alias"];
    XCTAssertTrue([name waitForExistenceWithTimeout:5]);
    XCTAssertFalse(app.staticTexts[@"Local name"].exists);
    [name.buttons.firstMatch tap];
    [name typeText:@"Friends"];
    [app.navigationBars.buttons[@"Done"] tap];
    XCTAssertTrue([app.staticTexts[@"Friends"]
        waitForExistenceWithTimeout:5]);
    XCTAssertFalse(name.exists);
    [app.buttons[@"settings-server-edit-name"] tap];
    XCTAssertTrue([name waitForExistenceWithTimeout:5]);
    [app.navigationBars.buttons[@"Cancel"] tap];
    XCTAssertFalse(name.exists);
    XCTAssertTrue(app.staticTexts[@"Friends"].exists);
}

- (void)testLargeStatusAndSeparatedAppearance {
    self.continueAfterFailure = NO;
    XCUIApplication *app = [XCUIApplication new];
    app.launchArguments = @[@"--dark-theme",@"--large-text",
        @"--long-status"];
    [app launch];
    [app.buttons[@"fixture-open-settings"] tap];
    [app.cells[@"settings-connection"] tap];
    XCUIElementQuery *servers = [app.cells containingPredicate:
        [NSPredicate predicateWithFormat:
            @"identifier BEGINSWITH 'server-'"]];
    [[servers elementBoundByIndex:1] tap];
    XCTAssertTrue([app.staticTexts[@"No connection confirmed yet"]
        waitForExistenceWithTimeout:5]);
    XCTAttachment *status = [XCTAttachment
        attachmentWithScreenshot:app.screenshot];
    status.name = @"Long server status at large text size";
    status.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:status];
    [app.navigationBars.buttons.firstMatch tap];
    [app.navigationBars.buttons.firstMatch tap];
    [app.cells[@"settings-appearance"] tap];
    XCUIElement *background = [app.staticTexts matchingPredicate:
        [NSPredicate predicateWithFormat:@"label ==[c] %@",
            @"Chat background"]].firstMatch;
    XCTAssertTrue([background waitForExistenceWithTimeout:5]);
    XCTAssertTrue(([app.staticTexts matchingPredicate:
        [NSPredicate predicateWithFormat:@"label ==[c] %@",
            @"Theme"]].firstMatch.exists));
    XCTAssertTrue(app.cells[@"settings-theme-dark"].exists);
    XCTAttachment *appearance = [XCTAttachment
        attachmentWithScreenshot:app.screenshot];
    appearance.name = @"Separate theme and chat background";
    appearance.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:appearance];
}

@end
