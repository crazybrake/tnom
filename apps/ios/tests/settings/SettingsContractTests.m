#import <XCTest/XCTest.h>
#import <objc/runtime.h>
#import "../../native/Settings.h"
#import "../../native/LimitedField.h"
#import "../../native/Backup.h"
extern ImSettings *fixtureSettings;
extern UINavigationController *fixtureNavigation;
extern NSMutableDictionary *fixtureData;
void FixtureInvalidate(void);
void FixtureReset(void);
@interface SettingsContractTests : XCTestCase
@end
@implementation SettingsContractTests
- (void)waitForRoot {
    XCTNSPredicateExpectation *ready = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithBlock:
            ^BOOL(id object, NSDictionary *bindings) {
                return fixtureNavigation.viewControllers.count == 1 &&
                    !fixtureNavigation.transitionCoordinator;
            }] object:nil];
    [self waitForExpectations:@[ready] timeout:5];
}
- (void)setUp {
    self.continueAfterFailure = NO;
    [fixtureSettings close]; [self waitForRoot];
    FixtureReset();
}
- (void)waitForNavigation {
    XCTNSPredicateExpectation *ready = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithBlock:
            ^BOOL(id object, NSDictionary *bindings) {
                return !fixtureNavigation.transitionCoordinator;
            }] object:nil];
    [self waitForExpectations:@[ready] timeout:5];
}
- (void)tearDown { [fixtureSettings close]; [self waitForRoot]; }
- (void)testLimitedFieldCutsAPasteAtAWholeCharacter {
    UITextField *field = [UITextField new];
    field.text = @"ab";
    XCTAssertTrue(ImLimitEdit(field, NSMakeRange(2, 0), @"cd", 4));
    XCTAssertEqualObjects(field.text, @"ab");
    // a Cyrillic letter has two bytes: one fits into three
    XCTAssertFalse(ImLimitEdit(field, NSMakeRange(1, 0), @"яяя", 5));
    XCTAssertEqualObjects(field.text, @"aяb");
    XCTAssertFalse(ImLimitEdit(field, NSMakeRange(3, 0), @"👨‍👩‍👧", 5));
    XCTAssertEqualObjects(field.text, @"aяb");
    XCTAssertTrue(ImLimitEdit(field, NSMakeRange(0, 1), @"", 2));
    NSString *large = [@"" stringByPaddingToLength:2000000
                                        withString:@"x"
                                   startingAtIndex:0];
    XCTAssertFalse(ImLimitEdit(field, NSMakeRange(0, 3), large, 64));
    XCTAssertEqual(field.text.length, 64u);
}
- (void)testSettingsUsesGroupedNavigationAndRetainsItsController {
    [fixtureSettings openSource:42];
    XCTAssertTrue(fixtureSettings.isShowing);
    UITableViewController *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqual(page.tableView.style, UITableViewStyleInsetGrouped);
    for (int n = 0; n < 5; ++n) [fixtureSettings poll];
    XCTAssertEqual(fixtureNavigation.topViewController, page);
    XCTAssertEqual(fixtureNavigation.viewControllers.count, 2u);
}
- (NSArray *)titles {
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    return [[page rows] valueForKey:@"title"];
}
- (void)press:(NSString *)identifier {
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    for (NSDictionary *row in [page rows])
        if ([row[@"id"] isEqual:identifier])
            [row[@"button"] sendActionsForControlEvents:
                UIControlEventTouchUpInside];
    [self waitForNavigation];
}
- (void)testTheWordsShowOnceAndNeedACheck {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"backup"]; [self waitForNavigation];
    [self press:@"settings-backup-key"];
    XCTAssertTrue([[self titles] containsObject:@"1  word1\t13  word13"]);
    XCTAssertTrue([[self titles] containsObject:
        @"12  word12\t24  word24"]);
    ImSettingsPage *words = (id)fixtureNavigation.topViewController;
    [self press:@"settings-backup-written"];
    XCTAssertEqual([words rows].count, 0u);
    XCTAssertFalse([fixtureNavigation.viewControllers
        containsObject:words]);
    ImBackupPage *check = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(check.kind, @"backup-check");
    UITextField *field = [check rows][1][@"field"];
    field.text = @"one two three";
    [check submitWords];
    XCTAssertEqual(fixtureNavigation.topViewController, check);
    XCTAssertEqualObjects(field.text, @"");
    field.text = @"word3 word11 word20";
    [check submitWords]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(page.kind, @"backup");
}
- (void)testLeavingTheWordsCancelsTheKey {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"backup"]; [self waitForNavigation];
    [self press:@"settings-backup-key"];
    [fixtureNavigation popViewControllerAnimated:NO];
    [self waitForNavigation];
    XCTAssertEqual(fixtureData[@"backup"][@"asked"], NSNull.null);
}
- (void)setBackup:(NSDictionary *)changes {
    NSMutableDictionary *backup = [fixtureData[@"backup"] mutableCopy];
    [backup addEntriesFromDictionary:changes];
    fixtureData[@"backup"] = backup;
    [fixtureSettings poll]; [self waitForNavigation];
}
- (NSArray *)texts {
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    NSMutableArray *texts = [NSMutableArray new];
    for (NSDictionary *row in [page rows]) {
        [texts addObject:row[@"title"] ?: @""];
        [texts addObject:row[@"detail"] ?: @""];
        NSString *title = [row[@"button"]
            titleForState:UIControlStateNormal];
        if (title) [texts addObject:title];
    }
    return texts;
}
- (void)answer:(NSString *)title {
    UIAlertController *alert =
        (id)fixtureNavigation.topViewController.presentedViewController;
    XCTAssertTrue([alert isKindOfClass:UIAlertController.class]);
    for (UIAlertAction *action in alert.actions) {
        if (![action.title isEqual:title]) continue;
        void (^run)(UIAlertAction *) = [action valueForKey:@"handler"];
        [alert dismissViewControllerAnimated:NO completion:nil];
        run(action); [self waitForNavigation];
        return;
    }
    XCTFail(@"no button %@", title);
}
- (ImBackupPage *)openOldWords {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"backup"]; [self waitForNavigation];
    [self setBackup:@{@"words_text":@"Words are needed", @"key":@YES}];
    XCTAssertTrue([[self texts] containsObject:@"Type the words"]);
    [self press:@"settings-backup-old"];
    ImBackupPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(page.kind, @"backup-old");
    XCTAssertEqualObjects(page.title, @"Keys");
    return page;
}
- (UITextField *)fieldOf:(ImBackupPage *)page {
    for (NSDictionary *row in [page rows])
        if (row[@"field"]) return row[@"field"];
    return nil;
}
- (void)testTheBackupPageTakesTheOldWords {
    ImBackupPage *page = [self openOldWords];
    UITextField *field = [self fieldOf:page];
    XCTAssertEqual(field.autocorrectionType,
        UITextAutocorrectionTypeNo);
    XCTAssertEqual(field.spellCheckingType, UITextSpellCheckingTypeNo);
    XCTAssertEqual(field.autocapitalizationType,
        UITextAutocapitalizationTypeNone);
    // one word can be wrong: the text stays for a change
    field.text = @"other words"; [page submitWords];
    XCTAssertEqual(fixtureNavigation.topViewController, page);
    XCTAssertEqualObjects(field.text, @"other words");
    XCTAssertTrue([[self texts] containsObject:@"Wrong word"]);
    // the app goes to the background
    [fixtureSettings suspend];
    XCTAssertEqualObjects(field.text, @"");
    field.text = @"old words"; [page submitWords];
    XCTAssertEqualObjects(field.text, @"");
    XCTAssertEqual(fixtureNavigation.topViewController, page);
    [self setBackup:@{@"roots_pending":@NO, @"panel":NSNull.null,
        @"words_text":NSNull.null}];
    ImSettingsPage *back = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(back.kind, @"backup");
    XCTAssertFalse([[self texts] containsObject:@"Type the words"]);
}
- (void)testTheWordsFieldStartsWhereTheTextStarts {
    ImBackupPage *page = [self openOldWords];
    UITextField *field = [self fieldOf:page];
    field.text = @"one";
    [page.view layoutIfNeeded];
    CGRect text = [field convertRect:[field textRectForBounds:field.bounds]
        toView:page.view];
    UITableViewCell *first = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:0 inSection:0]];
    CGRect label = [first.textLabel convertRect:first.textLabel.bounds
        toView:page.view];
    XCTAssertGreaterThan(CGRectGetWidth(text), 200);
    XCTAssertEqualWithAccuracy(CGRectGetMinX(text),
        CGRectGetMinX(label), 1);
}
- (void)testAWrongEntryIsSpoken {
    ImBackupPage *page = [self openOldWords];
    NSMutableArray *spoken = [NSMutableArray new];
    Method method = class_getInstanceMethod(ImBackupPage.class,
        @selector(announce:));
    IMP old = method_getImplementation(method);
    method_setImplementation(method, imp_implementationWithBlock(
        ^(id me, NSString *text) { [spoken addObject:text]; }));
    [self fieldOf:page].text = @"other words"; [page submitWords];
    [fixtureSettings poll];
    XCTAssertEqualObjects(spoken, @[@"Wrong word"]);
    // the same error of the next entry is news too
    [page submitWords]; [fixtureSettings poll];
    method_setImplementation(method, old);
    NSArray *twice = @[@"Wrong word", @"Wrong word"];
    XCTAssertEqualObjects(spoken, twice);
}
- (void)testLeavingTheOldWordsClearsThem {
    ImBackupPage *page = [self openOldWords];
    UITextField *field = [self fieldOf:page];
    field.text = @"private words";
    [fixtureNavigation popViewControllerAnimated:NO];
    [self waitForNavigation];
    XCTAssertEqualObjects(field.text, @"");
    XCTAssertEqual(fixtureData[@"backup"][@"panel"], NSNull.null);
}
- (void)testLostWordsNameTheLossBeforeANewKey {
    [self openOldWords];
    [self press:@"settings-backup-lost"];
    UIAlertController *alert =
        (id)fixtureNavigation.topViewController.presentedViewController;
    XCTAssertEqualObjects(alert.message, @"Three chats are lost");
    XCTAssertEqual(fixtureData[@"backup"][@"asked"], NSNull.null);
    [self answer:@"Cancel"];
    XCTAssertEqual(fixtureData[@"backup"][@"panel"], NSNull.null);
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(page.kind, @"backup");
    // a new key asks for the old words first
    [self press:@"settings-backup-key"];
    page = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(page.kind, @"backup-old");
    [self press:@"settings-backup-lost"];
    [self answer:@"Lose them"];
    page = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(page.kind, @"backup-words");
    XCTAssertTrue([[self texts] containsObject:@"Write the words down"]);
    [self press:@"settings-backup-written"];
    ImBackupPage *check = (id)fixtureNavigation.topViewController;
    [self fieldOf:check].text = @"word3 word11 word20";
    [check submitWords]; [self waitForNavigation];
    XCTAssertEqualObjects(fixtureData[@"loss_accepted"], @YES);
}
- (void)testTheBackupPageShowsTheReturnAndItsGuide {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"backup"]; [self waitForNavigation];
    XCTAssertTrue([[self texts] containsObject:@"Limits of a backup"]);
    fixtureData[@"return_text"] = @"Coming back";
    fixtureData[@"replaced_text"] = @"Restored elsewhere";
    fixtureData[@"guide"] = @{@"title":@"What now",
        @"lines":@[@"First", @"Second"]};
    [fixtureSettings poll];
    NSArray *texts = [self texts];
    for (NSString *text in @[@"Coming back", @"Restored elsewhere",
        @"What now"]) XCTAssertTrue([texts containsObject:text]);
    [fixtureSettings show:@"backup-guide"]; [self waitForNavigation];
    XCTAssertEqualObjects(fixtureNavigation.topViewController.title,
        @"What now");
    NSArray *lines = @[@"First", @"Second"];
    XCTAssertEqualObjects([self titles], lines);
}
- (void)testTheDevicesPageAsksForTheOldWords {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"devices"]; [self waitForNavigation];
    XCTAssertFalse([[self texts] containsObject:@"Type the words"]);
    fixtureData[@"link_problem"] = @"Words are needed";
    [self setBackup:@{@"words_text":@"Words are needed"}];
    [self press:@"settings-backup-old"];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(page.kind, @"backup-old");
}
- (void)testOnlyASentFileCountsAsABackup {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"backup"]; [self waitForNavigation];
    NSMutableDictionary *backup = [fixtureData[@"backup"] mutableCopy];
    backup[@"key"] = @YES; fixtureData[@"backup"] = backup;
    [fixtureSettings poll];
    ImBackupPage *page = (id)fixtureNavigation.topViewController;
    for (NSNumber *sent in @[@NO, @YES]) {
        [self press:@"settings-backup-now"];
        XCTAssertTrue([fixtureData[@"backup"][@"writing"] boolValue]);
        [page finishShare:sent.boolValue];
        XCTAssertEqualObjects(fixtureData[@"backup"][@"sent"], sent);
    }
}
- (void)testInvalidatedSnapshotClosesTheFlow {
    [fixtureSettings openSource:42];
    FixtureInvalidate();
    [fixtureSettings poll];
    XCTAssertFalse(fixtureSettings.isShowing);
    [self waitForRoot];
    XCTAssertEqual(fixtureNavigation.viewControllers.count, 1u);
}
- (void)testOpeningSettingsDoesNotOpenNotificationConsent {
    fixtureData[@"notification_opened"] = @NO;
    [fixtureSettings openSource:42];
    [fixtureSettings poll];
    XCTAssertFalse([fixtureData[@"notification_opened"] boolValue]);
}
- (void)testConnectionEditKeepsTextAndFocusWhenStatusChanges {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings showServer:fixtureData[@"servers"][1][@"key"]];
    [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertNotNil(page.bridgeLine);
    page.bridgeLine.text = @"unfinished bridge line";
    XCTAssertTrue([page.bridgeLine becomeFirstResponder]);
    UITextField *field = page.bridgeLine;
    fixtureData[@"connection"] = @"Checking connection";
    [fixtureSettings poll];
    XCTAssertEqual(page.bridgeLine, field);
    XCTAssertEqualObjects(field.text, @"unfinished bridge line");
    XCTAssertTrue(field.isFirstResponder);
}
- (void)testCodeWarningUsesAnExplicitNativeSwitch {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    UITableViewCell *cell = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:5 inSection:0]];
    XCTAssertTrue([cell.accessoryView isKindOfClass:UISwitch.class]);
    UISwitch *toggle = (id)cell.accessoryView;
    toggle.on = NO;
    [toggle sendActionsForControlEvents:UIControlEventValueChanged];
    XCTAssertFalse([fixtureData[@"code_warning"] boolValue]);
    XCTAssertFalse(toggle.on);
}
- (void)testPasswordRetryKeepsTheSameAuthorization {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"devices"]; [self waitForNavigation];
    ImSettingsPage *devices = (id)fixtureNavigation.topViewController;
    [devices select:@{@"id":@"settings-add-device"}];
    [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    UITextField *password = [[page rows] firstObject][@"field"];
    XCTAssertNotNil(password);
    password.text = @"wrong";
    [page textFieldShouldReturn:password];
    XCTAssertEqualObjects(fixtureData[@"error"],@"Wrong password");
    password.text = @"12345678";
    [page textFieldShouldReturn:password];
    [self waitForNavigation];
    XCTAssertEqualObjects(fixtureData[@"error"],NSNull.null);
    XCTAssertEqualObjects(((ImSettingsPage *)
        fixtureNavigation.topViewController).kind,@"link");
}
- (ImSettingsPage *)openDevices {
    [fixtureSettings openSource:42]; [self waitForNavigation];
    [fixtureSettings show:@"devices"]; [self waitForNavigation];
    return (id)fixtureNavigation.topViewController;
}
- (void)testEqualNamesKeepRegistrationAndLeafBoundRemoval {
    ImSettingsPage *page = [self openDevices];
    NSArray *devices = fixtureData[@"devices"];
    NSString *target = devices[2][@"leaf"];
    NSDictionary *remove = nil;
    BOOL unknown = NO;
    for (NSDictionary *row in [page rows]) {
        if ([row[@"detail"] containsString:@"Registration date unknown"])
            unknown = YES;
        if ([row[@"id"] isEqual:[@"settings-remove-"
            stringByAppendingString:target]]) remove = row;
    }
    XCTAssertTrue(unknown); XCTAssertNotNil(remove);
    fixtureData[@"devices"] = @[devices[0],devices[2],devices[1]];
    [fixtureSettings poll];
    [remove[@"button"] sendActionsForControlEvents:
        UIControlEventTouchUpInside];
    [self waitForNavigation];
    XCTAssertEqualObjects(fixtureData[@"authorization"][@"leaf"],target);
    ImSettingsPage *form = (id)fixtureNavigation.topViewController;
    XCTAssertTrue([[form rows][0][@"detail"] containsString:target]);
}
- (void)testBiometricRefusalRequiresAnExplicitRetry {
    fixtureData[@"biometrics"] = @YES;
    ImSettingsPage *devices = [self openDevices];
    [devices select:@{@"id":@"settings-add-device"}];
    [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    for (int n = 0; n < 5; ++n) [fixtureSettings poll];
    XCTAssertEqualObjects(fixtureData[@"bio_attempts"],@1);
    for (NSDictionary *row in [page rows])
        if ([row[@"id"] isEqual:@"settings-use-biometrics"])
            [row[@"button"] sendActionsForControlEvents:
                UIControlEventTouchUpInside];
    XCTAssertEqualObjects(fixtureData[@"bio_attempts"],@2);
    XCTAssertFalse([fixtureData[@"has_code"] boolValue]);
}
- (void)testExpiredCodeDisappearsFromTheNativeLinkPage {
    ImSettingsPage *devices = [self openDevices];
    [devices select:@{@"id":@"settings-add-device"}];
    [self waitForNavigation];
    ImSettingsPage *form = (id)fixtureNavigation.topViewController;
    UITextField *password = [form rows][0][@"field"];
    password.text = @"12345678";
    [form textFieldShouldReturn:password];
    [self waitForNavigation];
    ImSettingsPage *link = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects([fixtureSettings linkCode],
        @"tnom:fixture-full-device-link-code");
    XCTAssertTrue([[link rows][0][@"qr"] boolValue]);
    fixtureData[@"expires_at"] = @1;
    [fixtureSettings poll];
    XCTAssertNil([fixtureSettings linkCode]);
    XCTAssertEqualObjects([link rows][0][@"id"],@"settings-link-expired");
}
- (void)testLinkPageKeepsTheStandardInteractiveBackGesture {
    ImSettingsPage *devices = [self openDevices];
    [devices select:@{@"id":@"settings-add-device"}];
    [self waitForNavigation];
    ImSettingsPage *form = (id)fixtureNavigation.topViewController;
    UITextField *password = [form rows][0][@"field"];
    password.text = @"12345678";
    [form textFieldShouldReturn:password];
    [self waitForNavigation];
    UIGestureRecognizer *back =
        fixtureNavigation.interactivePopGestureRecognizer;
    XCTAssertTrue(back.enabled);
    XCTAssertEqual(fixtureNavigation.viewControllers.count,4u);
    if ([back.delegate respondsToSelector:
        @selector(gestureRecognizerShouldBegin:)])
        XCTAssertTrue([back.delegate gestureRecognizerShouldBegin:back]);
}
- (void)testReplacedSASCannotUseThePreviousConfirmationButton {
    ImSettingsPage *page = [self openDevices];
    fixtureData[@"confirmation"] = @{@"name":@"Phone",
        @"display_name":@"Phone",@"sas":@"123 456",@"expires_at":@100};
    [fixtureSettings poll];
    UIButton *old = nil;
    for (NSDictionary *row in [page rows])
        if ([row[@"id"] isEqual:@"settings-link-accept"])
            old = row[@"button"];
    XCTAssertNotNil(old);
    NSDictionary *replacement = @{@"name":@"Phone",
        @"display_name":@"Phone",@"sas":@"654 321",@"expires_at":@200};
    fixtureData[@"confirmation"] = replacement;
    [fixtureSettings poll];
    [old sendActionsForControlEvents:UIControlEventTouchUpInside];
    XCTAssertEqualObjects(fixtureData[@"confirmation"],replacement);
}
@end
