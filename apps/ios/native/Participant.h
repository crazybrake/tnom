#import <UIKit/UIKit.h>

uint64_t im_ios_participant_open(uint64_t source);
size_t im_ios_participant_snapshot(uint64_t token, uint8_t *output,
                                  size_t capacity);
bool im_ios_participant_action(uint64_t token, uint32_t code,
                               const uint8_t *text, size_t length);
void im_ios_participant_close(uint64_t token);

@interface ImParticipant : NSObject <UINavigationControllerDelegate>
@property(nonatomic, readonly) BOOL isShowing;
- (instancetype)initWithNavigation:(UINavigationController *)navigation;
- (void)openSource:(uint64_t)source;
- (void)poll;
- (void)close;
@end
