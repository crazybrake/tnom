#import "MessageMenu.h"
#import "Bridge.h"

@interface ImMessageMenu ()
@property(nonatomic, weak) UIView *host;
@property(nonatomic, assign) void *gpuiWindow;
@property(nonatomic, strong, readwrite)
    UIContextMenuInteraction *interaction;
@property(nonatomic, assign) uint64_t token;
@property(nonatomic, assign) BOOL canDelete;
@property(nonatomic, strong) UIView *source;
@property(nonatomic, strong) UITargetedPreview *preview;
@property(nonatomic, assign) CGSize hostSize;
@end

@implementation ImMessageMenu
- (instancetype)initWithView:(UIView *)view window:(void *)window {
    self = [super init];
    if (self) {
        self.host = view;
        self.gpuiWindow = window;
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
    UIAction *copy = [UIAction actionWithTitle:@"Copy"
        image:[UIImage systemImageNamed:@"doc.on.doc"] identifier:nil
        handler:^(__unused UIAction *action) {
            [weakSelf choose:1 token:token];
        }];
    NSMutableArray<UIMenuElement *> *items =
        [NSMutableArray arrayWithObject:copy];
    if (self.canDelete) {
        UIAction *remove = [UIAction actionWithTitle:@"Delete for all"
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
    // The Rust message limit is smaller; bound the allocation at the ABI.
    if (length == 0 || length > 1024 * 1024) return nil;
    NSMutableData *data = [NSMutableData dataWithLength:length];
    size_t copied = im_ios_message_menu(location.x, location.y,
        &target, data.mutableBytes, data.length);
    if (copied == 0 || copied > data.length) return nil;
    NSString *text = [[NSString alloc] initWithBytes:data.bytes
        length:copied encoding:NSUTF8StringEncoding];
    if (!text || target.token == 0) return nil;
    CGRect rect = CGRectIntersection(self.host.bounds,
        CGRectMake(target.x, target.y, target.width, target.height));
    if (CGRectIsEmpty(rect) || CGRectIsNull(rect)) return nil;
    self.token = target.token;
    self.canDelete = target.canDelete;
    self.hostSize = self.host.bounds.size;
    // The compositor snapshot keeps the source bubble's exact appearance.
    UIView *source = [self.host resizableSnapshotViewFromRect:rect
        afterScreenUpdates:NO withCapInsets:UIEdgeInsetsZero];
    if (!source) {
        [self clear];
        return nil;
    }
    source.frame = rect;
    source.userInteractionEnabled = NO;
    source.accessibilityLabel = text;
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
    return [UIContextMenuConfiguration
        configurationWithIdentifier:@(token)
        previewProvider:nil
        actionProvider:^UIMenu *(NSArray<UIMenuElement *> *suggested) {
            return [weakSelf menuForToken:token];
        }];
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
    willDisplayMenuForConfiguration:
    (UIContextMenuConfiguration *)configuration
    animator:(id<UIContextMenuInteractionAnimating>)animator {
    if (self.gpuiWindow) gpui_ios_hide_keyboard(self.gpuiWindow);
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
    if (token) im_ios_message_menu_action(token, 0);
}
- (void)dismiss {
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
