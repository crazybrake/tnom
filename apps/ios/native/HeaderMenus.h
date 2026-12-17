#import <UIKit/UIKit.h>
#import "MessageMenu.h"

size_t im_ios_header_menu(uint32_t slot, ImMessageTarget *target,
                          uint8_t *text, size_t capacity);
bool im_ios_header_action(uint64_t token, uint32_t action);

@interface ImHeaderMenus : NSObject
- (instancetype)initWithView:(UIView *)view;
- (void)poll;
- (void)suspend;
- (void)openToken:(uint64_t)token;
@end
