#import <XCTest/XCTest.h>
#import "../../native/Settings.h"
extern ImSettings *fixtureSettings;
extern UINavigationController *fixtureNavigation;
extern NSMutableDictionary *fixtureData;
void FixtureReset(void);

@interface ServersContractTests : XCTestCase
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
    [fixtureSettings close]; [self waitForNavigation];
    FixtureReset();
    [fixtureSettings openSource:42]; [self waitForNavigation];
}
- (void)tearDown {
    [fixtureSettings close]; [self waitForNavigation];
}
- (ImSettingsPage *)servers {
    [fixtureSettings show:@"connection"]; [self waitForNavigation];
    ImSettingsPage *connection = (id)fixtureNavigation.topViewController;
    for (NSDictionary *row in [connection rows])
        XCTAssertNil(row[@"server"]);
    [connection select:[connection rows][0]];
    [self waitForNavigation];
    ImSettingsPage *list = (id)fixtureNavigation.topViewController;
    XCTAssertEqualObjects(list.kind,@"servers");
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
- (void)testAliasReturnKeepsTheEditOnStatusRefresh {
    ImSettingsPage *list = [self servers];
    [list select:[list rows][0]]; [self waitForNavigation];
    ImSettingsPage *detail = (id)fixtureNavigation.topViewController;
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
