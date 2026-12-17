#import "HeaderMenus.h"
#import <math.h>

@interface ImHeaderMenus () {
    UIButton *_buttons[2];
    uint64_t _tokens[2];
}
@property(nonatomic, weak) UIView *host;
@end

@implementation ImHeaderMenus
- (instancetype)initWithView:(UIView *)view {
    self = [super init];
    if (self) self.host = view;
    return self;
}
- (BOOL)readSlot:(uint32_t)slot target:(ImMessageTarget *)target
          title:(NSString **)title {
    if (!self.host.window) return NO;
    size_t length = im_ios_header_menu(slot, target, NULL, 0);
    if (!length || length > 1024 * 1024) return NO;
    NSMutableData *data = [NSMutableData dataWithLength:length];
    size_t copied = im_ios_header_menu(slot, target, data.mutableBytes,
                                       data.length);
    if (copied != length || !target->token) return NO;
    if ((slot == 1 && target->kind != 5) ||
        (slot == 2 && target->kind != 1 && target->kind != 2)) return NO;
    if (!isfinite(target->x) || !isfinite(target->y) ||
        !isfinite(target->width) || !isfinite(target->height) ||
        target->width <= 0 || target->height <= 0) return NO;
    CGRect rect = CGRectMake(target->x, target->y,
                             target->width, target->height);
    if (!CGRectContainsRect(self.host.bounds, rect)) return NO;
    *title = [[NSString alloc] initWithData:data
                                 encoding:NSUTF8StringEncoding];
    return *title != nil;
}
- (void)clearSlot:(NSUInteger)index notify:(BOOL)notify {
    uint64_t token = _tokens[index];
    [_buttons[index].contextMenuInteraction dismissMenu];
    _buttons[index].menu = nil;
    [_buttons[index] removeFromSuperview];
    _buttons[index] = nil;
    _tokens[index] = 0;
    if (notify && token) im_ios_header_action(token, 0);
}
- (void)choose:(uint32_t)code token:(uint64_t)token
          slot:(uint32_t)slot {
    NSUInteger index = slot - 1;
    if (_tokens[index] != token) return;
    BOOL applied = im_ios_header_action(token, code);
    [self clearSlot:index notify:NO];
    if (!applied && slot == 1 && code == 4) {
        ImMessageTarget current = {0};
        NSString *title;
        if (![self readSlot:1 target:&current title:&title]) return;
        UIAlertController *alert = [UIAlertController
            alertControllerWithTitle:@"No invitation code"
            message:@"Copy a valid invitation code, then try again."
            preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction actionWithTitle:@"OK"
            style:UIAlertActionStyleCancel handler:nil]];
        [self.host.window.rootViewController presentViewController:alert
            animated:YES completion:nil];
    }
}
- (UIMenu *)menu:(ImMessageTarget)target slot:(uint32_t)slot {
    NSArray<NSString *> *titles;
    NSArray<NSString *> *icons;
    uint32_t last;
    if (slot == 1) {
        titles = @[@"", @"Create group", @"Invite someone",
                   @"Saved messages", @"Paste the code", @"Settings"];
        icons = @[@"", @"person.3", @"person.badge.plus", @"bookmark",
                  @"doc.on.clipboard", @"gearshape"];
        last = 5;
    } else {
        titles = @[@"", @"Info", @"Invite", @"Invite to my server",
                   @"Rename…", @"Rename group", @"Reset Name",
                   target.kind == 2 ? @"Leave group" : @"Delete chat"];
        icons = @[@"", @"info.circle", @"person.badge.plus",
                  @"server.rack", @"square.and.pencil", @"square.and.pencil",
                  @"arrow.uturn.backward", @"trash"];
        last = 7;
    }
    __weak ImHeaderMenus *weakSelf = self;
    NSMutableArray<UIMenuElement *> *items = [NSMutableArray new];
    for (uint32_t code = 1; code <= last; code++) {
        if (!(target.chatActions & (1u << code))) continue;
        UIAction *item = [UIAction actionWithTitle:titles[code]
            image:[UIImage systemImageNamed:icons[code]]
            identifier:[NSString stringWithFormat:@"%u", code]
            handler:^(__unused UIAction *chosen) {
                [weakSelf choose:code token:target.token slot:slot];
            }];
        UIMenuElementAttributes attributes = 0;
        if (target.disabledActions & (1u << code))
            attributes |= UIMenuElementAttributesDisabled;
        if (slot == 2 && code == 7) {
            attributes |= UIMenuElementAttributesDestructive;
            if (target.leaveBlocked)
                item.subtitle = @"Transfer ownership before leaving";
        }
        item.attributes = attributes;
        [items addObject:item];
    }
    return [UIMenu menuWithChildren:items];
}
- (void)poll {
    for (uint32_t slot = 1; slot <= 2; slot++) {
        NSUInteger index = slot - 1;
        ImMessageTarget target = {0};
        NSString *title;
        if (![self readSlot:slot target:&target title:&title]) {
            [self clearSlot:index notify:YES];
            continue;
        }
        CGRect rect = CGRectMake(target.x, target.y,
                                  target.width, target.height);
        if (!_buttons[index]) {
            UIButton *button = [UIButton buttonWithType:UIButtonTypeCustom];
            button.showsMenuAsPrimaryAction = YES;
            button.accessibilityIdentifier = slot == 1
                ? @"header-menu-list" : @"header-menu-chat";
            button.accessibilityLabel = slot == 1
                ? @"Chat list actions" : @"Chat actions";
            _buttons[index] = button;
            [self.host addSubview:button];
        }
        UIButton *button = _buttons[index];
        if (_tokens[index] != target.token ||
            !CGRectEqualToRect(button.frame, rect)) {
            [button.contextMenuInteraction dismissMenu];
            if (_tokens[index]) im_ios_header_action(_tokens[index], 0);
            _tokens[index] = target.token;
            button.menu = [self menu:target slot:slot];
        }
        button.frame = rect;
        button.enabled = (target.chatActions & ~target.disabledActions) != 0;
    }
}
- (void)openToken:(uint64_t)token {
    [self poll];
    for (NSUInteger index = 0; index < 2; index++) {
        if (!token || _tokens[index] != token || !_buttons[index].enabled)
            continue;
        UIButton *button = _buttons[index];
        if (@available(iOS 17.4, *)) {
            [button performPrimaryAction];
        } else {
            UIAlertController *alert = [UIAlertController
                alertControllerWithTitle:nil message:nil
                preferredStyle:UIAlertControllerStyleActionSheet];
            for (UIAction *item in button.menu.children) {
                uint32_t code = item.identifier.intValue;
                UIAlertActionStyle style =
                    (item.attributes & UIMenuElementAttributesDestructive)
                        ? UIAlertActionStyleDestructive
                        : UIAlertActionStyleDefault;
                UIAlertAction *action = [UIAlertAction
                    actionWithTitle:item.title style:style
                    handler:^(__unused UIAlertAction *chosen) {
                        [self choose:code token:token slot:(uint32_t)index + 1];
                    }];
                action.enabled = !(item.attributes & UIMenuElementAttributesDisabled);
                [alert addAction:action];
            }
            [alert addAction:[UIAlertAction actionWithTitle:@"Cancel"
                style:UIAlertActionStyleCancel handler:nil]];
            alert.popoverPresentationController.sourceView = button;
            alert.popoverPresentationController.sourceRect = button.bounds;
            [self.host.window.rootViewController presentViewController:alert
                animated:YES completion:nil];
        }
        return;
    }
}
- (void)suspend {
    for (NSUInteger index = 0; index < 2; index++)
        [self clearSlot:index notify:YES];
}
- (void)dealloc { [self suspend]; }
@end
