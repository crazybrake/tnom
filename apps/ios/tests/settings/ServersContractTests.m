#import <XCTest/XCTest.h>
#import "../../native/Settings.h"
extern ImSettings *fixtureSettings;
extern UINavigationController *fixtureNavigation;
extern NSMutableDictionary *fixtureData;
void FixtureReset(void);

static UILabel *LabelWithText(UIView *view, NSString *text) {
    if ([view isKindOfClass:UILabel.class] &&
        [((UILabel *)view).text isEqual:text]) return (id)view;
    for (UIView *child in view.subviews) {
        UILabel *found = LabelWithText(child,text);
        if (found) return found;
    }
    return nil;
}

@interface ServersContractTests : XCTestCase
@property(nonatomic) UIUserInterfaceStyle windowStyle;
@property(nonatomic) UIUserInterfaceStyle rootStyle;
@end
@implementation ServersContractTests
- (void)waitForNavigation {
    XCTNSPredicateExpectation *ready = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithBlock:
            ^BOOL(id object, NSDictionary *bindings) {
                return !fixtureNavigation.transitionCoordinator;
            }] object:nil];
    [self waitForExpectations:@[ready] timeout:5];
}
- (void)setUp {
    self.continueAfterFailure = NO;
    UIWindow *window = fixtureNavigation.view.window;
    self.windowStyle = window.overrideUserInterfaceStyle;
    UIViewController *root = fixtureNavigation.viewControllers.firstObject;
    self.rootStyle = root.overrideUserInterfaceStyle;
    [fixtureSettings close]; [self waitForNavigation];
    FixtureReset();
    [fixtureSettings openSource:42]; [self waitForNavigation];
}
- (void)tearDown {
    [fixtureSettings close]; [self waitForNavigation];
    fixtureNavigation.view.window.overrideUserInterfaceStyle =
        self.windowStyle;
    UIViewController *root = fixtureNavigation.viewControllers.firstObject;
    root.overrideUserInterfaceStyle = self.rootStyle;
}
- (ImSettingsPage *)servers {
    [fixtureSettings show:@"connection"]; [self waitForNavigation];
    ImSettingsPage *list = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(list.kind,@"connection");
    for (NSDictionary *row in [list rows]) {
        XCTAssertNil(row[@"bridge"]);
        XCTAssertNotEqualObjects(row[@"id"],
            @"settings-connection-summary");
    }
    return list;
}
- (void)testListHasSubtitleStatusAndTailTruncation {
    ImSettingsPage *list = [self servers];
    NSArray *rows = [list rows];
    XCTAssertEqual(rows.count,2u);
    UITableViewCell *cell = [list.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:0 inSection:0]];
    XCTAssertEqual(cell.textLabel.numberOfLines,1);
    XCTAssertEqual(cell.textLabel.lineBreakMode,
        NSLineBreakByTruncatingTail);
    XCTAssertEqualObjects(cell.detailTextLabel.text,@"Connected");
    XCTAssertEqual(cell.accessoryType,
        UITableViewCellAccessoryDisclosureIndicator);
    [cell layoutIfNeeded];
    XCTAssertGreaterThanOrEqual(CGRectGetMinY(cell.detailTextLabel.frame),
        CGRectGetMaxY(cell.textLabel.frame));
    XCTAssertFalse([cell.textLabel.text containsString:@"first.example"]);
    [list configure:cell row:rows[1]];
    XCTAssertEqualObjects(cell.detailTextLabel.text,@"Connecting…");
    [list configure:cell row:rows[0]];
    XCTAssertNil([cell.detailTextLabel.layer
        animationForKey:@"server-progress"]);
}
- (void)testDetailsAndReconnectStayBoundAfterReorder {
    ImSettingsPage *list = [self servers];
    NSDictionary *target = [list rows][1];
    [list select:target]; [self waitForNavigation];
    ImSettingsPage *detail = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(detail.kind,@"server");
    NSDictionary *reconnect = nil;
    for (NSDictionary *row in [detail rows]) {
        XCTAssertFalse([row[@"detail"] containsString:@"first.example"]);
        if ([row[@"id"] isEqual:@"settings-server-address"])
            XCTAssertEqualObjects(row[@"detail"],@"second.onion:443");
        if (row[@"reconnect"]) reconnect = row;
    }
    XCTAssertNotNil(reconnect);
    NSArray *servers = fixtureData[@"servers"];
    fixtureData[@"servers"] = @[servers[1],servers[0]];
    [fixtureSettings poll];
    [detail select:reconnect];
    XCTAssertEqualObjects(fixtureData[@"last_server_request"][@"key"],
        target[@"server"]);
    XCTAssertEqualObjects(fixtureData[@"last_server_request"][@"op"],
        @"reconnect");
    fixtureData[@"servers"] = @[servers[0]];
    fixtureData[@"selected_server"] = NSNull.null;
    [fixtureSettings poll];
    XCTAssertEqualObjects([detail rows][0][@"id"],
        @"settings-server-missing");
    XCTAssertEqual([detail rows].count,1u);
}
- (void)testServerInformationUsesValuesAndSeparateActions {
    ImSettingsPage *list = [self servers];
    fixtureData[@"bridge_mode"] = @"snowflake";
    [fixtureSettings poll];
    [list select:[list rows][1]]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqual([page numberOfSectionsInTableView:page.tableView],3);
    UITableViewCell *name = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:0 inSection:0]];
    XCTAssertEqualObjects(name.textLabel.text,@"Name");
    XCTAssertEqualObjects(name.detailTextLabel.text,@"Second server");
    XCTAssertEqual(name.detailTextLabel.textAlignment,
        NSTextAlignmentRight);
    XCTAssertEqual(name.selectionStyle,UITableViewCellSelectionStyleNone);
    XCTAssertTrue(name.userInteractionEnabled);
    NSDictionary *bridges = nil;
    for (NSDictionary *row in [page rows]) {
        XCTAssertNotEqualObjects(row[@"id"],@"settings-server-tokens");
        XCTAssertNotEqualObjects(row[@"id"],@"settings-server-protocol");
        XCTAssertNotEqualObjects(row[@"id"],@"settings-server-access");
        XCTAssertNotEqualObjects(row[@"id"],@"settings-server-transport");
        if (row[@"bridge_switch"]) bridges = row;
        if (row[@"reconnect"]) {
            XCTAssertTrue([row[@"action"] boolValue]);
            XCTAssertNil(row[@"button"]);
            XCTAssertEqualObjects(row[@"title"],@"Reconnect");
        }
    }
    XCTAssertNotNil(bridges);
    UITableViewCell *bridgeCell = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:1 inSection:1]];
    XCTAssertTrue([bridgeCell.accessoryView isKindOfClass:UISwitch.class]);
    UISwitch *control = (id)bridgeCell.accessoryView;
    XCTAssertTrue(control.on);
    XCTAssertTrue(control.enabled);
    control.on = NO;
    [control sendActionsForControlEvents:UIControlEventValueChanged];
    XCTAssertEqualObjects(fixtureData[@"bridge_mode"],@"off");
    control.on = YES;
    [control sendActionsForControlEvents:UIControlEventValueChanged];
    XCTAssertEqualObjects(fixtureData[@"bridge_mode"],@"snowflake");
    XCTAssertEqual(fixtureNavigation.topViewController,page);
    XCTAssertEqual(fixtureNavigation.viewControllers.count,4u);
}
- (void)testReconnectShowsPendingAndKeepsItsOwnOutcome {
    ImSettingsPage *list = [self servers];
    [list select:[list rows][1]]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    fixtureData[@"hold_reconnect"] = @YES;
    NSDictionary *reconnect = nil;
    for (NSDictionary *row in [page rows])
        if (row[@"reconnect"]) reconnect = row;
    [page select:reconnect];
    NSString *pending = [page tableView:page.tableView
        titleForFooterInSection:2];
    XCTAssertEqualObjects(pending,@"Reconnecting…");
    UITableViewCell *cell = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:0 inSection:2]];
    XCTAssertTrue([cell.accessoryView
        isKindOfClass:UIActivityIndicatorView.class]);
    XCTAssertFalse(cell.userInteractionEnabled);
    NSNumber *request = fixtureData[@"submitted_request"];
    fixtureData[@"busy"] = @NO;
    fixtureData[@"request"] = @([request unsignedLongLongValue] + 1);
    [fixtureSettings poll];
    XCTAssertEqualObjects([page tableView:page.tableView
        titleForFooterInSection:2],pending);
    fixtureData[@"request"] = request;
    NSMutableDictionary *server = [fixtureData[@"selected_server"]
        mutableCopy];
    server[@"connected"] = @YES;
    fixtureData[@"selected_server"] = server;
    fixtureData[@"error"] = NSNull.null;
    [fixtureSettings poll];
    XCTAssertEqualObjects([page tableView:page.tableView
        titleForFooterInSection:2],@"Connection confirmed.");
    [fixtureSettings poll];
    XCTAssertEqualObjects([page tableView:page.tableView
        titleForFooterInSection:2],@"Connection confirmed.");
    cell = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:0 inSection:2]];
    XCTAssertNil(cell.accessoryView);
    XCTAssertTrue(cell.userInteractionEnabled);
    [page.tableView layoutIfNeeded];
    UILabel *footer = LabelWithText(
        [page.tableView footerViewForSection:2],@"Connection confirmed.");
    XCTAssertNotNil(footer);
    CGRect needed = [footer.text boundingRectWithSize:
        CGSizeMake(footer.bounds.size.width,CGFLOAT_MAX)
        options:NSStringDrawingUsesLineFragmentOrigin
        attributes:@{NSFontAttributeName:footer.font} context:nil];
    XCTAssertGreaterThanOrEqual(footer.bounds.size.height + 1,
        needed.size.height);
    if (footer.numberOfLines == 1)
        XCTAssertGreaterThanOrEqual(footer.bounds.size.width + 1,
            [footer.text sizeWithAttributes:
                @{NSFontAttributeName:footer.font}].width);
}
- (void)testReconnectFailureStaysVisibleAndAllowsRetry {
    ImSettingsPage *list = [self servers];
    [list select:[list rows][1]]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    NSDictionary *reconnect = nil;
    for (NSDictionary *row in [page rows])
        if (row[@"reconnect"]) reconnect = row;
    [page select:reconnect];
    XCTAssertTrue([[page tableView:page.tableView
        titleForFooterInSection:2] containsString:@"Could not reconnect"]);
    [fixtureSettings poll];
    XCTAssertTrue([[page tableView:page.tableView
        titleForFooterInSection:2] containsString:@"Could not reconnect"]);
    fixtureData[@"hold_reconnect"] = @YES;
    [page select:reconnect];
    XCTAssertEqualObjects([page tableView:page.tableView
        titleForFooterInSection:2],@"Reconnecting…");
}
- (void)testBusyServerActionsHaveNoAccessoryOrOverlappingText {
    ImSettingsPage *list = [self servers];
    [list select:[list rows][1]]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    for (NSNumber *busy in @[@NO,@YES,@NO]) {
        fixtureData[@"busy"] = busy;
        [fixtureSettings poll];
        UITableViewCell *cell = [page.tableView cellForRowAtIndexPath:
            [NSIndexPath indexPathForRow:0 inSection:2]];
        XCTAssertNil(cell.accessoryView);
        XCTAssertTrue(cell.detailTextLabel.text.length == 0);
        XCTAssertEqualObjects(cell.textLabel.text,@"Reconnect");
        XCTAssertEqual(cell.userInteractionEnabled,![busy boolValue]);
        XCTAssertTrue((cell.accessibilityTraits &
            UIAccessibilityTraitButton) != 0);
        for (NSDictionary *row in [page rows]) {
            XCTAssertNotEqualObjects(row[@"id"],
                @"settings-server-save-name");
            XCTAssertNotEqualObjects(row[@"id"],
                @"settings-server-name-field");
        }
    }
}
- (void)testConnectionKeepsTheAppThemeAcrossNativePages {
    [fixtureSettings close]; [self waitForNavigation];
    fixtureNavigation.view.window.overrideUserInterfaceStyle =
        UIUserInterfaceStyleLight;
    UIViewController *root = fixtureNavigation.viewControllers.firstObject;
    root.overrideUserInterfaceStyle = UIUserInterfaceStyleDark;
    fixtureData[@"theme"] = @2;
    fixtureData[@"initial_connection"] = @YES;
    [fixtureSettings openSource:42]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqual(page.traitCollection.userInterfaceStyle,
        UIUserInterfaceStyleDark);
    [page select:[page rows][1]]; [self waitForNavigation];
    page = (id)fixtureNavigation.topViewController;
    XCTAssertEqual(page.traitCollection.userInterfaceStyle,
        UIUserInterfaceStyleDark);
    fixtureData[@"theme"] = @1;
    [fixtureSettings poll];
    UIWindow *window = fixtureNavigation.view.window;
    XCTAssertEqual(window.overrideUserInterfaceStyle,
        UIUserInterfaceStyleLight);
    XCTNSPredicateExpectation *light = [[XCTNSPredicateExpectation alloc]
        initWithPredicate:[NSPredicate predicateWithBlock:
            ^BOOL(id object, NSDictionary *bindings) {
                return page.traitCollection.userInterfaceStyle ==
                    UIUserInterfaceStyleLight;
            }] object:nil];
    [self waitForExpectations:@[light] timeout:5];
    fixtureData[@"theme"] = @0;
    [fixtureSettings poll];
    XCTAssertEqual(window.overrideUserInterfaceStyle,
        UIUserInterfaceStyleUnspecified);
}
- (UILabel *)labelWithText:(NSString *)text inView:(UIView *)view {
    if ([view isKindOfClass:UILabel.class] &&
        [((UILabel *)view).text isEqual:text]) return (id)view;
    for (UIView *child in view.subviews) {
        UILabel *found = [self labelWithText:text inView:child];
        if (found) return found;
    }
    return nil;
}
- (void)testLongOnionAddressFitsItsValueRow {
    ImSettingsPage *list = [self servers];
    NSMutableArray *servers = [fixtureData[@"servers"] mutableCopy];
    NSMutableDictionary *server = [servers[1] mutableCopy];
    NSString *host = [@"a" stringByPaddingToLength:56
        withString:@"a" startingAtIndex:0];
    NSString *address = [host stringByAppendingString:@".onion:443"];
    server[@"endpoint"] = address;
    servers[1] = server; fixtureData[@"servers"] = servers;
    [fixtureSettings poll];
    [list select:[list rows][1]]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    [page.tableView layoutIfNeeded];
    UITableViewCell *cell = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:1 inSection:0]];
    UILabel *label = [self labelWithText:address inView:cell.contentView];
    XCTAssertNotNil(label);
    CGRect frame = [label convertRect:label.bounds
        toView:cell.contentView];
    CGRect title = [cell.textLabel convertRect:cell.textLabel.bounds
        toView:cell.contentView];
    XCTAssertGreaterThanOrEqual(CGRectGetMinX(frame),CGRectGetMaxX(title));
    XCTAssertGreaterThanOrEqual(CGRectGetMinY(frame),-0.5);
    XCTAssertLessThanOrEqual(CGRectGetMaxY(frame),
        cell.contentView.bounds.size.height + 0.5);
    CGSize needed = [label sizeThatFits:
        CGSizeMake(label.bounds.size.width,CGFLOAT_MAX)];
    XCTAssertGreaterThanOrEqual(label.bounds.size.height,
        needed.height - 1);
}
- (void)checkStatusUpdatesAtSize:(UIContentSizeCategory)category {
    ImSettingsPage *list = [self servers];
    [list select:[list rows][1]]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    [page.parentViewController setOverrideTraitCollection:
        [UITraitCollection traitCollectionWithPreferredContentSizeCategory:
            category] forChildViewController:page];
    [page refresh];
    for (NSString *text in @[@"Connected",
        @"No connection confirmed yet",
        @"Unavailable · Retrying automatically",@"Connected"]) {
        NSMutableDictionary *server =
            [fixtureData[@"selected_server"] mutableCopy];
        server[@"status"] = text;
        fixtureData[@"selected_server"] = server;
        [fixtureSettings poll]; [page.tableView layoutIfNeeded];
        UITableViewCell *cell = [page.tableView cellForRowAtIndexPath:
            [NSIndexPath indexPathForRow:0 inSection:1]];
        UILabel *value = [self labelWithText:text inView:cell.contentView];
        XCTAssertNotNil(value);
        CGRect frame = [value convertRect:value.bounds
            toView:cell.contentView];
        XCTAssertGreaterThanOrEqual(CGRectGetMinY(frame),-0.5);
        XCTAssertLessThanOrEqual(CGRectGetMaxY(frame),
            cell.contentView.bounds.size.height + 0.5);
        CGSize needed = [value sizeThatFits:
            CGSizeMake(value.bounds.size.width,CGFLOAT_MAX)];
        XCTAssertGreaterThanOrEqual(value.bounds.size.height,
            needed.height - 1);
        XCTAssertEqual(value.lineBreakMode,NSLineBreakByWordWrapping);
    }
}
- (void)testStatusChangesResizeTheVisibleValueRow {
    [self checkStatusUpdatesAtSize:UIContentSizeCategoryLarge];
}
- (void)testStatusChangesFitAccessibilityText {
    [self checkStatusUpdatesAtSize:
        UIContentSizeCategoryAccessibilityExtraExtraExtraLarge];
}
- (void)testAppearanceSeparatesThemeAndChatBackgroundWithoutRowHints {
    fixtureData[@"palette"] = @[@{@"name":@"Blue",@"color":@0x1d4ed8}];
    [fixtureSettings poll];
    [fixtureSettings show:@"appearance"]; [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqual([page numberOfSectionsInTableView:page.tableView],2);
    XCTAssertEqualObjects([page tableView:page.tableView
        titleForHeaderInSection:0],@"Theme");
    XCTAssertEqualObjects([page tableView:page.tableView
        titleForHeaderInSection:1],@"Chat background");
    XCTAssertEqual([page tableView:page.tableView
        numberOfRowsInSection:0],3);
    fixtureData[@"busy"] = @YES;
    [fixtureSettings poll];
    UITableViewCell *color = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:1 inSection:1]];
    XCTAssertEqualObjects(color.textLabel.text,@"Blue");
    XCTAssertTrue(color.detailTextLabel.text.length == 0);
    XCTAssertFalse(color.userInteractionEnabled);
    XCTAssertTrue([[page tableView:page.tableView
        titleForFooterInSection:1] containsString:@"Waiting"]);
    [page.tableView layoutIfNeeded];
    UIListContentConfiguration *footer = (id)[page.tableView
        footerViewForSection:1].contentConfiguration;
    XCTAssertTrue([footer.text containsString:@"Waiting"]);
}
- (void)testOnionDetailsContainBridgeControlsAndOneProgressValue {
    fixtureData[@"tor_hint"] = @"Long explanatory hint";
    fixtureData[@"tor"] = @[@"Tor: connecting 92%",@"bridges: snowflake"];
    fixtureData[@"busy"] = @YES;
    [fixtureSettings poll];
    [fixtureSettings showServer:fixtureData[@"servers"][1][@"key"]];
    [self waitForNavigation];
    ImSettingsPage *page = (id)fixtureNavigation.topViewController;
    XCTAssertEqual([page numberOfSectionsInTableView:page.tableView],3);
    NSUInteger progressRows = 0;
    for (NSDictionary *row in [page rows])
        if ([row[@"id"] isEqual:@"settings-tor-status"]) progressRows++;
    XCTAssertEqual(progressRows,1u);
    for (NSDictionary *row in [page rows]) {
        XCTAssertNotEqualObjects(row[@"id"],@"settings-tor-hint");
        XCTAssertFalse([row[@"title"] containsString:@"bridges:"]);
    }
    UITableViewCell *add = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:4 inSection:1]];
    XCTAssertTrue(add.userInteractionEnabled);
    UITableViewCell *progress = [page.tableView cellForRowAtIndexPath:
        [NSIndexPath indexPathForRow:2 inSection:1]];
    XCTAssertEqualObjects(progress.detailTextLabel.text,
        @"Tor: connecting 92%");
    XCTAssertEqual(progress.selectionStyle,
        UITableViewCellSelectionStyleNone);
}
- (void)testDirectConnectionEntryReturnsToItsSource {
    [fixtureSettings close]; [self waitForNavigation];
    fixtureData[@"initial_connection"] = @YES;
    [fixtureSettings openSource:42]; [self waitForNavigation];
    NSArray *stack = fixtureNavigation.viewControllers;
    XCTAssertEqual(stack.count,2u);
    XCTAssertEqualObjects(((ImSettingsPage *)stack[1]).kind,@"connection");
    [fixtureNavigation popViewControllerAnimated:NO];
    XCTAssertEqual(fixtureNavigation.topViewController,stack[0]);
}
- (void)testAliasReturnKeepsTheEditOnStatusRefresh {
    ImSettingsPage *list = [self servers];
    [list select:[list rows][0]]; [self waitForNavigation];
    ImSettingsPage *detail = (id)fixtureNavigation.topViewController;
    UIButton *edit = [detail rows][0][@"edit_name"];
    XCTAssertNotNil(edit);
    [edit sendActionsForControlEvents:UIControlEventTouchUpInside];
    UITextField *field = nil;
    for (NSDictionary *row in [detail rows])
        if (row[@"field"]) field = row[@"field"];
    XCTAssertNotNil(field);
    field.text = @"Friends";
    NSMutableDictionary *server =
        [fixtureData[@"selected_server"] mutableCopy];
    server[@"status"] = @"Reconnecting…";
    fixtureData[@"selected_server"] = server;
    [fixtureSettings poll];
    XCTAssertEqualObjects(field.text,@"Friends");
    [detail textFieldShouldReturn:field];
    XCTAssertEqualObjects(fixtureData[@"last_server_request"][@"op"],
        @"server_alias");
    XCTAssertEqualObjects(fixtureData[@"last_server_request"][@"alias"],
        @"Friends");
}
@end
