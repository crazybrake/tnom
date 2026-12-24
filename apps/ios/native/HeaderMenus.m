#import "HeaderMenus.h"
#import "Bridge.h"
#import <math.h>

@interface ImListSearchBar : UISearchBar
@end
@implementation ImListSearchBar
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *escape = [UIKeyCommand keyCommandWithInput:
        UIKeyInputEscape modifierFlags:0 action:@selector(cancelSearch:)];
    return [(super.keyCommands ?: @[]) arrayByAddingObject:escape];
}
- (void)cancelSearch:(UIKeyCommand *)command {
    [self.delegate searchBarCancelButtonClicked:self];
}
@end

// A native row forwards contacts to the existing list scroller too.
@interface ImSearchListButton : UIButton
@property(nonatomic, weak) ImHeaderMenus *owner;
@property(nonatomic) CGPoint pressStart;
@property(nonatomic) BOOL forwardingTouch;
@end
@implementation ImSearchListButton
- (BOOL)beginTrackingWithTouch:(UITouch *)touch
                    withEvent:(UIEvent *)event {
    self.pressStart = [touch locationInView:self.window];
    return [super beginTrackingWithTouch:touch withEvent:event];
}
- (BOOL)continueTrackingWithTouch:(UITouch *)touch
                       withEvent:(UIEvent *)event {
    CGPoint at = [touch locationInView:self.window];
    if (hypot(at.x - self.pressStart.x, at.y - self.pressStart.y) > 8)
        return NO;
    return [super continueTrackingWithTouch:touch withEvent:event];
}
- (void)forward:(NSSet<UITouch *> *)touches event:(UIEvent *)event {
    for (UITouch *touch in touches)
        gpui_ios_handle_touch(self.owner.gpuiWindow,
            (__bridge void *)touch, (__bridge void *)event);
}
- (void)touchesBegan:(NSSet<UITouch *> *)touches
          withEvent:(UIEvent *)event {
    self.forwardingTouch = YES;
    [self forward:touches event:event];
    [super touchesBegan:touches withEvent:event];
}
- (void)touchesMoved:(NSSet<UITouch *> *)touches
          withEvent:(UIEvent *)event {
    [self forward:touches event:event];
    [super touchesMoved:touches withEvent:event];
}
- (void)touchesEnded:(NSSet<UITouch *> *)touches
          withEvent:(UIEvent *)event {
    self.forwardingTouch = NO;
    [self forward:touches event:event];
    [super touchesEnded:touches withEvent:event];
    [self.owner poll];
}
- (void)touchesCancelled:(NSSet<UITouch *> *)touches
              withEvent:(UIEvent *)event {
    self.forwardingTouch = NO;
    [self forward:touches event:event];
    [super touchesCancelled:touches withEvent:event];
    [self.owner poll];
}
@end

