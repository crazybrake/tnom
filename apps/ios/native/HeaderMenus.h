#import <UIKit/UIKit.h>
#import "MessageMenu.h"

typedef struct {
    float background[4], foreground[4];
} ImHeaderColors;
bool im_ios_header_colors(ImHeaderColors *colors);

size_t im_ios_header_menu(uint32_t slot, ImMessageTarget *target,
                          uint8_t *text, size_t capacity);
bool im_ios_header_action(uint64_t token, uint32_t action);

typedef struct {
    float x, y, width, height;
    float clipX, clipY, clipWidth, clipHeight;
    bool active;
} ImListSearchTarget;

size_t im_ios_list_search(ImListSearchTarget *target, uint8_t *text,
                          size_t capacity);
bool im_ios_list_search_edit(const uint8_t *text, size_t length,
                             uint32_t command);

@interface ImHeaderMenus : NSObject
@property(nonatomic, copy) void (^settingsOpen)(uint64_t);
@property(nonatomic, assign) void *gpuiWindow;
- (instancetype)initWithView:(UIView *)view;
- (void)poll;
- (void)suspend;
- (void)openToken:(uint64_t)token;
@end
