#import "MessageMenu.h"
#import "Bridge.h"

@class ImMemberMenuControl;

@interface ImMessageMenu ()
@property(nonatomic, weak) UIView *host;
@property(nonatomic, strong, readwrite)
    UIContextMenuInteraction *interaction;
@property(nonatomic, assign) uint64_t token;
@property(nonatomic, assign) BOOL canDelete;
@property(nonatomic, assign) uint32_t chatActions;
@property(nonatomic, assign) uint32_t disabledActions;
@property(nonatomic, assign) uint32_t kind;
@property(nonatomic, assign) BOOL leaveBlocked;
@property(nonatomic, strong) UIView *source;
@property(nonatomic, strong) UITargetedPreview *preview;
@property(nonatomic, assign) CGSize hostSize;
@property(nonatomic, strong) NSDictionary *memberData;
@property(nonatomic, strong) ImMemberMenuControl *control;
@property(nonatomic, strong) UIContextMenuConfiguration *configuration;
@property(nonatomic, strong) UIAlertController *fallback;
- (UITargetedPreview *)previewForToken:(uint64_t)token;
- (BOOL)hasToken:(uint64_t)token;
- (void)clear;
@end

// A public primary-action context control for a sender-name tap.
@interface ImMemberMenuControl : UIControl
@property(nonatomic, weak) ImMessageMenu *owner;
@end
@implementation ImMemberMenuControl
- (UIContextMenuConfiguration *)contextMenuInteraction:
    (UIContextMenuInteraction *)interaction
    configurationForMenuAtLocation:(CGPoint)location {
    return [self.owner hasToken:self.owner.token]
        ? self.owner.configuration : nil;
}
- (UITargetedPreview *)contextMenuInteraction:
    (UIContextMenuInteraction *)interaction
    previewForHighlightingMenuWithConfiguration:
    (UIContextMenuConfiguration *)configuration {
    return [self.owner previewForToken:self.owner.token];
}
- (UITargetedPreview *)contextMenuInteraction:
    (UIContextMenuInteraction *)interaction
    previewForDismissingMenuWithConfiguration:
    (UIContextMenuConfiguration *)configuration {
    return [self.owner previewForToken:self.owner.token];
}
- (void)contextMenuInteraction:(UIContextMenuInteraction *)interaction
    willEndForConfiguration:(UIContextMenuConfiguration *)configuration
    animator:(id<UIContextMenuInteractionAnimating>)animator {
    [self.owner contextMenuInteraction:interaction
        willEndForConfiguration:configuration animator:animator];
}
@end