@interface ImHeaderMenus () <UISearchBarDelegate> {
    UIButton *_buttons[2];
    uint64_t _tokens[2];
}
@property(nonatomic, weak) UIView *host;
@property(nonatomic, strong) UISearchBar *searchBar;
@property(nonatomic, strong) UIButton *searchClose;
@property(nonatomic, strong) UIButton *searchReveal;
@property(nonatomic, strong) UIView *searchRevealClip;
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
    if (slot == 1 && code == 5 && self.settingsOpen) {
        self.settingsOpen(token);
        [self clearSlot:index notify:NO];
        return;
    }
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
- (void)closeSearch {
    [self.searchBar resignFirstResponder];
    [self.searchBar removeFromSuperview];
    self.searchBar = nil;
    [self.searchClose removeFromSuperview];
    self.searchClose = nil;
    if (((ImSearchListButton *)self.searchReveal).forwardingTouch
        && self.gpuiWindow) {
        self.searchRevealClip.frame = CGRectZero;
        return;
    }
    [self.searchReveal removeFromSuperview];
    self.searchReveal = nil;
    [self.searchRevealClip removeFromSuperview];
    self.searchRevealClip = nil;
}
- (void)activateSearch:(UIButton *)sender {
    if (im_ios_list_search_edit(NULL, 0, 3)) [self poll];
}
- (void)pollSearch {
    ImListSearchTarget target = {0};
    size_t length = im_ios_list_search(&target, NULL, 0);
    if (!length || length > 65537 || !self.host.window) {
        [self closeSearch];
        return;
    }
    NSMutableData *data = [NSMutableData dataWithLength:length];
    if (im_ios_list_search(&target, data.mutableBytes, length) != length)
        return;
    NSString *text = [[NSString alloc] initWithBytes:data.bytes
        length:length - 1 encoding:NSUTF8StringEncoding];
    if (!text) return;
    if (!target.active) {
        if (self.searchBar) [self closeSearch];
        if (!self.searchReveal) {
            ImSearchListButton *button =
                [ImSearchListButton buttonWithType:UIButtonTypeSystem];
            button.owner = self;
            UIButtonConfiguration *style =
                [UIButtonConfiguration plainButtonConfiguration];
            style.title = @"Search chats";
            style.titleLineBreakMode = NSLineBreakByTruncatingTail;
            style.image = [UIImage systemImageNamed:@"magnifyingglass"];
            style.imagePadding = 8;
            style.baseForegroundColor = UIColor.secondaryLabelColor;
            UIBackgroundConfiguration *background = style.background;
            background.backgroundColor = UIColor.secondarySystemFillColor;
            background.cornerRadius = 10;
            style.background = background;
            button.configuration = style;
            button.titleLabel.numberOfLines = 1;
            button.contentHorizontalAlignment =
                UIControlContentHorizontalAlignmentLeading;
            button.accessibilityIdentifier = @"reveal-chat-list-search";
            button.accessibilityLabel = @"Search chats";
            [button addTarget:self action:@selector(activateSearch:)
                forControlEvents:UIControlEventPrimaryActionTriggered];
            self.searchReveal = button;
            self.searchRevealClip = [UIView new];
            self.searchRevealClip.clipsToBounds = YES;
            [self.searchRevealClip addSubview:button];
            [self.host addSubview:self.searchRevealClip];
        }
        CGRect row = CGRectMake(target.x, target.y,
            target.width, target.height);
        CGRect clip = CGRectIntersection(row, CGRectMake(
            target.clipX, target.clipY, target.clipWidth,
            target.clipHeight));
        if (CGRectIsNull(clip)) clip = CGRectZero;
        self.searchRevealClip.frame = clip;
        self.searchReveal.frame = CGRectOffset(row,
            -clip.origin.x, -clip.origin.y);
        return;
    }
    [self.searchReveal removeFromSuperview];
    self.searchReveal = nil;
    [self.searchRevealClip removeFromSuperview];
    self.searchRevealClip = nil;
    BOOL created = !self.searchBar;
    if (created) {
        UISearchBar *bar = [ImListSearchBar new];
        bar.searchBarStyle = UISearchBarStyleMinimal;
        bar.placeholder = @"Search chats";
        bar.showsCancelButton = NO;
        bar.delegate = self;
        bar.accessibilityIdentifier = @"native-chat-list-search";
        bar.searchTextField.returnKeyType = UIReturnKeySearch;
        self.searchBar = bar;
        [self.host addSubview:bar];
        UIButton *close = [UIButton buttonWithType:UIButtonTypeSystem];
        UIButtonConfiguration *style =
            [UIButtonConfiguration filledButtonConfiguration];
        style.image = [UIImage systemImageNamed:@"xmark"];
        style.preferredSymbolConfigurationForImage =
            [UIImageSymbolConfiguration configurationWithPointSize:20];
        style.cornerStyle = UIButtonConfigurationCornerStyleCapsule;
        style.contentInsets = NSDirectionalEdgeInsetsZero;
        close.configuration = style;
        close.accessibilityIdentifier = @"close-list-search";
        close.accessibilityLabel = @"Close search";
        [close addTarget:self action:@selector(closeSearchPressed:)
            forControlEvents:UIControlEventTouchUpInside];
        self.searchClose = close;
        [self.host addSubview:close];
    }
    CGFloat diameter = MIN(44, target.height);
    self.searchBar.frame = CGRectMake(target.x, target.y,
        MAX(0, target.width - diameter - 8), target.height);
    self.searchClose.frame = CGRectMake(
        target.x + target.width - diameter,
        target.y + (target.height - diameter) / 2, diameter, diameter);
    if (![self.searchBar.text isEqual:text]
        && !self.searchBar.searchTextField.markedTextRange)
        self.searchBar.text = text;
    if (created) [self.searchBar becomeFirstResponder];
}
- (void)closeSearchPressed:(UIButton *)sender {
    [self searchBarCancelButtonClicked:self.searchBar];
}
- (void)searchBar:(UISearchBar *)bar textDidChange:(NSString *)text {
    if (bar.searchTextField.markedTextRange) return;
    NSData *data = [text dataUsingEncoding:NSUTF8StringEncoding];
    im_ios_list_search_edit(data.bytes, data.length, 0);
}
- (void)searchBarCancelButtonClicked:(UISearchBar *)bar {
    im_ios_list_search_edit(NULL, 0, 1);
    [self closeSearch];
}
- (void)searchBarSearchButtonClicked:(UISearchBar *)bar {
    [bar resignFirstResponder];
    im_ios_list_search_edit(NULL, 0, 2);
}
- (void)poll {
    [self pollSearch];
    ImHeaderColors colors = {0};
    if (!im_ios_header_colors(&colors)) return;
    UIColor *background = [UIColor colorWithRed:colors.background[0]
        green:colors.background[1] blue:colors.background[2]
        alpha:colors.background[3]];
    UIColor *foreground = [UIColor colorWithRed:colors.foreground[0]
        green:colors.foreground[1] blue:colors.foreground[2]
        alpha:colors.foreground[3]];
    for (uint32_t slot = 1; slot <= 2; slot++) {
        NSUInteger index = slot - 1;
        ImMessageTarget target = {0};
        NSString *title;
        if (self.searchBar ||
            ![self readSlot:slot target:&target title:&title]) {
            [self clearSlot:index notify:YES];
            continue;
        }
        CGRect rect = CGRectMake(target.x, target.y,
                                  target.width, target.height);
        if (!_buttons[index]) {
            UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
            UIButtonConfiguration *style =
                [UIButtonConfiguration filledButtonConfiguration];
            style.image = [UIImage systemImageNamed:@"ellipsis"
                withConfiguration:[UIImageSymbolConfiguration
                    configurationWithPointSize:20
                    weight:UIImageSymbolWeightMedium]];
            style.baseForegroundColor = foreground;
            style.baseBackgroundColor = background;
            style.cornerStyle = UIButtonConfigurationCornerStyleCapsule;
            style.contentInsets = NSDirectionalEdgeInsetsZero;
            button.configuration = style;
            button.preferredMenuElementOrder =
                UIContextMenuConfigurationElementOrderFixed;
            button.showsMenuAsPrimaryAction = YES;
            button.accessibilityIdentifier = slot == 1
                ? @"header-menu-list" : @"header-menu-chat";
            button.accessibilityLabel = slot == 1
                ? @"Chat list actions" : @"Chat actions";
            _buttons[index] = button;
            [self.host addSubview:button];
        }
        UIButton *button = _buttons[index];
        if (![button.configuration.baseBackgroundColor isEqual:background]
            || ![button.configuration.baseForegroundColor
                isEqual:foreground]) {
            UIButtonConfiguration *style = [button.configuration copy];
            style.baseBackgroundColor = background;
            style.baseForegroundColor = foreground;
            button.configuration = style;
        }
        if (_tokens[index] != target.token ||
            !CGRectEqualToRect(button.frame, rect)) {
            [_buttons[index].contextMenuInteraction dismissMenu];
            if (_tokens[index]) im_ios_header_action(_tokens[index], 0);
            _tokens[index] = target.token;
            button.menu = [self menu:target slot:slot];
        }
        if (!CGRectEqualToRect(button.frame, rect)) button.frame = rect;
        BOOL enabled = (target.chatActions & ~target.disabledActions) != 0;
        if (button.enabled != enabled) button.enabled = enabled;
    }
}
- (void)openToken:(uint64_t)token {
    [self poll];
    [self presentToken:token];
}
- (void)presentToken:(uint64_t)token {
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
    [self closeSearch];
    for (NSUInteger index = 0; index < 2; index++)
        [self clearSlot:index notify:YES];
}
- (void)dealloc { [self suspend]; }
@end
