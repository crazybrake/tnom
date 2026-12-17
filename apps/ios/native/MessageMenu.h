#import <UIKit/UIKit.h>

typedef struct {
    float x, y, width, height;
    uint64_t token;
    bool canDelete;
    // kind: 0 message, 1 direct chat, 2 group, 3 member, 4 saved message, 5 header list.
    uint32_t chatActions, disabledActions, kind;
    bool leaveBlocked;
} ImMessageTarget;

size_t im_ios_message_menu(float x, float y, ImMessageTarget *target,
                           uint8_t *text, size_t capacity);
size_t im_ios_member_menu(uint64_t token, ImMessageTarget *target,
                           uint8_t *text, size_t capacity);
bool im_ios_message_menu_valid(uint64_t token);
bool im_ios_message_menu_action(uint64_t token, uint32_t action);

@interface ImMessageMenu : NSObject <UIContextMenuInteractionDelegate>
@property(nonatomic, strong, readonly)
    UIContextMenuInteraction *interaction;
- (instancetype)initWithView:(UIView *)view window:(void *)window;
@property(nonatomic, copy) void (^participantOpen)(uint64_t);
- (void)presentMember:(uint64_t)token;
- (void)validate;
- (void)dismiss;
@end
