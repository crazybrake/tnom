#import "../../native/Tor.h"
#import <XCTest/XCTest.h>
#import <arpa/inet.h>
#import <sys/socket.h>
#import <unistd.h>

static BOOL listening(uint16_t port) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in address = {0};
    address.sin_len = sizeof(address);
    address.sin_family = AF_INET;
    address.sin_port = htons(port);
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int result = connect(fd, (struct sockaddr *)&address, sizeof(address));
    close(fd);
    return result == 0;
}

static NSString *fixtureDirectory;

@interface TorTests : XCTestCase
@property(nonatomic, strong) NSString *directory;
@property(nonatomic) ImTorPorts active;
@end
@implementation TorTests
+ (void)setUp {
    fixtureDirectory = [NSTemporaryDirectory()
        stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
}
- (void)setUp {
    self.directory = fixtureDirectory;
    self.active = (ImTorPorts){0};
}
- (void)tearDown {
    im_ios_tor_transports_stop(self.active.lease);
    [NSFileManager.defaultManager removeItemAtPath:self.directory
                                             error:nil];
}
- (ImTorPorts)start:(uint8_t)protocols {
    NSData *path = [self.directory dataUsingEncoding:NSUTF8StringEncoding];
    ImTorPorts ports = {0};
    XCTAssertTrue(im_ios_tor_transports_start(path.bytes, path.length,
                                              protocols, &ports));
    self.active = ports;
    return ports;
}
- (void)testSnowflakeStartsLocallyAndStops {
    ImTorPorts ports = [self start:ImTorSnowflake];
    XCTAssertNotEqual(ports.lease, 0);
    XCTAssertTrue(listening(ports.snowflake));
    XCTAssertEqual(ports.obfs4, 0);
    XCTAssertEqual(ports.webtunnel, 0);
    XCTAssertFalse([NSFileManager.defaultManager
        fileExistsAtPath:[self.directory
                             stringByAppendingPathComponent:@"ipt.log"]]);
    im_ios_tor_transports_stop(ports.lease);
    XCTAssertFalse(listening(ports.snowflake));
    im_ios_tor_transports_stop(ports.lease);
}
- (void)testOwnTransportsUseSeparateLocalPorts {
    ImTorPorts ports = [self start:ImTorObfs4 | ImTorWebtunnel];
    XCTAssertTrue(listening(ports.obfs4));
    XCTAssertTrue(listening(ports.webtunnel));
    XCTAssertNotEqual(ports.obfs4, ports.webtunnel);
    XCTAssertEqual(ports.snowflake, 0);
    im_ios_tor_transports_stop(ports.lease);
    XCTAssertFalse(listening(ports.obfs4));
    XCTAssertFalse(listening(ports.webtunnel));
}
- (void)testAnOldLeaseCannotStopItsReplacement {
    ImTorPorts old = [self start:ImTorSnowflake];
    ImTorPorts next = [self start:ImTorSnowflake];
    XCTAssertNotEqual(old.lease, next.lease);
    im_ios_tor_transports_stop(old.lease);
    XCTAssertTrue(listening(next.snowflake));
}
- (void)testInvalidInputCreatesNoListenerOrState {
    NSData *path = [self.directory dataUsingEncoding:NSUTF8StringEncoding];
    ImTorPorts ports = {0};
    for (NSNumber *flags in @[ @0, @8, @3 ]) {
        XCTAssertFalse(im_ios_tor_transports_start(
            path.bytes, path.length, flags.unsignedCharValue, &ports));
        XCTAssertEqual(ports.lease, 0);
    }
    XCTAssertFalse(
        [NSFileManager.defaultManager fileExistsAtPath:self.directory]);
}
- (void)testAnotherStateDirectoryIsRefusedWithoutStoppingCurrent {
    ImTorPorts current = [self start:ImTorSnowflake];
    NSString *other = [self.directory stringByAppendingString:@"-other"];
    NSData *path = [other dataUsingEncoding:NSUTF8StringEncoding];
    ImTorPorts rejected = {0};
    XCTAssertFalse(im_ios_tor_transports_start(path.bytes, path.length,
        ImTorSnowflake, &rejected));
    XCTAssertEqual(rejected.lease, 0);
    XCTAssertTrue(listening(current.snowflake));
    XCTAssertFalse([NSFileManager.defaultManager fileExistsAtPath:other]);
}
- (void)testAFileCannotBeUsedAsTransportState {
    [@"fixture" writeToFile:self.directory
                 atomically:YES
                   encoding:NSUTF8StringEncoding
                      error:nil];
    NSData *path = [self.directory dataUsingEncoding:NSUTF8StringEncoding];
    ImTorPorts ports = {0};
    XCTAssertFalse(im_ios_tor_transports_start(path.bytes, path.length,
                                               ImTorSnowflake, &ports));
    XCTAssertEqual(ports.lease, 0);
}
@end
