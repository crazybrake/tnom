#import <XCTest/XCTest.h>

static NSString *ServerElement(NSString *prefix, unsigned char value) {
    NSMutableString *key = [NSMutableString new];
    for (int i = 0; i < 32; ++i) [key appendFormat:@"%02x", value];
    return [NSString stringWithFormat:@"%@-%@", prefix, key];
}

@interface ParticipantUITests : XCTestCase
@property XCUIApplication *app;
@end
@implementation ParticipantUITests
- (void)setUp {
    self.continueAfterFailure = NO;
    XCUIDevice.sharedDevice.orientation = UIDeviceOrientationPortrait;
    self.app = [XCUIApplication new];
    BOOL creation = [self.name containsString:@"testCreation"];
    if (creation) self.app.launchArguments = [self.name containsString:@"AliasFailure"] ? @[@"--creation", @"--alias-fails"] : @[@"--creation"];
    if (creation && [self.name containsString:@"Offline"]) self.app.launchArguments = @[@"--creation", @"--offline"];
    if (creation && [self.name containsString:@"Landscape"]) self.app.launchArguments = @[@"--creation", @"--landscape"];
    if (creation && [self.name containsString:@"UnavailableLast"]) self.app.launchArguments = @[@"--creation", @"--unavailable-last"];
    BOOL invitation = [self.name containsString:@"testInvitation"];
    if (invitation) {
        NSMutableArray *arguments =
            [NSMutableArray arrayWithObject:@"--invitation"];
        if ([self.name containsString:@"Failure"])
            [arguments addObject:@"--invite-fails"];
        if ([self.name containsString:@"OneServer"])
            [arguments addObject:@"--invite-one"];
        if ([self.name containsString:@"ZeroServer"])
            [arguments addObject:@"--invite-zero"];
        if ([self.name containsString:@"Pending"])
            [arguments addObject:@"--invite-slow"];
        if ([self.name containsString:@"Landscape"])
            [arguments addObject:@"--landscape"];
        self.app.launchArguments = arguments;
    }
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
    if ([self.name containsString:@"Unproved"])
        self.app.launchArguments = @[@"--unproved"];
    [self.app launch];
    [self.app.buttons[@"Open Amy"] tap];
    NSString *title =
        invitation
            ? @"Invite someone"
            : (creation ? @"Create group"
                        : (direct || group ? @"Info" : @"Participant"));
    XCTAssertTrue([self.app.navigationBars[title]
        waitForExistenceWithTimeout:5]);
}
- (void)capture:(NSString *)name {
    XCTAttachment *image = [XCTAttachment
        attachmentWithScreenshot:XCUIScreen.mainScreen.screenshot];
    image.name = name;
    image.lifetime = XCTAttachmentLifetimeKeepAlways;
    [self addAttachment:image];
}
- (void)chooseInvitationServer:(unsigned char)number {
    [self.app.cells[@"invite-server-choice"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Choose server"]
        waitForExistenceWithTimeout:3]);
    [self.app.cells[ServerElement(@"invite-server-row", number)] tap];
    XCTAssertTrue([self.app.navigationBars[@"Invite someone"]
        waitForExistenceWithTimeout:3]);
}
- (void)nameInvitation {
    XCUIElement *field = self.app.textFields[@"invite-name-input"];
    [field tap];
    [field typeText:@"Friend"];
}
- (void)testInvitationUsesNativeNavigation {
    [self nameInvitation];
    [self chooseInvitationServer:1];
    [self.app.buttons[@"invite-primary"] tap];
    XCTAssertTrue([self.app.staticTexts[@"group-invitation-code"]
        waitForExistenceWithTimeout:5]);
    XCTAssertTrue(self.app.buttons[@"invite-share"].exists);
    [self.app.buttons[@"Copy"] tap];
    [self.app.navigationBars[@"Invitation"].buttons.firstMatch tap];
    [self.app.navigationBars[@"Invite someone"].buttons.firstMatch tap];
    XCUIElement *inspect = self.app.buttons[@"Inspect clipboard"];
    [inspect tap];
    XCTAssertEqualObjects(inspect.value,
                          @"tnom:abcdefghijkl0123456789mnopqrstuvwx");
}
- (void)testInvitationServerChoiceIsVisible {
    [self nameInvitation];
    XCTAssertFalse(self.app.buttons[@"invite-primary"].enabled);
    [self chooseInvitationServer:2];
    XCTAssertEqualObjects(
        self.app.staticTexts[@"invite-server-name"].label,
        @"Second server");
    [self.app.cells[@"invite-server-choice"] tap];
    XCTAssertTrue(
        self.app.cells[ServerElement(@"invite-server-row", 2)].selected);
    [self.app.navigationBars[@"Choose server"].buttons.firstMatch tap];
    [self.app.cells[@"invite-kind-access"] tap];
    XCTAssertFalse(self.app.buttons[@"invite-primary"].enabled);
    XCTAssertTrue(self.app.staticTexts[@"No invitations left"].exists);
    [self.app.cells[@"invite-kind-private"] tap];
    XCTAssertTrue(self.app.buttons[@"invite-primary"].enabled);
}
- (void)testInvitationFailureRetainsFields {
    [self nameInvitation];
    [self chooseInvitationServer:1];
    [self.app.textFields[@"invite-name-input"] tap];
    XCTAssertTrue([self.app.keyboards.firstMatch
        waitForExistenceWithTimeout:3]);
    [self.app.buttons[@"invite-primary"] tap];
    XCTAssertTrue(
        [self.app.staticTexts[@"Could not create invitation; try again."]
            waitForExistenceWithTimeout:5]);
    XCUIElement *failure = self.app.staticTexts[
        @"Could not create invitation; try again."];
    XCTAssertTrue(failure.hittable);
    [self.app.textFields[@"invite-name-input"] tap];
    XCTAssertTrue([self.app.keyboards.firstMatch
        waitForExistenceWithTimeout:3]);
    XCTAssertLessThan(CGRectGetMaxY(failure.frame),
                      CGRectGetMinY(self.app.keyboards.firstMatch.frame));
    XCTAssertEqualObjects(self.app.textFields[@"invite-name-input"].value,
                          @"Friend");
    XCTAssertEqualObjects(
        self.app.staticTexts[@"invite-server-name"].label,
        @"First server");
    [self.app.buttons[@"invite-primary"] tap];
    XCTAssertTrue([self.app.staticTexts[@"group-invitation-code"]
        waitForExistenceWithTimeout:5]);
}
- (void)testInvitationKeyboardTabOrder {
    [self nameInvitation];
    XCTAssertTrue(self.app.keyboards.firstMatch.exists);
    [self.app typeKey:XCUIKeyboardKeyTab modifierFlags:0];
    [self.app typeText:@"Hello"];
    XCTAssertEqualObjects(self.app.textFields[@"invite-note-input"].value,
                          @"Hello");
    [self.app typeKey:XCUIKeyboardKeyTab
        modifierFlags:XCUIKeyModifierShift];
    [self.app typeText:@"!"];
    XCTAssertEqualObjects(self.app.textFields[@"invite-name-input"].value,
                          @"Friend!");
}
- (void)testInvitationKeyboardAndEscape {
    [self nameInvitation];
    XCTSkipIf(
        self.app.keyboards.firstMatch.exists,
        @"Hardware Escape requires a hardware-keyboard test session");
    [self.app typeKey:XCUIKeyboardKeyEscape modifierFlags:0];
    XCTAssertTrue(
        [self.app.buttons[@"Open Amy"] waitForExistenceWithTimeout:3]);
}
- (void)testInvitationServerIdentityLandscapeWithKeyboard {
    NSPredicate *wide = [NSPredicate predicateWithBlock:^BOOL(id object, NSDictionary *bindings) {
        return self.app.frame.size.width > self.app.frame.size.height;
    }];
    XCTWaiterResult rotated = [XCTWaiter waitForExpectations:@[
        [[XCTNSPredicateExpectation alloc] initWithPredicate:wide object:self.app]] timeout:5];
    XCTAssertEqual(rotated, XCTWaiterResultCompleted);

    [self chooseInvitationServer:2];
    [self nameInvitation];
    XCUIElement *address = self.app.staticTexts[@"invite-server-address"];
    XCTAssertTrue(address.hittable);
    XCTAssertLessThanOrEqual(
        CGRectGetMaxY(address.frame),
        CGRectGetMinY(self.app.keyboards.firstMatch.frame));
    [self capture:@"invite-server-landscape-keyboard"];
}
- (void)testInvitationReturnCreatesTheInvitation {
    [self chooseInvitationServer:1];
    XCUIElement *field = self.app.textFields[@"invite-name-input"];
    [field tap];
    [field typeText:@"Friend\n"];
    XCTAssertTrue([self.app.staticTexts[@"group-invitation-code"]
        waitForExistenceWithTimeout:5]);
    XCUIElement *code = self.app.staticTexts[@"group-invitation-code"];
    XCUIElement *qr = self.app.images[@"group-invitation-qr"];
    XCTAssertTrue([qr waitForExistenceWithTimeout:3]);
    XCTAssertTrue(code.hittable);
    XCTAssertLessThanOrEqual(CGRectGetMaxY(code.frame),
                             CGRectGetMinY(qr.frame));
    XCTAssertEqualWithAccuracy(qr.frame.size.width,
                               qr.frame.size.height, 1);
    XCTAssertGreaterThanOrEqual(qr.frame.size.width,
                                self.app.frame.size.width - 40);
    XCTAssertEqual(self.app.cells.count, 0);

}
- (void)testInvitationResultLandscape {
    NSPredicate *wide = [NSPredicate predicateWithBlock:
        ^BOOL(id object, NSDictionary *bindings) {
            return self.app.frame.size.width > self.app.frame.size.height;
        }];
    XCTAssertEqual([XCTWaiter waitForExpectations:@[
        [[XCTNSPredicateExpectation alloc] initWithPredicate:wide
                                                   object:self.app]]
        timeout:5], XCTWaiterResultCompleted);
    [self chooseInvitationServer:1];
    [self nameInvitation];
    [self.app.buttons[@"invite-primary"] tap];
    XCUIElement *qr = self.app.images[@"group-invitation-qr"];
    XCTAssertTrue([qr waitForExistenceWithTimeout:5]);
    XCTAssertEqualWithAccuracy(qr.frame.size.width,
                               qr.frame.size.height, 1);
    XCTAssertTrue(qr.hittable);
    XCTAssertLessThanOrEqual(CGRectGetMaxY(qr.frame),
                             CGRectGetMaxY(self.app.frame));
    [self capture:@"invite-result-landscape"];
}
- (void)testInvitationShareUsesSystemSheet {
    [self nameInvitation];
    [self chooseInvitationServer:1];
    [self.app.buttons[@"invite-primary"] tap];
    XCTAssertTrue([self.app.staticTexts[@"group-invitation-code"]
        waitForExistenceWithTimeout:5]);
    [self.app.buttons[@"invite-share"] tap];
    XCTAssertTrue([self.app.otherElements[@"ActivityListView"]
        waitForExistenceWithTimeout:3]);
}
- (void)testInvitationLargeTextKeepsServerAndInput {
    [self.app terminate];
    self.app.launchArguments = @[
        @"--invitation", @"--invite-one",
        @"-UIPreferredContentSizeCategoryName",
        @"UICTContentSizeCategoryAccessibilityXXXL"
    ];
    [self.app launch];
    [self.app.buttons[@"Open Amy"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Invite someone"]
        waitForExistenceWithTimeout:3]);
    [self nameInvitation];
    XCTAssertTrue(self.app.staticTexts[@"invite-server-address"].hittable);
    XCTAssertTrue(self.app.buttons[@"invite-primary"].hittable);
    [self.app typeKey:XCUIKeyboardKeyTab modifierFlags:0];
    [self.app typeText:@"Hello"];
    XCUIElement *note = self.app.textFields[@"invite-note-input"];
    XCTAssertEqualObjects(note.value, @"Hello");
    XCTAssertTrue(note.hittable);
    XCTAssertLessThanOrEqual(CGRectGetMaxY(note.frame),
        CGRectGetMinY(self.app.keyboards.firstMatch.frame) + 1);
}
- (void)testInvitationNoteStopsAtItsLimit {
    [self nameInvitation];
    [self chooseInvitationServer:1];
    XCUIElement *note = self.app.textFields[@"invite-note-input"];
    NSString *full = @"0123456789012345678901234567890123456789"
                     @"012345678901234567890123";
    [note tap];
    [note typeText:[full stringByAppendingString:@"45"]];
    XCTAssertEqualObjects(note.value, full);
    XCTAssertTrue(self.app.buttons[@"invite-primary"].enabled);
}
- (void)testInvitationOneServerIsSelected {
    XCTAssertEqualObjects(
        self.app.staticTexts[@"invite-server-name"].label,
        @"First server");
    [self nameInvitation];
    XCTAssertTrue(self.app.buttons[@"invite-primary"].enabled);
}
- (void)testInvitationZeroServerExplainsDisabledCreate {
    [self nameInvitation];
    XCTAssertFalse(self.app.buttons[@"invite-primary"].enabled);
    [self.app.tables.firstMatch swipeUp];
    XCTAssertTrue(
        self.app
            .staticTexts
                [@"Add server access before creating an invitation."]
            .exists);
}
- (void)testInvitationPendingPreventsDuplicateAndBackDiscardsOutput {
    [self nameInvitation];
    [self chooseInvitationServer:1];
    [self.app.buttons[@"invite-primary"] tap];
    XCTAssertFalse(self.app.buttons[@"invite-primary"].enabled);
    [self.app.navigationBars[@"Invite someone"].buttons.firstMatch tap];
    XCTAssertTrue(
        [self.app.buttons[@"Open Amy"] waitForExistenceWithTimeout:3]);
    [self.app.buttons[@"Open Amy"] tap];
    XCTAssertTrue([self.app.textFields[@"invite-name-input"]
        waitForExistenceWithTimeout:3]);
    NSPredicate *ready = [NSPredicate
        predicateWithFormat:@"label == %@", @"Create invitation"];
    [self expectationForPredicate:ready
              evaluatedWithObject:self.app.buttons[@"invite-primary"]
                          handler:nil];
    [self waitForExpectationsWithTimeout:5 handler:nil];
    XCTAssertFalse(self.app.textViews[@"group-invitation-code"].exists);
}
- (void)testCreationSelectAliasCreateAndShare {
    XCUIElement *field = self.app.textFields[@"group-name-input"];
    XCTAssertTrue([self.app.keyboards.firstMatch
        waitForExistenceWithTimeout:3]);
    [field typeText:@"Test group"];
    XCTAssertFalse(self.app.buttons[@"group-creation-primary"].enabled);
    [self.app.cells[@"group-server-choice"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Choose server"] waitForExistenceWithTimeout:3]);
    XCTAssertFalse(self.app.keyboards.firstMatch.exists);
    [self.app.buttons[ServerElement(@"server-alias", 2)] tap];
    XCUIElement *alias = self.app.textFields[@"server-alias-input"];
    XCTAssertTrue([alias waitForExistenceWithTimeout:3]);
    [alias typeText:@"Friends\n"];
    XCTAssertTrue([self.app.navigationBars[@"Choose server"] waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.staticTexts[@"Friends"].exists);
    [self.app.cells[ServerElement(@"creation-server", 2)] tap];
    XCTAssertTrue([self.app.navigationBars[@"Create group"] waitForExistenceWithTimeout:3]);
    XCTAssertEqualObjects(field.value, @"Test group");
    XCTAssertTrue([self.app.keyboards.firstMatch
        waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.staticTexts[@"Friends"].exists);
    XCTAssertTrue(self.app.buttons[@"group-creation-primary"].enabled);
    [self capture:@"Create group with chosen alias"];
    [self.app.buttons[@"group-creation-primary"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Invite participants"] waitForExistenceWithTimeout:3]);
    [self.app.cells[@"creation-invite-one"] tap];
    XCTAssertTrue([self.app.cells[@"creation-invitation-summary"] waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.staticTexts[@"tnom:abcdefghijkl...mnopqrstuvwx"].exists);
    [self.app.tables.firstMatch swipeUp];
    [self.app.cells[@"creation-invite-copy"] tap];
    [self.app.cells[@"creation-invite-share"] tap];
    XCTAssertTrue([self.app.otherElements[@"ActivityListView"] waitForExistenceWithTimeout:3]);
    [self capture:@"Invitation sharing"];
    XCUIDevice.sharedDevice.orientation = UIDeviceOrientationPortrait;
}
- (void)checkServerIdentityWithKeyboard {
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.buttons[ServerElement(@"server-alias", 2)] tap];
    XCTAssertTrue([self.app.navigationBars[@"Server"] waitForExistenceWithTimeout:3]);
    XCUIElement *address = self.app.staticTexts[@"server-editor-address"];
    XCTAssertTrue([address waitForExistenceWithTimeout:3]);
    XCTAssertEqualObjects(address.label, @"abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcd.onion:443");
    XCUIElement *field = self.app.textFields[@"server-alias-input"];
    [field typeText:@"Friends"];
    XCTAssertTrue(address.hittable);
    XCTAssertTrue(self.app.staticTexts[@"server-editor-name"].hittable);
    XCTAssertTrue(field.hittable);
    XCTAssertTrue(self.app.buttons[@"group-creation-primary"].hittable);
    XCUIElement *keyboard = self.app.keyboards.firstMatch;
    XCTAssertTrue([keyboard waitForExistenceWithTimeout:3]);
    XCTAssertLessThanOrEqual(CGRectGetMaxY(address.frame), CGRectGetMinY(keyboard.frame) + 1);
    XCTAssertGreaterThanOrEqual(CGRectGetMinY(field.frame), CGRectGetMaxY(address.frame));
    XCTAssertLessThanOrEqual(CGRectGetMaxY(field.frame), CGRectGetMinY(keyboard.frame) + 1);
    [self capture:@"Server identity with keyboard"];
    [self.app.tables.firstMatch swipeUp];
    XCTAssertTrue(address.hittable);
}
- (void)testCreationServerIdentityWithKeyboard {
    [self checkServerIdentityWithKeyboard];
}
- (void)testCreationServerIdentityLandscapeWithKeyboard {
    NSPredicate *wide = [NSPredicate predicateWithBlock:^BOOL(id object, NSDictionary *bindings) {
        return self.app.frame.size.width > self.app.frame.size.height;
    }];
    XCTWaiterResult rotated = [XCTWaiter waitForExpectations:@[[[XCTNSPredicateExpectation alloc] initWithPredicate:wide object:self.app]] timeout:5];
    XCTAssertEqual(rotated, XCTWaiterResultCompleted);
    [self checkServerIdentityWithKeyboard];
}
- (void)testCreationRemembersLastChoiceWhenReopened {
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.cells[ServerElement(@"creation-server", 2)] tap];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.buttons[@"Open Amy"] tap];
    XCTAssertFalse(self.app.staticTexts[@"Choose server"].exists);
    NSPredicate *onion = [NSPredicate predicateWithFormat:@"label CONTAINS %@", @".onion"];
    XCUIElement *chosenName = [self.app.cells[@"group-server-choice"].staticTexts matchingPredicate:onion].firstMatch;
    XCTAssertTrue(chosenName.exists);
    [self.app.textFields[@"group-name-input"] typeText:@"Remembered"];
    XCTAssertTrue(self.app.buttons[@"group-creation-primary"].enabled);
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.cells[ServerElement(@"creation-server", 1)] tap];
    [self.app.navigationBars.buttons.firstMatch tap];
    [self.app.buttons[@"Open Amy"] tap];
    XCTAssertTrue(self.app.staticTexts[@"First server"].exists);
}
- (void)testCreationUnavailableLastServerNeedsAChoice {
    [self.app.textFields[@"group-name-input"] typeText:@"Unavailable"];
    XCTAssertTrue(self.app.staticTexts[@"Choose server"].exists);
    XCTAssertFalse(self.app.buttons[@"group-creation-primary"].enabled);
}
- (void)testCreationRemoveUnusedServerNeedsConfirmation {
    [self.app.textFields[@"group-name-input"] typeText:@"Keep draft"];
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.cells[ServerElement(@"creation-server", 2)] tap];
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.buttons[ServerElement(@"server-alias", 2)] tap];
    [self.app.tables.firstMatch swipeUp];
    [self.app.cells[@"server-remove"] tap];
    XCTAssertTrue([self.app.alerts[@"Remove server?"] waitForExistenceWithTimeout:3]);
    [self.app.alerts.buttons[@"Cancel"] tap];
    XCTAssertTrue(self.app.cells[@"server-remove"].exists);
    [self.app.cells[@"server-remove"] tap];
    [self.app.alerts.buttons[@"Remove"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Choose server"] waitForExistenceWithTimeout:3]);
    XCTAssertFalse(self.app.cells[ServerElement(@"creation-server", 2)].exists);
    [self.app.navigationBars.buttons.firstMatch tap];
    XCTAssertEqualObjects(self.app.textFields[@"group-name-input"].value, @"Keep draft");
    XCTAssertTrue(self.app.staticTexts[@"Choose server"].exists);
    XCTAssertFalse(self.app.buttons[@"group-creation-primary"].enabled);
}
- (void)testCreationUsedServerCannotBeRemoved {
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.buttons[ServerElement(@"server-alias", 1)] tap];
    [self.app.tables.firstMatch swipeUp];
    XCTAssertTrue(self.app.staticTexts[@"Device setup or sync uses this server"].exists);
    XCTAssertFalse(self.app.cells[@"server-remove"].enabled);
}
- (void)testCreationLandscapeKeepsNameAndServerReachable {
    NSPredicate *wide = [NSPredicate predicateWithBlock:^BOOL(id object, NSDictionary *bindings) {
        return self.app.frame.size.width > self.app.frame.size.height;
    }];
    XCTWaiterResult rotated = [XCTWaiter waitForExpectations:@[[[XCTNSPredicateExpectation alloc] initWithPredicate:wide object:self.app]] timeout:5];
    XCTAssertEqual(rotated, XCTWaiterResultCompleted);
    XCUIElement *field = self.app.textFields[@"group-name-input"];
    [field typeText:@"Landscape group"];
    XCTAssertTrue([self.app.keyboards.firstMatch
        waitForExistenceWithTimeout:3]);
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.cells[ServerElement(@"creation-server", 1)] tap];
    XCTAssertEqualObjects(field.value, @"Landscape group");
    XCTAssertTrue(self.app.buttons[@"group-creation-primary"].hittable);
    [self capture:@"Create group landscape keyboard"];
    [self.app.buttons[@"group-creation-primary"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Invite participants"] waitForExistenceWithTimeout:3]);
}
- (void)testCreationOfflineServerDisablesCreate {
    [self.app.textFields[@"group-name-input"] typeText:@"Offline test"];
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.cells[ServerElement(@"creation-server", 1)] tap];
    XCTAssertTrue(self.app.staticTexts[@"Server is offline"].exists);
    XCTAssertFalse(self.app.buttons[@"group-creation-primary"].enabled);
}
- (void)testCreationAliasFailureRetainsKeyboardAndCanRetry {
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.buttons[ServerElement(@"server-alias", 2)] tap];
    [self.app.textFields[@"server-alias-input"] typeText:@"Friends\n"];
    XCTAssertTrue([self.app.staticTexts[@"Could not save alias"] waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.keyboards.firstMatch.exists);
    XCTAssertEqualObjects(self.app.textFields[@"server-alias-input"].value, @"Friends");
    [self.app.buttons[@"group-creation-primary"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Choose server"] waitForExistenceWithTimeout:3]);
    XCTAssertTrue(self.app.staticTexts[@"Friends"].exists);
}
- (void)testCreationCopiesTheFullInvitation {
    [self.app.textFields[@"group-name-input"] typeText:@"Copy test"];
    [self.app.cells[@"group-server-choice"] tap];
    [self.app.cells[ServerElement(@"creation-server", 1)] tap];
    [self.app.buttons[@"group-creation-primary"] tap];
    [self.app.cells[@"creation-invite-link"] tap];
    [self.app.tables.firstMatch swipeUp];
    [self.app.cells[@"creation-invite-copy"] tap];
    [self.app.buttons[@"group-creation-primary"] tap];
    XCUIElement *inspect = self.app.buttons[@"Inspect clipboard"];
    XCTAssertTrue([inspect waitForExistenceWithTimeout:3]);
    [inspect tap];
    XCTAssertEqualObjects(inspect.value, @"tnom:abcdefghijkl0123456789mnopqrstuvwx");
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
- (void)testGroupOwnNameCanBeClearedAndReopened {
    [self.app.cells[@"group-info-51"] tap];
    XCUIElement *field = self.app.textFields[@"group-info-name"];
    XCTAssertTrue([field waitForExistenceWithTimeout:3]);
    XCTAssertEqualObjects(field.value, @"Tony");
    [field tap];
    [field typeText:[@"" stringByPaddingToLength:4
        withString:XCUIKeyboardKeyDelete startingAtIndex:0]];
    [self.app.navigationBars.buttons[@"Save"] tap];
    XCTAssertTrue([self.app.navigationBars[@"Info"]
        waitForExistenceWithTimeout:3]);
    [self.app.cells[@"group-info-51"] tap];
    XCTAssertTrue([field waitForExistenceWithTimeout:3]);
    // An empty UITextField exposes its placeholder as its value.
    XCTAssertEqualObjects(field.value, @"group-info-name");
    [field typeText:@"New name\n"];
    XCTAssertTrue([self.app.navigationBars[@"Info"]
        waitForExistenceWithTimeout:3]);
    [self.app.cells[@"group-info-51"] tap];
    XCTAssertEqualObjects(field.value, @"New name");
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
- (void)testUnprovedRemovalAsksASecondTime {
    XCUIElement *remove = self.app.cells[@"participant-remove"];
    XCUIElement *anyway = self.app.alerts.buttons[@"Remove anyway"];
    XCUIElement *text = self.app.alerts.staticTexts[
        @"This group is not confirmed yet"];
    [remove tap]; [self.app.alerts.buttons[@"Remove"] tap];
    XCTAssertTrue([anyway waitForExistenceWithTimeout:3]);
    XCTAssertTrue(text.exists);
    [self capture:@"Unproved removal"];
    [self.app.alerts.buttons[@"Cancel"] tap];
    XCTAssertFalse(self.app.staticTexts[@"Removal sent"].exists);
    // the next removal asks from the start
    [remove tap]; [self.app.alerts.buttons[@"Remove"] tap];
    XCTAssertTrue([anyway waitForExistenceWithTimeout:3]);
    [anyway tap];
    XCTAssertTrue([self.app.staticTexts[@"Removal sent"]
        waitForExistenceWithTimeout:3]);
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
