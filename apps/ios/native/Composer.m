#import "Composer.h"
#import "Bridge.h"
#import <math.h>

@interface ImComposer ()
@property(nonatomic, weak) UIView *host;
@property(nonatomic, assign) void *gpuiWindow;
@property(nonatomic, strong, readwrite) UITextView *input;
@property(nonatomic, strong) UILabel *placeholder;
@property(nonatomic, strong) UIButton *sendButton;
@property(nonatomic) uint64_t sendToken;
@property(nonatomic) uint64_t sendRevision;
@property(nonatomic, assign) ImComposerTarget target;
@property(nonatomic, assign) uint64_t sequence;
@property(nonatomic, assign) uint64_t focusRequest;
@property(nonatomic, assign) uint64_t dismissRequest;
@property(nonatomic, assign) uint64_t sendRequest;
@property(nonatomic, assign) BOOL updating;
@property(nonatomic, assign) BOOL measureDirty;
@property(nonatomic, assign) BOOL restoreFocus;
@property(nonatomic, assign) BOOL keyboardInput;
@property(nonatomic, assign) BOOL cleared;
- (BOOL)allowPaste:(NSString *)text;
- (void)history:(BOOL)older;
- (void)tab:(BOOL)backward;
@end

@interface ImComposerText : UITextView
@property(nonatomic, weak) ImComposer *owner;
@end
@implementation ImComposerText
- (void)paste:(id)sender {
    NSString *text = UIPasteboard.generalPasteboard.string;
    if (text && [self.owner allowPaste:text]) [self insertText:text];
}
- (NSArray<UIKeyCommand *> *)keyCommands {
    NSMutableArray *keys = [NSMutableArray arrayWithArray:
        [super keyCommands] ?: @[]];
    UIKeyCommand *send = [UIKeyCommand keyCommandWithInput:@"\r"
        modifierFlags:UIKeyModifierCommand action:@selector(sendMessage:)];
    send.wantsPriorityOverSystemBehavior = YES;
    [keys addObject:send];
    if (self.text.length == 0 || self.owner.target.history) {
        UIKeyCommand *up = [UIKeyCommand keyCommandWithInput:
            UIKeyInputUpArrow modifierFlags:0
            action:@selector(olderDraft:)];
        up.wantsPriorityOverSystemBehavior = YES;
        [keys addObject:up];
        UIKeyCommand *down = [UIKeyCommand keyCommandWithInput:
            UIKeyInputDownArrow modifierFlags:0
            action:@selector(newerDraft:)];
        down.wantsPriorityOverSystemBehavior = YES;
        [keys addObject:down];
    }
    for (NSNumber *shift in @[@NO, @YES]) {
        UIKeyCommand *tab = [UIKeyCommand keyCommandWithInput:@"\t"
            modifierFlags:shift.boolValue ? UIKeyModifierShift : 0
            action:@selector(changeFocus:)];
        tab.wantsPriorityOverSystemBehavior = YES;
        [keys addObject:tab];
    }
    return keys;
}
- (void)sendMessage:(id)sender { [self.owner send]; }
- (void)olderDraft:(id)sender { [self.owner history:YES]; }
- (void)newerDraft:(id)sender { [self.owner history:NO]; }
- (void)changeFocus:(UIKeyCommand *)key {
    [self.owner tab:(key.modifierFlags & UIKeyModifierShift) != 0];
}
@end

static UIColor *composerColor(const float rgba[4]) {
    return [UIColor colorWithRed:rgba[0] green:rgba[1]
                           blue:rgba[2] alpha:rgba[3]];
}

