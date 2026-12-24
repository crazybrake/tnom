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
- (void)testActualHostPullRevealsSearchWithoutKeyboard {
    [self unlock]; [self showList];
    [self checkSearchRevealAndActivation];
}
- (void)testActualHostSearchAccessibilityLayout {
    [self unlock]; [self showList];
    [self waitForSignal:@"layout"];
    [self checkSearchRevealAndActivation];
}
- (void)checkSearchRevealAndActivation {
    XCUIElement *menu = self.app.buttons[@"header-menu-list"];
    XCUIElement *reveal = self.app.buttons[@"reveal-chat-list-search"];
    XCTAssertFalse(reveal.exists);
    XCUICoordinate *start = [self.app coordinateWithNormalizedOffset:
        CGVectorMake(.5, .38)];
    XCUICoordinate *end = [self.app coordinateWithNormalizedOffset:
        CGVectorMake(.5, .58)];
    [start pressForDuration:.1 thenDragToCoordinate:end];
    XCTAssertTrue([reveal waitForExistenceWithTimeout:5]);
    XCTAssertTrue(menu.exists);
    XCTAssertFalse(self.app.keyboards.firstMatch.exists);
    XCTAssertFalse(self.app.searchFields.firstMatch.exists);
    [self capture:@"Actual host revealed search without keyboard"];
    CGRect header = menu.frame;
    XCUICoordinate *row = [reveal coordinateWithNormalizedOffset:
        CGVectorMake(.5, .5)];
    [row pressForDuration:.1 thenDragToCoordinate:
        [row coordinateWithOffset:CGVectorMake(0, -140)]];
    XCTNSPredicateExpectation *hidden = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithFormat:@"exists == NO"]
        object:reveal];
    [self waitForExpectations:@[hidden] timeout:5];
    XCTAssertTrue(CGRectEqualToRect(menu.frame, header));
    XCTAssertFalse(self.app.keyboards.firstMatch.exists);
    [start pressForDuration:.1 thenDragToCoordinate:end];
    XCTAssertTrue([reveal waitForExistenceWithTimeout:5]);
    [reveal tap];
    XCUIElement *search = self.app.searchFields.firstMatch;
    XCTAssertTrue([search waitForExistenceWithTimeout:5]);
    XCTAssertTrue(self.app.keyboards.firstMatch.exists);
    XCTAssertFalse(menu.exists);
    [self capture:@"Actual host active search in header"];
    [search typeText:@"peer"];
    [self.app.buttons[@"close-list-search"] tap];
    XCTAssertTrue([menu waitForExistenceWithTimeout:5]);
    XCTAssertFalse(reveal.exists);
    XCTAssertFalse(self.app.keyboards.firstMatch.exists);
    [[[self.app coordinateWithNormalizedOffset:CGVectorMake(0, 0)]
        coordinateWithOffset:CGVectorMake(30,
            CGRectGetMidY(menu.frame))] tap];
    XCTAssertTrue([reveal waitForExistenceWithTimeout:5]);
    XCTAssertTrue(menu.exists);
    XCTAssertFalse(self.app.keyboards.firstMatch.exists);
}
- (void)testActualHostNativeSendRoundTrip {
    [self unlock]; [self selectReachableFixture];
    XCUIElement *input = self.app.textViews[@"native-message-input"];
    XCTAssertTrue([input waitForExistenceWithTimeout:5]);
    [self replace:input with:@"iOS probe: Привет שלום 👋"];
    [self touchSend:input];
    [self waitForEmpty:input];
    XCTAssertTrue(self.app.keyboards.firstMatch.exists);
    [self capture:@"Actual host native Send after submission"];
}
- (void)openNameResetFixture {
    [self unlock]; [self showList];
    XCUICoordinate *start = [self.app coordinateWithNormalizedOffset:
        CGVectorMake(.5, .38)];
    [start pressForDuration:.1 thenDragToCoordinate:
        [self.app coordinateWithNormalizedOffset:CGVectorMake(.5,.58)]];
    XCUIElement *reveal = self.app.buttons[@"reveal-chat-list-search"];
    XCTAssertTrue([reveal waitForExistenceWithTimeout:5]);
    [reveal tap];
    [self.app.searchFields.firstMatch typeText:@"Name reset fixture"];
    [self capture:@"Group search results"];
    [[self.app coordinateWithNormalizedOffset:
        CGVectorMake(.5,.4)] tap];
    XCUIElement *menu = self.app.buttons[@"header-menu-chat"];
    XCTAssertTrue([menu waitForExistenceWithTimeout:5]);
    [menu tap]; [self.app.buttons[@"Info"] tap];
    XCUIElement *row = self.app.cells[@"group-info-51"];
    XCTAssertTrue([row waitForExistenceWithTimeout:5]);
}
- (void)testActualHostGroupNameResetPersists {
    [self openNameResetFixture];
    XCUIElement *row = self.app.cells[@"group-info-51"];
    [row tap];
    XCUIElement *field = self.app.textFields[@"group-info-name"];
    XCTAssertTrue([field waitForExistenceWithTimeout:5]);
    if (![field.value isEqual:@"Fixture name"]) {
        [field typeText:@"Fixture name\n"];
        XCTAssertTrue([row waitForExistenceWithTimeout:5]);
        [row tap];
        XCTAssertTrue([field waitForExistenceWithTimeout:5]);
    }
    XCTAssertEqualObjects(field.value, @"Fixture name");
    [self.app.navigationBars.buttons[@"Save"] tap];
    XCTAssertTrue([row waitForExistenceWithTimeout:5]);
    [row tap];
    XCTAssertTrue([field waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(field.value, @"Fixture name");
    [field typeText:[@"" stringByPaddingToLength:12
        withString:XCUIKeyboardKeyDelete startingAtIndex:0]];
    XCTAssertEqualObjects(field.value, @"group-info-name");
    [self.app.navigationBars.buttons[@"Save"] tap];
    XCTAssertTrue([row waitForExistenceWithTimeout:5]);
    [self capture:@"Actual group Info after clearing own name"];
    [row tap];
    XCTAssertTrue([field waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(field.value, @"group-info-name");
    [self capture:@"Actual group name reopened after reset"];
    [field typeText:@"Reset probe\n"];
    XCTAssertTrue([row waitForExistenceWithTimeout:5]);
    [row tap];
    XCTAssertTrue([field waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(field.value, @"Reset probe");
    [field.buttons[@"Clear text"] tap];
    XCTAssertEqualObjects(field.value, @"group-info-name");
    [self.app.navigationBars.buttons[@"Save"] tap];
    XCTAssertTrue([row waitForExistenceWithTimeout:5]);
    [self.app terminate]; [self.app launch];
    [self openNameResetFixture];
    XCTAssertFalse(row.staticTexts[@"Fixture name"].exists);
    XCTAssertFalse(row.staticTexts[@"Reset probe"].exists);
    [self capture:@"Actual group name remains reset after restart"];
}
- (void)testActualHostNativeSendLayout {
    [self unlock]; [self selectReachableFixture];
    [self checkNativeSendLayout];
}
- (void)testActualHostNativeSendAccessibilityLayout {
    [self unlock]; [self selectReachableFixture];
    // The driver changes system text size after the legacy login screen.
    [self waitForSignal:@"layout"];
    [self checkNativeSendLayout];
}
- (void)checkNativeSendLayout {
    XCUIElement *input = self.app.textViews[@"native-message-input"];
    XCTAssertTrue([input waitForExistenceWithTimeout:5]);
    [self replace:input with:@"Send layout"];
    XCUIElement *send = self.app.buttons[@"native-message-send"];
    XCTAssertTrue([send waitForExistenceWithTimeout:5]);
    XCTAssertTrue(send.hittable);
    XCTAssertGreaterThanOrEqual(send.frame.size.width, 44);
    XCTAssertGreaterThanOrEqual(send.frame.size.height, 44);
    XCTAssertGreaterThanOrEqual(CGRectGetMinX(send.frame),
        CGRectGetMaxX(input.frame));
    XCTAssertLessThanOrEqual(CGRectGetMaxX(send.frame),
        CGRectGetMaxX(self.app.frame));
    [self capture:@"Actual host native Send portrait layout"];
    [self replace:input with:@""];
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
    XCUIElement *send = self.app.buttons[@"native-message-send"];
    XCTAssertTrue([send waitForExistenceWithTimeout:5]);
    XCTAssertTrue(send.hittable);
    [send tap];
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
