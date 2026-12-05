#import "../../native/ScreenMask.h"
NSUInteger maskProfileCalls;
NSData *lastMaskProfile;
void im_ios_mask_profile(const ImScreenBand *bands, size_t count,
                         float width, float height) {
    maskProfileCalls++;
    lastMaskProfile = [NSData dataWithBytes:bands
        length:count * sizeof(ImScreenBand)];
}