@implementation ImComposer
- (instancetype)initWithView:(UIView *)view window:(void *)window {
    self = [super init];
    if (self) {
        self.host = view;
        self.gpuiWindow = window;
        ImComposerText *input = [[ImComposerText alloc]
            initWithFrame:CGRectZero];
        input.owner = self;
        input.delegate = self;
        input.accessibilityIdentifier = @"native-message-input";
        input.accessibilityLabel = @"Message";
        input.autocorrectionType = UITextAutocorrectionTypeDefault;
        input.spellCheckingType = UITextSpellCheckingTypeDefault;
        input.autocapitalizationType =
            UITextAutocapitalizationTypeSentences;
        input.textContentType = nil;
        input.allowsEditingTextAttributes = NO;
        input.textContainerInset = UIEdgeInsetsMake(10, 12, 10, 12);
        input.textContainer.lineFragmentPadding = 0;
        input.layer.cornerCurve = kCACornerCurveContinuous;
        input.clipsToBounds = YES;
        input.hidden = YES;
        self.input = input;
        self.placeholder = [UILabel new];
        self.placeholder.text = @"Message";
        self.placeholder.userInteractionEnabled = NO;
        self.placeholder.isAccessibilityElement = NO;
        [input addSubview:self.placeholder];
        [view addSubview:input];
        UIButton *send = [UIButton buttonWithType:UIButtonTypeSystem];
        UIButtonConfiguration *style =
            [UIButtonConfiguration filledButtonConfiguration];
        style.title = @"Send";
        style.cornerStyle = UIButtonConfigurationCornerStyleCapsule;
        style.contentInsets = NSDirectionalEdgeInsetsZero;
        send.configuration = style;
        send.hidden = YES;
        send.accessibilityIdentifier = @"native-message-send";
        send.accessibilityLabel = @"Send message";
        [send addTarget:self action:@selector(beginSendPress:)
            forControlEvents:UIControlEventTouchDown];
        [send addTarget:self action:@selector(cancelSendPress:)
            forControlEvents:UIControlEventTouchCancel |
                UIControlEventTouchUpOutside];
        [send addTarget:self action:@selector(pressedSend:)
            forControlEvents:UIControlEventPrimaryActionTriggered];
        self.sendButton = send;
        [view addSubview:send];
    }
    return self;
}
- (BOOL)event:(uint32_t)command text:(NSString *)text {
    NSData *data = [text dataUsingEncoding:NSUTF8StringEncoding];
    return im_ios_composer_event(self.target.token, self.target.revision,
        self.sequence, data.bytes, data.length, command,
        self.input.bounds.size.height, self.input.isFirstResponder);
}
- (void)measure {
    if (!self.measureDirty) return;
    CGFloat width = self.input.bounds.size.width;
    if (width < 1) return;
    self.measureDirty = NO;
    CGFloat line = self.input.font.lineHeight;
    CGFloat natural = [self.input sizeThatFits:
        CGSizeMake(width, CGFLOAT_MAX)].height;
    CGFloat minimum = MAX(44, line + 20);
    CGFloat height = ceil(MIN(MAX(minimum, natural), line * 5 + 20));
    self.input.scrollEnabled = natural > height + 0.5;
    self.placeholder.hidden = self.input.text.length != 0;
    self.placeholder.frame = CGRectMake(12, 10, MAX(0, width - 24), line);
    if (fabs(height - self.target.height) > 0.5) {
        im_ios_composer_event(self.target.token, self.target.revision,
            self.sequence, NULL, 0, 5, height,
            self.input.isFirstResponder);
    }
}
- (void)poll {
    ImComposerTarget next = {0};
    if (!im_ios_composer_snapshot(&next, NULL, 0)
        || next.width <= 0 || next.height <= 0) {
        [self suspend:NO];
        return;
    }
    BOOL newDocument = next.token != self.target.token;
    BOOL replace = newDocument || next.revision != self.target.revision;
    if (replace && (!self.input.markedTextRange || newDocument)) {
        NSMutableData *data = [NSMutableData dataWithLength:next.length];
        ImComposerTarget confirmed = {0};
        if (!im_ios_composer_snapshot(&confirmed, data.mutableBytes,
                                      data.length)
            || confirmed.token != next.token
            || confirmed.revision != next.revision
            || confirmed.length > data.length) return;
        NSString *text = [[NSString alloc] initWithBytes:data.bytes
            length:confirmed.length encoding:NSUTF8StringEncoding];
        if (!text) return;
        self.updating = YES;
        [self.input unmarkText];
        self.input.text = text;
        self.cleared = NO;
        self.measureDirty = YES;
        self.input.selectedRange = NSMakeRange(text.length, 0);
        [self.input.undoManager removeAllActions];
        self.updating = NO;
        self.sequence = next.sequence;
        if (newDocument) {
            self.restoreFocus = NO;
            self.focusRequest = self.dismissRequest = self.sendRequest = 0;
        }
        self.target = next;
    } else if (!replace) {
        self.target = next;
        self.sequence = MAX(self.sequence, next.sequence);
    }
    if (self.input.bounds.size.width != next.width
        || self.input.font.pointSize != next.fontSize) {
        self.measureDirty = YES;
    }
    self.input.frame = CGRectMake(next.x, next.y, next.width, next.height);
    if (self.input.font.pointSize != next.fontSize)
        self.input.font = [UIFont systemFontOfSize:next.fontSize];
    self.placeholder.font = self.input.font;
    self.placeholder.textColor = UIColor.placeholderTextColor;
    self.input.textColor = composerColor(next.foreground);
    self.input.backgroundColor = composerColor(next.background);
    self.input.tintColor = composerColor(next.accent);
    self.input.layer.cornerRadius = MIN(22, next.height / 2);
    [self updateBorder];
    self.input.hidden = NO;
    self.cleared = NO;
    self.sendButton.frame = CGRectMake(next.sendX, next.sendY,
        next.sendWidth, next.sendHeight);
    self.sendButton.hidden = next.sendWidth <= 0 || next.sendHeight <= 0;
    self.sendButton.enabled = next.sendEnabled && !self.sendButton.hidden;
    UIColor *accent = composerColor(next.accent);
    if (![self.sendButton.configuration.baseBackgroundColor
        isEqual:accent]) {
        UIButtonConfiguration *style =
            [self.sendButton.configuration copy];
        style.baseBackgroundColor = accent;
        self.sendButton.configuration = style;
    }
    if (self.dismissRequest != next.dismissRequest) {
        self.dismissRequest = next.dismissRequest;
        self.restoreFocus = NO;
        [self.input resignFirstResponder];
    }
    UITextView *hiddenInput = (__bridge UITextView *)
        gpui_ios_text_input_view(self.gpuiWindow);
    if (self.focusRequest != next.focusRequest) {
        self.focusRequest = next.focusRequest;
        self.keyboardInput = next.keyboardFocus;
        [self.input becomeFirstResponder];
        self.restoreFocus = NO;
    } else if (self.restoreFocus && !hiddenInput.isFirstResponder) {
        self.restoreFocus = NO;
        [self.input becomeFirstResponder];
    }
    [self measure];
    [self updateBorder];
    if (self.sendRequest != next.sendRequest) {
        self.sendRequest = next.sendRequest;
        [self send];
    }
}
- (void)suspend:(BOOL)clear {
    if (!self.sendButton.hidden) self.sendButton.hidden = YES;
    if (self.sendButton.enabled) self.sendButton.enabled = NO;
    if (!self.input.hidden) {
        self.restoreFocus = self.input.isFirstResponder;
        self.input.hidden = YES;
        [self.input resignFirstResponder];
        if (!clear) {
            self.sequence++;
            [self event:2 text:self.input.text];
        }
    }
    // The host polls while it is inactive: clear one time, not each poll.
    if (clear && !self.cleared) {
        self.cleared = YES;
        self.updating = YES;
        [self.input unmarkText];
        self.input.text = @"";
        [self.input.undoManager removeAllActions];
        self.target = (ImComposerTarget){0};
        self.sequence = 0;
        self.restoreFocus = NO;
        self.updating = NO;
    }
}
- (void)updateBorder {
    BOOL ring = self.keyboardInput && self.input.isFirstResponder;
    self.input.layer.borderWidth = ring ? 2 : 1;
    self.input.layer.borderColor = composerColor(ring
        ? self.target.accent : self.target.border).CGColor;
}
- (void)setKeyboardInput:(BOOL)keyboard {
    _keyboardInput = keyboard;
    [self updateBorder];
}
- (void)handleEvent:(UIEvent *)event {
    if (event.type == UIEventTypeTouches) {
        for (UITouch *touch in event.allTouches) {
            if (touch.phase != UITouchPhaseBegan) continue;
            [self setKeyboardInput:NO];
            if (![touch.view isDescendantOfView:self.input]) [self flush];
        }
    } else if (event.type == UIEventTypePresses && self.isFocused) {
        for (UIPress *press in ((UIPressesEvent *)event).allPresses) {
            if (press.key) [self setKeyboardInput:YES];
        }
    }
}
- (void)flush {
    if (self.input.hidden || !self.target.token) return;
    [self.input unmarkText];
    self.sequence++;
    [self event:0 text:self.input.text];
}
- (BOOL)isFocused { return self.input.isFirstResponder; }
- (void)beginSendPress:(UIButton *)button {
    self.sendToken = self.target.token;
    self.sendRevision = self.target.revision;
}
- (void)cancelSendPress:(UIButton *)button {
    self.sendToken = self.sendRevision = 0;
}
- (void)pressedSend:(UIButton *)button {
    BOOL current = !self.sendToken || (self.sendToken == self.target.token
        && self.sendRevision == self.target.revision);
    [self cancelSendPress:button];
    if (current && button.enabled && !button.hidden) [self send];
}
- (void)send {
    if (self.input.hidden || !self.target.token) return;
    [self.input unmarkText];
    self.sequence++;
    [self event:1 text:self.input.text];
}
- (BOOL)allowPaste:(NSString *)text { return [self event:3 text:text]; }
- (void)tab:(BOOL)backward {
    [self flush];
    if (self.gpuiWindow) gpui_ios_handle_key_event(self.gpuiWindow,
        UIKeyboardHIDUsageKeyboardTab,
        backward ? UIKeyModifierShift : 0, true);
}
- (void)history:(BOOL)older {
    [self event:older ? 6 : 7 text:@""];
    [self poll];
}
- (void)textViewDidChange:(UITextView *)textView {
    if (self.updating) return;
    self.sequence++;
    self.measureDirty = YES;
    [self event:0 text:textView.text];
    [self measure];
}
- (void)textViewDidBeginEditing:(UITextView *)textView {
    if (!self.updating) [self event:4 text:@""];
}
- (void)textViewDidEndEditing:(UITextView *)textView {
    if (!self.updating) [self event:4 text:@""];
}
- (void)dealloc {
    self.input.delegate = nil;
    [self.input removeFromSuperview];
    [self.sendButton removeFromSuperview];
}
@end
