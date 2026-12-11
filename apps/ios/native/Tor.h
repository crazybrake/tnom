#ifndef IM_IOS_TOR_H
#define IM_IOS_TOR_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// The layout matches im-tor's in-process transport ABI.
typedef struct {
    uint64_t lease;
    uint16_t snowflake;
    uint16_t obfs4;
    uint16_t webtunnel;
} ImTorPorts;

enum { ImTorSnowflake = 1, ImTorObfs4 = 2, ImTorWebtunnel = 4 };
bool im_ios_tor_transports_start(const uint8_t *path, size_t length,
                                 uint8_t protocols, ImTorPorts *ports);
void im_ios_tor_transports_stop(uint64_t lease);
#endif
