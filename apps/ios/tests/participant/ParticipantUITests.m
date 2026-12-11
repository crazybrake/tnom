#import <XCTest/XCTest.h>

@interface ParticipantUITests : XCTestCase
@property XCUIApplication *app;
@end
@implementation ParticipantUITests
- (void)setUp {
    self.continueAfterFailure = NO;
    self.app = [XCUIApplication new];
    BOOL direct = [self.name containsString:@"testDirect"];
    if (direct) {
        self.app.launchArguments = [self.name containsString:@"Pending"]
            ? @[@"--direct", @"--pending"] : @[@"--direct"];
    }
    BOOL group = [self.name containsString:@"testGroup"];
    if (group) {
        self.app.launchArguments = [self.name containsString:@"Leave"]
            ? @[@"--group", @"--can-leave"] : @[@"--group"];
    }
    [self.app launch];
    [self.app.buttons[@"Open Amy"] tap];
    NSString *title = direct || group ? @"Info" : @"Participant";
    XCTAssertTrue([self.app.navigationBars[title]
        waitForExistenceWithTimeout:5]);
}
- (void)capture:(NSString *)name {
    XCTAttachment *image = [XCTAttachment
        attachmentWithScreenshot:self.app.screenshot];
    image.name = name;
    image.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:image];
}
- (void)testGroupCancelledCodeSwipeKeepsInvitation {
    [self.app.cells[@"group-info-52"] tap];
    XCTAssertTrue([self.app.textViews[@"group-invitation-code"]
        waitForExistenceWithTimeout:3]);
    XCUICoordinate *start = [self.app
        coordinateWithNormalizedOffset:CGVectorMake(.01, .5)];
    XCUICoordinate *end = [self.app
        coordinateWithNormalizedOffset:CGVectorMake(.22, .5)];
    [start pressForDuration:.1 thenDragToCoordinate:end
        withVelocity:XCUIGestureVelocitySlow thenHoldForDuration:.5];
    XCTAssertTrue([self.app.navigationBars[@"Invitation"]
        waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.textViews[@"group-invitation-code"].exists);
}
- (void)testGroupNamesUseNativeReturn {
    [self capture:@"Group Info"];
    XCTAssertFalse(self.app.staticTexts[@"Appearance"].exists);
    [self.app.cells[@"group-info-50"] tap];
    XCUIElement *field = self.app.textFields[@"group-info-name"];
    XCTAssertTrue([field waitForExistenceWithTimeout:3]);
    XCTAssertTrue([self.app.keyboards.firstMatch
        waitForExistenceWithTimeout:3]);
    [field typeText:@"New Team\n"];
    XCTAssertTrue([self.app.navigationBars[@"Info"]
        waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.staticTexts[@"New Team"].exists);
    [self.app.cells[@"group-info-51"] tap];
    [self.app.textFields[@"group-info-name"] typeText:@"Local Tony\n"];
    XCTAssertTrue([self.app.navigationBars[@"Info"]
        waitForExistenceWithTimeout:3]);
    XCTAssertFalse(self.app.buttons[@"Send"].exists);
}
- (void)testGroupMemberReturnsToGroup {
    [self.app.cells[@"group-info-56"] tap];
    [self.app.cells[@"group-info-64"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Participant"]
        waitForExistenceWithTimeout:3]);
    [self.app.cells[@"participant-alias"] tap];
    [self.app.textFields[@"participant-alias-input"]
        typeText:@"Local Amy\n"];
    XCTAssertTrue([self.app.navigationBars[@"Participant"]
        waitForExistenceWithTimeout:3]);
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue([self.app.navigationBars[@"Members"]
        waitForExistenceWithTimeout:3]);
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue([self.app.navigationBars[@"Info"]
        waitForExistenceWithTimeout:3]);
}
- (void)testGroupLinkUsesNativeFieldsAndCode {
    [self.app.cells[@"group-info-53"] tap];
    XCUIElement *uses = self.app.textFields[@"group-link-uses"];
    XCTAssertTrue([uses waitForExistenceWithTimeout:3]);
    XCTAssertEqualObjects(uses.value, @"50");
    XCTAssertEqualObjects(
        self.app.textFields[@"group-link-days"].value, @"7");
    [uses typeText:@"10\n"];
    [self.app.textFields[@"group-link-days"] typeText:@"2\n"];
    XCTAssertTrue([self.app.navigationBars[@"Invitation"]
        waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.textViews[@"group-invitation-code"].exists);
    XCTAssertTrue(self.app.navigationBars.buttons[@"Copy"].hittable);
    [self capture:@"Group invitation"];
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue([self.app.navigationBars[@"Info"]
        waitForExistenceWithTimeout:3]);
}
- (void)testGroupInvitationsRequestsAndRights {
    [self.app.cells[@"group-info-57"] tap];
    [self.app.cells[@"group-info-70"] tap];
    XCTAssertTrue([self.app.alerts[@"Revoke invitation?"]
        waitForExistenceWithTimeout:3]);
    [self.app.alerts.buttons[@"Cancel"] tap];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.cells[@"group-info-58"] tap];
    [self.app.cells[@"group-info-71"] tap];
    XCTAssertTrue([self.app.alerts.buttons[@"Approve"]
        waitForExistenceWithTimeout:3]);
    [self.app.alerts.buttons[@"Cancel"] tap];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.cells[@"group-info-59"] tap];
    XCTAssertTrue([self.app.switches[@"Send messages"]
        waitForExistenceWithTimeout:3]);
    [self.app.switches[@"Send messages"] tap];
    XCTAssertEqualObjects(self.app.switches[@"Send messages"].value, @"1");
}
- (void)testGroupLeaveRequiresConfirmation {
    [self.app.tables.firstMatch swipeUp];
    [self.app.cells[@"group-info-55"] tap];
    XCTAssertTrue([self.app.alerts[@"Leave group?"]
        waitForExistenceWithTimeout:3]);
    [self.app.alerts.buttons[@"Cancel"] tap];
    XCTAssertTrue(self.app.navigationBars[@"Info"].exists);
}
- (void)testDirectInfoUsesChatActions {
    XCTAssertFalse(self.app.cells[@"participant-role"].exists);
    XCTAssertTrue(self.app.cells[@"direct-info-server"].exists);
    XCTAssertTrue(self.app.staticTexts[@"Identity changed"].exists);
    [self capture:@"Direct Info"];
    [self.app.cells[@"participant-alias"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Chat name"]
        waitForExistenceWithTimeout:3]);
    XCUIElement *field = self.app.textFields[@"participant-alias-input"];
    XCTAssertTrue([self.app.keyboards.firstMatch
        waitForExistenceWithTimeout:3]);
    [field typeText:@"Local Amy\n"];
    XCTAssertTrue([self.app.navigationBars[@"Info"]
        waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.staticTexts[@"Local Amy"].exists);
    XCTAssertFalse(self.app.buttons[@"Send"].exists);
}
- (void)testDirectDeletionRequiresNativeConfirmation {
    [self.app.cells[@"participant-remove"] tap];
    XCTAssertTrue([self.app.alerts[@"Delete chat?"]
        waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.alerts.buttons[@"Delete"].exists);
    [self.app.alerts.buttons[@"Cancel"] tap];
    XCTAssertTrue(self.app.navigationBars[@"Info"].exists);
}
- (void)testDirectAppearanceStaysNative {
    [self.app.cells[@"direct-info-appearance"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Appearance"]
        waitForExistenceWithTimeout:3]);
    [self.app.cells[@"direct-info-color-102"] tap];
    XCTAssertTrue(self.app.navigationBars[@"Appearance"].exists);
    XCTAssertTrue(self.app.staticTexts[@"Chat circle"].exists);
    [self capture:@"Direct colors"];
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertTrue([self.app.navigationBars[@"Info"]
        waitForExistenceWithTimeout:3]);
}
- (void)testDirectPendingCannotOpenVerification {
    XCUIElement *verify = self.app.cells[@"participant-verify"];
    [verify tap];
    XCTAssertTrue(self.app.navigationBars[@"Info"].exists);
    XCTAssertFalse(self.app.navigationBars[@"Verify identity"].exists);
    XCTAssertTrue(self.app.staticTexts[
        @"Waiting for the other person to connect."].exists);
}
- (void)testDirectVerificationShowsChangedIdentityWarning {
    [self.app.cells[@"participant-verify"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Verify identity"]
        waitForExistenceWithTimeout:3]);
    NSPredicate *warning = [NSPredicate
        predicateWithFormat:@"label BEGINSWITH %@",
        @"The other person's identity changed."];
    XCTAssertTrue([self.app.staticTexts matchingPredicate:warning]
        .firstMatch.exists);
    [self.app.cells[@"participant-match"] tap];
    XCTAssertTrue([self.app.staticTexts[@"Verified"]
        waitForExistenceWithTimeout:3]);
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