@implementation ImMessageMenu
- (instancetype)initWithView:(UIView *)view window:(void *)window {
    self = [super init];
    if (self) {
        self.host = view;
        self.interaction = [[UIContextMenuInteraction alloc]
            initWithDelegate:self];
        [view addInteraction:self.interaction];
    }
    return self;
}
- (BOOL)hasToken:(uint64_t)token {
    return token != 0 && token == self.token
        && im_ios_message_menu_valid(token);
}
- (UITargetedPreview *)previewForToken:(uint64_t)token {
    return [self hasToken:token] ? self.preview : nil;
}
- (void)choose:(uint32_t)action token:(uint64_t)token {
    if (![self hasToken:token]) return;
    im_ios_message_menu_action(token, action);
    [self dismiss];
}
- (UIMenu *)menuForToken:(uint64_t)token {
    if (![self hasToken:token]) return [UIMenu menuWithChildren:@[]];
    __weak ImMessageMenu *weakSelf = self;
    if (self.kind == 3) {
        NSArray *titles = @[@"", @"Verify", @"Set Alias", @"Remove Alias",
            @"Make Owner", @"Make Admin", @"Make Member", @"Make Reader",
            @"Remove", @"Ask for access", @"Invite to my server",
            @"More…"];
        NSArray *icons = @[@"", @"checkmark.shield", @"pencil",
            @"arrow.uturn.backward", @"crown",
            @"person.badge.shield.checkmark", @"person", @"eye", @"trash",
            @"key", @"server.rack", @"info.circle"];
        NSDictionary *reasons = self.memberData[@"reasons"];
        NSMutableArray<UIMenuElement *> *items = [NSMutableArray new];
        for (uint32_t code = 1; code <= 11; code++) {
            if (!(self.chatActions & (1u << code))) continue;
            NSString *identifier = [NSString stringWithFormat:@"%u", code];
            UIAction *item = [UIAction actionWithTitle:titles[code]
                image:[UIImage systemImageNamed:icons[code]]
                identifier:identifier
                handler:^(__unused UIAction *action) {
                    [weakSelf choose:code token:token];
                }];
            UIMenuElementAttributes attributes = code == 8
                ? UIMenuElementAttributesDestructive : 0;
            if (self.disabledActions & (1u << code)) {
                attributes |= UIMenuElementAttributesDisabled;
                NSString *reason = reasons[identifier];
                if ([reason isKindOfClass:NSString.class])
                    item.subtitle = reason;
            }
            item.attributes = attributes;
            [items addObject:item];
        }
        return [UIMenu menuWithTitle:self.memberData[@"title"] ?: @""
            children:items];
    }
    if (self.kind == 1 || self.kind == 2) {
        NSArray *titles = @[@"", @"Info", @"Invite",
            @"Invite to my server", @"Rename…", @"Rename group",
            @"Reset Name",
            self.kind == 2 ? @"Leave group" : @"Delete chat"];
        NSArray *icons = @[@"", @"info.circle", @"person.badge.plus",
            @"server.rack", @"square.and.pencil", @"square.and.pencil",
            @"arrow.uturn.backward", @"trash"];
        NSMutableArray<UIMenuElement *> *items = [NSMutableArray new];
        for (uint32_t code = 1; code <= 7; code++) {
            if (!(self.chatActions & (1u << code))) continue;
            UIAction *item = [UIAction actionWithTitle:titles[code]
                image:[UIImage systemImageNamed:icons[code]]
                identifier:nil handler:^(__unused UIAction *action) {
                    [weakSelf choose:code token:token];
                }];
            UIMenuElementAttributes attributes = 0;
            if (code == 7) {
                attributes |= UIMenuElementAttributesDestructive;
                if (self.leaveBlocked) {
                    item.subtitle = @"Transfer ownership before leaving";
                }
            }
            if (self.disabledActions & (1u << code)) {
                attributes |= UIMenuElementAttributesDisabled;
            }
            item.attributes = attributes;
            [items addObject:item];
        }
        return [UIMenu menuWithChildren:items];
    }
    UIAction *copy = [UIAction actionWithTitle:@"Copy"
        image:[UIImage systemImageNamed:@"doc.on.doc"] identifier:nil
        handler:^(__unused UIAction *action) {
            [weakSelf choose:1 token:token];
        }];
    NSMutableArray<UIMenuElement *> *items =
        [NSMutableArray arrayWithObject:copy];
    if (self.canDelete) {
        UIAction *remove = [UIAction actionWithTitle:(self.kind == 4 ? @"Delete" : @"Delete for all")
            image:[UIImage systemImageNamed:@"trash"] identifier:nil
            handler:^(__unused UIAction *action) {
                [weakSelf choose:2 token:token];
            }];
        remove.attributes = UIMenuElementAttributesDestructive;
        [items addObject:remove];
    }
    return [UIMenu menuWithChildren:items];
}
- (UIContextMenuConfiguration *)contextMenuInteraction:
    (UIContextMenuInteraction *)interaction
    configurationForMenuAtLocation:(CGPoint)location {
    [self clear];
    if (!self.host.window) return nil;
    ImMessageTarget target = {0};
    size_t length = im_ios_message_menu(location.x, location.y,
                                        &target, NULL, 0);
    // Bound message text and chat labels at the native ABI.
    if (length == 0 || length > 1024 * 1024) return nil;
    NSMutableData *data = [NSMutableData dataWithLength:length];
    size_t copied = im_ios_message_menu(location.x, location.y,
        &target, data.mutableBytes, data.length);
    if (copied == 0 || copied > data.length) return nil;
    NSString *text = [[NSString alloc] initWithBytes:data.bytes
        length:copied encoding:NSUTF8StringEncoding];
    if (!text || target.token == 0) return nil;
    if (target.kind == 3 && self.participantOpen) {
        self.participantOpen(target.token);
        return nil;
    }
    return [self configurationWithTarget:target text:text];
}
- (UIContextMenuConfiguration *)configurationWithTarget:
    (ImMessageTarget)target text:(NSString *)text {
    NSString *label = text;
    if (target.kind == 3) {
        id payload = [NSJSONSerialization JSONObjectWithData:
            [text dataUsingEncoding:NSUTF8StringEncoding]
            options:0 error:NULL];
        if (![payload isKindOfClass:NSDictionary.class]
            || ![payload[@"name"] isKindOfClass:NSString.class]
            || ![payload[@"title"] isKindOfClass:NSString.class]
            || ![payload[@"reasons"] isKindOfClass:NSDictionary.class])
            return nil;
        self.memberData = payload;
        label = payload[@"name"];
    }
    CGRect rect = CGRectIntersection(self.host.bounds,
        CGRectMake(target.x, target.y, target.width, target.height));
    if (CGRectIsEmpty(rect) || CGRectIsNull(rect)) return nil;
    if (target.kind >= 1 && target.kind <= 3) {
        UIEdgeInsets safe = self.host.safeAreaInsets;
        CGFloat available = self.host.bounds.size.width
            - safe.left - safe.right;
        CGFloat limit = MIN(340, MAX(1, available - 32));
        if (self.host.bounds.size.width > self.host.bounds.size.height) {
            limit = MIN(limit, MAX(1, (available - 64) / 2));
        }
        // Keep the leading row content at its original pixel scale.
        rect.size.width = MIN(rect.size.width, limit);
    }
    self.token = target.token;
    self.canDelete = target.canDelete;
    self.chatActions = target.chatActions;
    self.disabledActions = target.disabledActions;
    self.kind = target.kind;
    self.leaveBlocked = target.leaveBlocked;
    self.hostSize = self.host.bounds.size;
    // The compositor snapshot keeps the source content's appearance.
    UIView *source = [self.host resizableSnapshotViewFromRect:rect
        afterScreenUpdates:NO withCapInsets:UIEdgeInsetsZero];
    if (!source) {
        [self clear];
        return nil;
    }
    source.frame = rect;
    source.userInteractionEnabled = NO;
    source.accessibilityLabel = label;
    source.isAccessibilityElement = YES;
    source.layer.cornerRadius = 14;
    source.layer.cornerCurve = kCACornerCurveContinuous;
    source.clipsToBounds = YES;
    self.source = source;
    [self.host addSubview:source];
    UIPreviewParameters *parameters = [UIPreviewParameters new];
    parameters.backgroundColor = UIColor.clearColor;
    parameters.visiblePath = [UIBezierPath
        bezierPathWithRoundedRect:source.bounds cornerRadius:14];
    self.preview = [[UITargetedPreview alloc] initWithView:source
                                             parameters:parameters];
    uint64_t token = self.token;
    __weak ImMessageMenu *weakSelf = self;
    self.configuration = [UIContextMenuConfiguration
        configurationWithIdentifier:@(token)
        previewProvider:nil
        actionProvider:^UIMenu *(NSArray<UIMenuElement *> *suggested) {
            return [weakSelf menuForToken:token];
        }];
    return self.configuration;
}
- (void)presentMember:(uint64_t)token {
    [self dismiss];
    if (!self.host.window) return;
    ImMessageTarget target = {0};
    size_t length = im_ios_member_menu(token, &target, NULL, 0);
    if (!length || length > 1024 * 1024) return;
    NSMutableData *data = [NSMutableData dataWithLength:length];
    size_t copied = im_ios_member_menu(token, &target,
        data.mutableBytes, data.length);
    if (!copied || copied > data.length || target.token != token) return;
    NSString *text = [[NSString alloc] initWithBytes:data.bytes
        length:copied encoding:NSUTF8StringEncoding];
    if (!text || ![self configurationWithTarget:target text:text]) return;
    if (@available(iOS 17.4, *)) {
        ImMemberMenuControl *control = [[ImMemberMenuControl alloc]
            initWithFrame:CGRectMake(target.x, target.y,
                target.width, target.height)];
        control.owner = self;
        control.contextMenuInteractionEnabled = YES;
        control.showsMenuAsPrimaryAction = YES;
        self.control = control;
        [self.host addSubview:control];
        [control performPrimaryAction];
    } else {
        // Public native fallback for the supported iOS 17.0–17.3 range.
        UIMenu *menu = [self menuForToken:token];
        UIAlertController *alert = [UIAlertController
            alertControllerWithTitle:menu.title message:nil
            preferredStyle:UIAlertControllerStyleActionSheet];
        __weak ImMessageMenu *weakSelf = self;
        for (UIAction *item in menu.children) {
            uint32_t code = item.identifier.intValue;
            NSString *title = item.subtitle.length
                ? [NSString stringWithFormat:@"%@ (%@)",
                    item.title, item.subtitle] : item.title;
            UIAlertAction *action = [UIAlertAction actionWithTitle:title
                style:code == 8 ? UIAlertActionStyleDestructive
                    : UIAlertActionStyleDefault
                handler:^(__unused UIAlertAction *chosen) {
                    [weakSelf choose:code token:token];
                }];
            action.enabled = !(item.attributes
                & UIMenuElementAttributesDisabled);
            [alert addAction:action];
        }
        [alert addAction:[UIAlertAction actionWithTitle:@"Cancel"
            style:UIAlertActionStyleCancel
            handler:^(__unused UIAlertAction *action) {
                [weakSelf dismiss];
            }]];
        alert.popoverPresentationController.sourceView = self.host;
        alert.popoverPresentationController.sourceRect = self.source.frame;
        self.fallback = alert;
        [self.host.window.rootViewController presentViewController:alert
            animated:YES completion:nil];
    }
}
- (UITargetedPreview *)contextMenuInteraction:
    (UIContextMenuInteraction *)interaction
    previewForHighlightingMenuWithConfiguration:
    (UIContextMenuConfiguration *)configuration {
    return [self previewForToken:[(NSNumber *)configuration.identifier
        unsignedLongLongValue]];
}
- (UITargetedPreview *)contextMenuInteraction:
    (UIContextMenuInteraction *)interaction
    previewForDismissingMenuWithConfiguration:
    (UIContextMenuConfiguration *)configuration {
    return [self previewForToken:[(NSNumber *)configuration.identifier
        unsignedLongLongValue]];
}
- (void)contextMenuInteraction:(UIContextMenuInteraction *)interaction
    willEndForConfiguration:(UIContextMenuConfiguration *)configuration
    animator:(id<UIContextMenuInteractionAnimating>)animator {
    uint64_t token = [(NSNumber *)configuration.identifier
        unsignedLongLongValue];
    __weak ImMessageMenu *weakSelf = self;
    void (^clear)(void) = ^{
        if (weakSelf.token == token) [weakSelf clear];
    };
    if (animator) [animator addCompletion:clear];
    else clear();
}
- (void)clear {
    uint64_t token = self.token;
    self.token = 0;
    self.preview.view.hidden = YES;
    self.source.hidden = YES;
    [self.source removeFromSuperview];
    self.source = nil;
    self.preview = nil;
    [self.control removeFromSuperview];
    self.control = nil;
    self.configuration = nil;
    self.memberData = nil;
    [self.fallback dismissViewControllerAnimated:NO completion:nil];
    self.fallback = nil;
    if (token) im_ios_message_menu_action(token, 0);
}
- (void)dismiss {
    [self.control.contextMenuInteraction dismissMenu];
    [self.interaction dismissMenu];
    [self clear];
}
- (void)validate {
    if (self.token && (![self hasToken:self.token]
        || !CGSizeEqualToSize(self.hostSize, self.host.bounds.size))) {
        [self dismiss];
    }
}
- (void)dealloc {
    [self.source removeFromSuperview];
    [self.host removeInteraction:self.interaction];
}
@end
