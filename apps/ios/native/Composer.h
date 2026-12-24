#import <UIKit/UIKit.h>

typedef struct {
    uint64_t token, revision, sequence;
    uint64_t focusRequest, dismissRequest, sendRequest;
    float x, y, width, height, fontSize;
    float foreground[4], background[4], border[4], accent[4];
    size_t length;
    bool focused, keyboardFocus, history;
    float sendX, sendY, sendWidth, sendHeight;
    bool sendEnabled;
} ImComposerTarget;

bool im_ios_composer_snapshot(ImComposerTarget *target,
                              uint8_t *text, size_t capacity);
bool im_ios_composer_event(uint64_t token, uint64_t revision,
    uint64_t sequence, const uint8_t *text, size_t length,
    uint32_t command, float height, bool focused);

@interface ImComposer : NSObject <UITextViewDelegate>
@property(nonatomic, strong, readonly) UITextView *input;
- (instancetype)initWithView:(UIView *)view window:(void *)window;
- (void)poll;
- (void)suspend:(BOOL)clear;
- (BOOL)isFocused;
- (void)send;
- (void)flush;
- (void)setKeyboardInput:(BOOL)keyboard;
- (void)handleEvent:(UIEvent *)event;
@end
