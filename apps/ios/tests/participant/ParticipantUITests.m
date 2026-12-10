#import <XCTest/XCTest.h>

@interface ParticipantUITests : XCTestCase
@property XCUIApplication *app;
@end
@implementation ParticipantUITests
- (void)setUp {
    self.continueAfterFailure = NO;
    self.app = [XCUIApplication new];
    [self.app launch];
    [self.app.buttons[@"Open Amy"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Participant"]
        waitForExistenceWithTimeout:5]);
}
- (void)capture:(NSString *)name {
    XCTAttachment *image = [XCTAttachment
        attachmentWithScreenshot:self.app.screenshot];
    image.name = name;
    image.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:image];
}
- (void)testProfileHeaderDoesNotOverlapAvatar {
    XCUIElement *header = [self.app.cells elementBoundByIndex:0];
    XCUIElement *avatar = header.images.firstMatch;
    XCUIElement *name = header.staticTexts[@"Amy"];
    XCTAssertTrue(avatar.exists);
    XCTAssertTrue(name.exists);
    XCTAssertGreaterThanOrEqual(CGRectGetMinX(name.frame),
        CGRectGetMaxX(avatar.frame));
}
- (void)testAliasUsesNativeFieldAndReturn {
    [self capture:@"Profile"];
    [self.app.cells[@"participant-alias"] tap];
    XCUIElement *field = self.app.textFields[@"participant-alias-input"];
    XCTAssertTrue([field waitForExistenceWithTimeout:3]);
    XCTAssertTrue([self.app.keyboards.firstMatch
        waitForExistenceWithTimeout:3]);
    [self capture:@"Alias keyboard"];
    [field typeText:@"Local Amy\n"];
    XCTAssertTrue([self.app.navigationBars[@"Participant"]
        waitForExistenceWithTimeout:3]);
    XCTAssertTrue([self.app.staticTexts[@"Local Amy"] exists]);
    XCUIElement *header = [self.app.cells elementBoundByIndex:0];
    XCTAssertTrue(header.staticTexts[@"Amy\nrabbit"].exists);
    XCTAssertFalse(self.app.buttons[@"Send"].exists);
}
- (void)testVerificationAndBackKeepParticipant {
    [self.app.cells[@"participant-verify"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Verify identity"]
        waitForExistenceWithTimeout:3]);
    [self.app.buttons[@"Words"] tap];
    XCTAssertTrue(self.app.staticTexts[@"apple blue"].exists);
    [self capture:@"Verification words"];
    [self.app.cells[@"participant-match"] tap];
    XCTAssertTrue([self.app.staticTexts[@"Verified"]
        waitForExistenceWithTimeout:3]);
}
- (void)testKeyboardEscapeReturnsFromAliasAndProfile {
    [self.app.cells[@"participant-alias"] tap];
    XCTAssertTrue([self.app.textFields[@"participant-alias-input"]
        waitForExistenceWithTimeout:3]);
    XCTSkipIf(self.app.keyboards.firstMatch.exists,
        @"Hardware Escape requires a hardware-keyboard test session");
    [self.app typeKey:XCUIKeyboardKeyEscape modifierFlags:0];
    XCTAssertTrue([self.app.navigationBars[@"Participant"]
        waitForExistenceWithTimeout:3]);
    [self.app typeKey:XCUIKeyboardKeyEscape modifierFlags:0];
    XCTAssertTrue([self.app.buttons[@"Open Amy"]
        waitForExistenceWithTimeout:3]);
    XCTAssertFalse(self.app.navigationBars[@"Participant"].exists);
}
- (void)testRemoveRequiresConfirmation {
    [self.app.cells[@"participant-remove"] tap];
    XCTAssertTrue([self.app.alerts.firstMatch
        waitForExistenceWithTimeout:3]);
    [self.app.alerts.buttons[@"Cancel"] tap];
    XCTAssertTrue(self.app.navigationBars[@"Participant"].exists);
}
- (void)testOwnershipTransferRequiresConfirmation {
    [self.app.cells[@"participant-role"] tap];
    [self.app.staticTexts[@"Make Owner"] tap];
    XCTAssertTrue([self.app.alerts[@"Transfer ownership?"]
        waitForExistenceWithTimeout:3]);
    [self.app.alerts.buttons[@"Cancel"] tap];
    XCTAssertTrue(self.app.navigationBars[@"Role"].exists);
}
- (void)testLandscapeAliasStaysReachable {
    [self.app terminate];
    self.app.launchArguments = @[@"--landscape"];
    [self.app launch];
    [self.app.buttons[@"Open Amy"] tap];
    [self expectationForPredicate:[NSPredicate predicateWithBlock:
        ^BOOL(id object, NSDictionary *bindings) {
            return self.app.frame.size.width > self.app.frame.size.height;
        }] evaluatedWithObject:self.app handler:nil];
    [self waitForExpectationsWithTimeout:5 handler:nil];
    [self.app.cells[@"participant-alias"] tap];
    XCUIElement *field = self.app.textFields[@"participant-alias-input"];
    XCTAssertTrue([field waitForExistenceWithTimeout:3]);
    XCTAssertTrue(field.hittable);
    XCTAssertTrue(self.app.navigationBars.buttons[@"Save"].hittable);
    [self capture:@"Landscape alias"];
    XCTAssertGreaterThan(self.app.frame.size.width,
        self.app.frame.size.height);
    XCUIDevice.sharedDevice.orientation = UIDeviceOrientationPortrait;
}
- (void)testLargeTextProfileAndAlias {
    [self.app terminate];
    self.app.launchArguments = @[@"-UIPreferredContentSizeCategoryName",
        @"UICTContentSizeCategoryAccessibilityXXXL"];
    [self.app launch];
    [self.app.buttons[@"Open Amy"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Participant"]
        waitForExistenceWithTimeout:3]);
    [self capture:@"Large text profile"];
    [self.app.cells[@"participant-alias"] tap];
    XCUIElement *field = self.app.textFields[@"participant-alias-input"];
    XCTAssertTrue(field.hittable);
    XCTAssertTrue(self.app.navigationBars.buttons[@"Save"].hittable);
    [self capture:@"Large text alias"];
}
- (void)testSwipeBackReturnsToChat {
    XCUICoordinate *start = [self.app
        coordinateWithNormalizedOffset:CGVectorMake(.01, .5)];
    XCUICoordinate *end = [self.app
        coordinateWithNormalizedOffset:CGVectorMake(.85, .5)];
    [start pressForDuration:0.05 thenDragToCoordinate:end];
    XCTAssertTrue([self.app.buttons[@"Open Amy"]
        waitForExistenceWithTimeout:3]);
    XCTAssertFalse(self.app.navigationBars[@"Participant"].exists);
}
@end
