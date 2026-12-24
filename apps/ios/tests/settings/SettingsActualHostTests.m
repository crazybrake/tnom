#import <XCTest/XCTest.h>

@interface SettingsActualHostTests : XCTestCase
@property(nonatomic, strong) XCUIApplication *app;
@end

@implementation SettingsActualHostTests
- (void)setUp {
    self.continueAfterFailure = NO;
    NSString *bundle = NSProcessInfo.processInfo.environment[
        @"IM_SETTINGS_ACTUAL_HOST"];
    XCTSkipUnless([bundle hasPrefix:@"local.im.settings-acceptance"],
        @"Requires a separate actual-app encrypted fixture container");
    XCUIDevice.sharedDevice.orientation = UIDeviceOrientationPortrait;
    self.app = [[XCUIApplication alloc] initWithBundleIdentifier:bundle];
    for (NSString *name in @[@"layout",@"probe",@"background",@"recovery"])
        [NSFileManager.defaultManager removeItemAtPath:
            [self signalPath:name] error:nil];
    [self.app launch];
}
- (NSString *)signalPath:(NSString *)name {
    return [NSTemporaryDirectory() stringByAppendingPathComponent:
        [@"settings-host-release-" stringByAppendingString:name]];
}
- (void)waitForSignal:(NSString *)name {
    NSLog(@"IM_SETTINGS_HOST_WAITING_%@",name.uppercaseString);
    NSString *path = [self signalPath:name];
    XCTNSPredicateExpectation *ready = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithBlock:
            ^BOOL(id object, NSDictionary *bindings) {
                return [NSFileManager.defaultManager fileExistsAtPath:path];
            }] object:nil];
    [self waitForExpectations:@[ready] timeout:120];
}
- (void)capture:(NSString *)name {
    XCTAttachment *image = [XCTAttachment attachmentWithScreenshot:
        self.app.screenshot];
    image.name = name; image.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:image];
}
- (void)unlock {
    XCUIElement *menu = self.app.buttons[@"header-menu-list"];
    XCUIElement *chatMenu = self.app.buttons[@"header-menu-chat"];
    if (![menu waitForExistenceWithTimeout:2] && !chatMenu.exists) {
        [self capture:@"Encrypted fixture login"];
        [[self.app coordinateWithNormalizedOffset:
            CGVectorMake(0.5,0.268)] tap];
        XCTAssertTrue([self.app.keyboards.firstMatch
            waitForExistenceWithTimeout:5]);
        [self.app typeText:@"582946173029\n"];
    }
    XCTNSPredicateExpectation *open = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithBlock:
            ^BOOL(id object, NSDictionary *bindings) {
                return menu.exists || chatMenu.exists;
            }] object:nil];
    [self waitForExpectations:@[open] timeout:30];
}
- (void)showList {
    XCUIElement *menu = self.app.buttons[@"header-menu-list"];
    if (!menu.exists) [[self.app coordinateWithNormalizedOffset:
        CGVectorMake(0.08,0.098)] tap];
    XCTAssertTrue([menu waitForExistenceWithTimeout:30]);
}
- (void)testActualHostSettingsEntryAndReturn {
    [self unlock]; [self showList];
    XCUIElement *menu = self.app.buttons[@"header-menu-list"];
    [menu tap];
    [self.app.buttons[@"Settings"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Settings"]
        waitForExistenceWithTimeout:5]);
    [self.app.cells[@"settings-connection"] tap];
    XCUIElementQuery *servers = [self.app.cells containingPredicate:
        [NSPredicate predicateWithFormat:
            @"identifier BEGINSWITH 'server-'"]];
    XCTAssertTrue([[servers firstMatch] waitForExistenceWithTimeout:5]);
    [self capture:@"Actual host Connection"];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.cells[@"settings-devices"] tap];
    XCTAssertTrue([self.app.cells[@"settings-add-device"]
        waitForExistenceWithTimeout:5]);
    [self capture:@"Actual host Devices"];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue([menu waitForExistenceWithTimeout:5]);
}
- (void)testActualHostReconnectKeepsItsConfirmedResult {
    [self unlock]; [self showList];
    [self.app.buttons[@"header-menu-list"] tap];
    [self.app.buttons[@"Settings"] tap];
    [self.app.cells[@"settings-connection"] tap];
    XCUIElementQuery *servers = [self.app.cells containingPredicate:
        [NSPredicate predicateWithFormat:
            @"identifier BEGINSWITH 'server-'"]];
    XCTAssertTrue([[servers firstMatch] waitForExistenceWithTimeout:5]);
    // The disposable stand enrolls its reachable server first.
    [[servers firstMatch] tap];
    XCUIElement *reconnect = self.app.cells[@"settings-server-reconnect"];
    XCTAssertTrue([reconnect waitForExistenceWithTimeout:5]);
    if (!reconnect.hittable) [self.app.tables.firstMatch swipeUp];
    [reconnect tap];
    XCUIElement *result = [[self.app descendantsMatchingType:
        XCUIElementTypeAny] matchingPredicate:[NSPredicate
            predicateWithFormat:@"label == %@",@"Connection confirmed."]]
        .firstMatch;
    BOOL confirmed = [result waitForExistenceWithTimeout:10];
    if (!confirmed) NSLog(@"Actual host hierarchy: %@",
        self.app.debugDescription);
    XCTAssertTrue(confirmed);
    XCTAssertTrue(reconnect.enabled);
    [self capture:@"Actual host confirmed reconnect"];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue([self.app.buttons[@"header-menu-list"]
        waitForExistenceWithTimeout:5]);
}
- (void)testActualHostMessagesAndRecovery {
    [self unlock]; [self selectReachableFixture];
    XCUIElement *input = self.app.textViews[@"native-message-input"];
    XCTAssertTrue([input waitForExistenceWithTimeout:5]);
    [self replace:input with:@"iOS probe: Привет שלום 👋"];
    [self touchSend:input];
    [self waitForEmpty:input];
    [input typeText:@"Settings draft"];
    [self showList];
    [self waitForSignal:@"layout"];
    [self.app.buttons[@"header-menu-list"] tap];
    [self.app.buttons[@"Settings"] tap];
    [self.app.cells[@"settings-devices"] tap];
    XCTAssertTrue([self.app.cells[@"settings-add-device"]
        waitForExistenceWithTimeout:5]);
    [self capture:@"Actual host accessibility Devices"];
    XCUIDevice.sharedDevice.orientation = UIDeviceOrientationLandscapeRight;
    XCTAssertTrue(self.app.cells[@"settings-add-device"].hittable);
    [self capture:@"Actual host accessibility landscape Devices"];
    XCUIDevice.sharedDevice.orientation = UIDeviceOrientationPortrait;
    [self waitForSignal:@"probe"];
    XCTAssertTrue(self.app.navigationBars[@"Devices"].exists);
    [XCUIDevice.sharedDevice pressButton:XCUIDeviceButtonHome];
    [self waitForSignal:@"background"];
    [self.app activate]; [self unlock]; [self selectReachableFixture];
    input = self.app.textViews[@"native-message-input"];
    XCTAssertTrue([input waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(input.value,@"Settings draft");
    [self waitForSignal:@"recovery"];
    [self replace:input with:@"iOS recovery: Привет שלום 👋"];
    [self touchSend:input];
    [self waitForEmpty:input];
    [self capture:@"Actual host after automatic foreground recovery"];
}
- (void)selectReachableFixture {
    [self showList];
    // The fixture's greeting puts the reachable chat in the first row.
    [[self.app coordinateWithNormalizedOffset:
        CGVectorMake(0.5,0.226)] tap];
}
- (void)waitForEmpty:(XCUIElement *)input {
    XCTNSPredicateExpectation *empty = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithFormat:@"value == ''"]
        object:input];
    [self waitForExpectations:@[empty] timeout:15];
}
- (void)touchSend:(XCUIElement *)input {
    [[[input coordinateWithNormalizedOffset:CGVectorMake(1,0.5)]
        coordinateWithOffset:CGVectorMake(36,0)] tap];
}
- (void)replace:(XCUIElement *)input with:(NSString *)text {
    [input tap];
    NSString *old = input.value;
    if (old.length) [input typeText:[@"" stringByPaddingToLength:
        old.length withString:XCUIKeyboardKeyDelete startingAtIndex:0]];
    XCTAssertEqualObjects(input.value,@"");
    [input typeText:text];
}
@end
