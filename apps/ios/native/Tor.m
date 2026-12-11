#import "Tor.h"
#import <Foundation/Foundation.h>
#import <IPtProxy/IPtProxy.h>

static dispatch_queue_t transportQueue(void) {
    static dispatch_queue_t queue;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        queue = dispatch_queue_create("tnom.tor.transports", NULL);
    });
    return queue;
}

// Access these only on transportQueue, never on the UIKit thread.
static IPtProxyController *controller;
static NSString *directory;
static NSArray<NSString *> *running;
static uint64_t currentLease;
static uint64_t nextLease;

static void stopCurrent(void) {
    for (NSString *name in running)
        [controller stop:name];
    running = nil;
    currentLease = 0;
}

bool im_ios_tor_transports_start(const uint8_t *path, size_t length,
                                 uint8_t protocols, ImTorPorts *ports) {
    if (!ports)
        return false;
    *ports = (ImTorPorts){0};
    if (!path || !length || length > 4096 || memchr(path, 0, length) ||
        !protocols || (protocols & ~7) ||
        ((protocols & ImTorSnowflake) && protocols != ImTorSnowflake)) {
        return false;
    }
    @autoreleasepool {
        NSString *state =
            [[NSString alloc] initWithBytes:path
                                     length:length
                                   encoding:NSUTF8StringEncoding];
        if (!state.isAbsolutePath)
            return false;
        __block ImTorPorts result = {0};
        dispatch_sync(transportQueue(), ^{
            if (controller && ![state isEqualToString:directory])
                return;
            NSFileManager *files = NSFileManager.defaultManager;
            if (![files createDirectoryAtPath:state
                    withIntermediateDirectories:YES
                                     attributes:nil
                                          error:nil]) {
                return;
            }
            NSURL *url = [NSURL fileURLWithPath:state isDirectory:YES];
            if (![url setResourceValue:@YES
                                forKey:NSURLIsExcludedFromBackupKey
                                 error:nil])
                return;
            stopCurrent();
            if (!controller) {
                controller =
                    IPtProxyNewController(state, NO, NO, @"ERROR", nil);
                if (!controller)
                    return;
                directory = state;
            }
            NSMutableArray *started = [NSMutableArray new];
            NSArray *names = @[ @"snowflake", @"obfs4", @"webtunnel" ];
            uint16_t values[3] = {0};
            for (NSUInteger index = 0; index < names.count; index++) {
                if (!(protocols & (1 << index)))
                    continue;
                NSString *name = names[index];
                if (![controller start:name proxy:@"" error:nil]) {
                    for (NSString *old in started)
                        [controller stop:old];
                    return;
                }
                [started addObject:name];
                long port = [controller port:name];
                if (port <= 0 || port > UINT16_MAX) {
                    for (NSString *old in started)
                        [controller stop:old];
                    return;
                }
                values[index] = (uint16_t)port;
            }
            running = started;
            if (++nextLease == 0)
                ++nextLease;
            currentLease = nextLease;
            result = (ImTorPorts){currentLease, values[0], values[1],
                                  values[2]};
        });
        *ports = result;
        return result.lease != 0;
    }
}

void im_ios_tor_transports_stop(uint64_t lease) {
    if (!lease)
        return;
    @autoreleasepool {
        dispatch_sync(transportQueue(), ^{
            if (lease == currentLease)
                stopCurrent();
        });
    }
}
