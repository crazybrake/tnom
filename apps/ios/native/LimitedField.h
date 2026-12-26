#import <UIKit/UIKit.h>

// MAX_OWN_NAME of the core: an own name and an alias, in UTF-8 bytes.
static const NSUInteger ImOwnNameBytes = 128;

// A text above the limit never gets into a field. Call it from
// textField:shouldChangeCharactersInRange:replacementString:. A paste
// puts in the part that fits, with no part of a character. The limit is
// in UTF-8 bytes, as in the core.
static inline BOOL ImLimitEdit(UITextField *field, NSRange range,
    NSString *string, NSUInteger maximum) {
    NSString *old = field.text ?: @"";
    if (!string.length || NSMaxRange(range) > old.length) return YES;
    NSString *kept = [old stringByReplacingCharactersInRange:range
                                                  withString:@""];
    NSUInteger used =
        [kept lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    if (used + [string lengthOfBytesUsingEncoding:NSUTF8StringEncoding] <=
        maximum) return YES;
    NSUInteger room = used < maximum ? maximum - used : 0, end = 0;
    while (end < string.length) {
        NSRange next =
            [string rangeOfComposedCharacterSequenceAtIndex:end];
        NSUInteger size = [[string substringWithRange:next]
            lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
        if (size > room) break;
        room -= size;
        end = NSMaxRange(next);
    }
    if (!end) return NO;
    field.text = [old stringByReplacingCharactersInRange:range
        withString:[string substringToIndex:end]];
    UITextPosition *caret =
        [field positionFromPosition:field.beginningOfDocument
                             offset:(NSInteger)(range.location + end)];
    if (caret)
        field.selectedTextRange = [field textRangeFromPosition:caret
                                                    toPosition:caret];
    [field sendActionsForControlEvents:UIControlEventEditingChanged];
    return NO;
}
