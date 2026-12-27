#import <XCTest/XCTest.h>
#import <TargetConditionals.h>
@interface SettingsUITests : XCTestCase
@property XCUIApplication *app;
@end
@implementation SettingsUITests
- (void)setUp {
    self.continueAfterFailure = NO;
    XCUIDevice.sharedDevice.orientation = UIDeviceOrientationPortrait;
    self.app = [XCUIApplication new];
    if ([self.name containsString:@"Biometric"])
        self.app.launchArguments = @[@"--biometrics",@"--bio-success"];
    if ([self.name containsString:@"Cancelling"])
        self.app.launchArguments = @[@"--slow-link"];
    if ([self.name containsString:@"JoinReturn"])
        self.app.launchArguments = @[@"--empty"];
    if ([self.name containsString:@"OldWords"])
        self.app.launchArguments = @[@"--old-words"];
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
    XCUIElementQuery *servers = [self.app.cells containingPredicate:
        [NSPredicate predicateWithFormat:
            @"identifier BEGINSWITH 'server-'"]];
    [[servers elementBoundByIndex:1] tap];
    XCUIElement *field = self.app.textFields[@"settings-bridge-input"];
    XCTAssertTrue([field waitForExistenceWithTimeout:5]);
    [field tap]; [field typeText:@"obfs4 fixture\n"];
    XCTAssertTrue([self.app.staticTexts[@"Bridge line added"]
        waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(field.value, @"obfs4 ... or webtunnel ...");
}
- (void)openDevices {
    [self.app.buttons[@"fixture-open-settings"] tap];
    [self.app.cells[@"settings-devices"] tap];
}
- (void)capture:(NSString *)name {
    XCTAttachment *image = [XCTAttachment
        attachmentWithScreenshot:XCUIScreen.mainScreen.screenshot];
    image.name = name;
    image.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:image];
}
- (void)testOldWordsAreAskedBeforeALoss {
    [self openDevices];
    XCUIElement *start = self.app.buttons[@"settings-backup-old"];
    XCTAssertTrue([start waitForExistenceWithTimeout:5]);
    [self capture:@"devices"];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.cells[@"settings-backup"] tap];
    XCUIElement *guide = self.app.cells[@"settings-backup-guide"];
    XCTAssertTrue([guide waitForExistenceWithTimeout:5]);
    [self capture:@"backup"];
    [guide tap];
    XCTAssertTrue([self.app.navigationBars[@"What happens now"]
        waitForExistenceWithTimeout:5]);
    [self capture:@"guide"];
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue([start waitForExistenceWithTimeout:5]);
    [start tap];
    XCUIElement *field = self.app.textFields[@"settings-backup-words"];
    XCTAssertTrue([field waitForExistenceWithTimeout:5]);
    [field tap]; [field typeText:@"other words\n"];
    XCTAssertTrue([self.app.staticTexts[@"Wrong word"]
        waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(field.value, @"other words");
    [self capture:@"old-words"];
    [self.app.buttons[@"settings-backup-lost"] tap];
    XCUIElement *lose = self.app.alerts.buttons[@"Make a new key"];
    XCTAssertTrue([lose waitForExistenceWithTimeout:5]);
    XCTAssertTrue(self.app.alerts.staticTexts[
        @"Three chats are lost"].exists);
    [self capture:@"loss"];
    [lose tap];
    XCTAssertTrue([self.app.navigationBars[@"Recovery key"]
        waitForExistenceWithTimeout:5]);
    XCTAssertTrue(self.app.staticTexts[@"Write the words down"].exists);
    [self capture:@"new-words"];
}
- (void)testPasswordRetryShowsTheQRWithoutScrolling {
    [self openDevices];
    [self.app.cells[@"settings-add-device"] tap];
    XCUIElement *password = self.app.secureTextFields[
        @"settings-device-password"];
    XCTAssertTrue([password waitForExistenceWithTimeout:5]);
    [password tap];
    [password typeText:@"0"];
    [password typeText:@"\n"];
    XCTAssertTrue([self.app.staticTexts[@"Wrong password"]
        waitForExistenceWithTimeout:5]);
    [password tap]; [password typeText:@"12345678"];
    [password typeText:@"\n"];
    XCUIElement *qr = self.app.images[@"settings-link-qr"];
    XCTAssertTrue([qr waitForExistenceWithTimeout:5]);
    XCTAssertTrue(CGRectContainsRect(self.app.windows.firstMatch.frame,
        qr.frame));
    XCTAssertTrue(self.app.navigationBars[@"Device link"].exists);
}
- (void)testBiometricSuccessShowsTheQRWithoutScrolling {
    [self openDevices];
    [self.app.cells[@"settings-add-device"] tap];
    XCUIElement *qr = self.app.images[@"settings-link-qr"];
    XCTAssertTrue([qr waitForExistenceWithTimeout:5]);
    XCTAssertTrue(CGRectContainsRect(self.app.windows.firstMatch.frame,
        qr.frame));
}
- (void)testCancellingAuthorizationIgnoresTheDelayedResult {
    [self openDevices];
    [self.app.cells[@"settings-add-device"] tap];
    XCUIElement *password = self.app.secureTextFields[
        @"settings-device-password"];
    XCTAssertTrue([password waitForExistenceWithTimeout:5]);
    [password tap]; [password typeText:@"12345678\n"];
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertFalse([self.app.images[@"settings-link-qr"]
        waitForExistenceWithTimeout:2]);
    XCTAssertTrue(self.app.navigationBars[@"Devices"].exists);
}
- (void)testJoinReturnKeepsTheNameOnValidationFailure {
    [self openDevices];
    [self.app.cells[@"settings-join-device"] tap];
    XCUIElement *code = self.app.secureTextFields[@"settings-join-code"];
    XCUIElement *name = self.app.textFields[@"settings-join-name"];
    XCTAssertTrue([code waitForExistenceWithTimeout:5]);
    [code tap]; [code typeText:@"invalid"];
    [name tap]; [name typeText:@"Work phone\n"];
    XCTAssertTrue([self.app.staticTexts[@"This is not a link code"]
        waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(name.value,@"Work phone");
}
- (void)openLargeLandscapeLink {
    [self.app terminate];
    self.app.launchArguments = @[@"--biometrics",@"--bio-success",
        @"-UIPreferredContentSizeCategoryName",
        @"UICTContentSizeCategoryAccessibilityXXXL"];
    [self.app launch];
    XCUIDevice.sharedDevice.orientation = UIDeviceOrientationLandscapeRight;
    [self openDevices];
    [self.app.cells[@"settings-add-device"] tap];
    XCUIElement *qr = self.app.images[@"settings-link-qr"];
    XCTAssertTrue([qr waitForExistenceWithTimeout:5]);
    CGRect window = self.app.windows.firstMatch.frame;
    XCTAssertTrue(CGRectContainsRect(window,qr.frame));
}
- (void)testLargeTextLandscapeQRVisible {
    [self openLargeLandscapeLink];
}
- (void)testLargeTextLandscapeQRAndSwipeBack {
#if TARGET_OS_SIMULATOR
    if (@available(iOS 18.0, *)) {} else {
        XCTSkip(@"iOS 17 Simulator edge injection also fails in plain "
            @"UIKit navigation; a manual swipe check remains pending");
    }
#endif
    [self openLargeLandscapeLink];
    XCUICoordinate *edge = [self.app coordinateWithNormalizedOffset:
        CGVectorMake(0.01,0.5)];
    [edge pressForDuration:0.1 thenDragToCoordinate:
        [self.app coordinateWithNormalizedOffset:CGVectorMake(0.9,0.5)]];
    XCTAssertTrue([self.app.navigationBars[@"Devices"]
        waitForExistenceWithTimeout:5]);
}
- (void)testJoinKeyboardTabOrderAndReturn {
    [self.app terminate]; self.app.launchArguments = @[@"--empty"];
    [self.app launch]; [self openDevices];
    [self.app.cells[@"settings-join-device"] tap];
    XCUIElement *code = self.app.secureTextFields[@"settings-join-code"];
    XCUIElement *name = self.app.textFields[@"settings-join-name"];
    [code tap];
    [self.app typeKey:XCUIKeyboardKeyTab modifierFlags:0];
    [self.app typeText:@"Phone"];
    XCTAssertEqualObjects(name.value,@"Phone");
    [self.app typeKey:XCUIKeyboardKeyTab
        modifierFlags:XCUIKeyModifierShift];
    [self.app typeText:@"123\n"];
    XCTAssertTrue([self.app.staticTexts[@"This is not a link code"]
        waitForExistenceWithTimeout:5]);
    XCTAssertEqualObjects(name.value,@"Phone");
}
@end
