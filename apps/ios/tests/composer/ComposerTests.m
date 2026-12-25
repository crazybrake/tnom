#import <XCTest/XCTest.h>
#import "../../native/Composer.h"
extern ImComposerTarget fixture;
extern NSString *draft, *sent;
extern BOOL visible, pastedAllowed;
extern NSUInteger sendCount;

@interface ComposerTests : XCTestCase
@property(nonatomic, strong) ImComposer *composer;
@end
@implementation ComposerTests
- (void)setUp {
    fixture.token++;
    fixture.revision = 1;
    fixture.sequence = 0;
    fixture.height = 44;
    fixture.fontSize = 17;
    fixture.focused = fixture.history = NO;
    fixture.focusRequest = 1;
    fixture.dismissRequest = 0;
    fixture.sendRequest = 0;
    fixture.sendEnabled = YES;
    sendCount = 0;
    draft = @"";
    sent = nil;
    visible = pastedAllowed = YES;
    UIWindowScene *scene = (id)UIApplication.sharedApplication
        .connectedScenes.anyObject;
    UIView *view = scene.windows.firstObject.rootViewController.view;
    self.composer = [[ImComposer alloc] initWithView:view window:NULL];
    [self.composer poll];
}
- (void)tearDown { [self.composer suspend:YES]; self.composer = nil; }
- (void)testNativeEditingKeepsSelectionAndSendsLatestText {
    UITextView *input = self.composer.input;
    XCTAssertTrue(input.isFirstResponder);
    XCTAssertEqual(input.autocorrectionType,
        UITextAutocorrectionTypeDefault);
    [input insertText:@"ab🌍cd"];
    input.selectedRange = NSMakeRange(2, 2);
    [input insertText:@"X"];
    XCTAssertEqualObjects(draft, @"abXcd");
    input.selectedRange = NSMakeRange(1, 2);
    [self.composer poll];
    XCTAssertTrue(NSEqualRanges(input.selectedRange, NSMakeRange(1, 2)));
    [self.composer send];
    XCTAssertEqualObjects(sent, @"abXcd");
    XCTAssertTrue(input.isFirstResponder);
}
- (UIButton *)nativeSend {
    for (UIView *view in self.composer.input.superview.subviews
        .reverseObjectEnumerator)
        if ([view.accessibilityIdentifier isEqual:@"native-message-send"]
            && [view isKindOfClass:UIButton.class]) return (id)view;
    return nil;
}
- (void)testSystemSendUsesTheLatestDocumentAndKeepsKeyboard {
    [self.composer.input insertText:@"hello 🌍"];
    [self.composer poll];
    UIButton *button = [self nativeSend];
    XCTAssertNotNil(button);
    XCTAssertEqual(button.buttonType,UIButtonTypeSystem);
    XCTAssertNotNil(button.configuration);
    XCTAssertFalse(button.hidden);
    XCTAssertTrue(button.enabled);
    [button sendActionsForControlEvents:UIControlEventTouchDown];
    [button sendActionsForControlEvents:
        UIControlEventPrimaryActionTriggered];
    XCTAssertEqualObjects(sent,@"hello 🌍");
    XCTAssertEqual(sendCount,1u);
    XCTAssertTrue(self.composer.input.isFirstResponder);
    fixture.sendEnabled = NO;
    [self.composer poll];
    XCTAssertFalse(button.enabled);
    [button sendActionsForControlEvents:
        UIControlEventPrimaryActionTriggered];
    XCTAssertEqual(sendCount,1u);
}
- (void)testSendPressCannotRetargetAnotherChat {
    [self.composer.input insertText:@"old draft"];
    [self.composer poll];
    UIButton *button = [self nativeSend];
    XCTAssertNotNil(button);
    [button sendActionsForControlEvents:UIControlEventTouchDown];
    fixture.token++;
    fixture.revision++;
    draft = @"another chat";
    [self.composer poll];
    [button sendActionsForControlEvents:
        UIControlEventPrimaryActionTriggered];
    XCTAssertEqual(sendCount,0u);
    XCTAssertEqualObjects(draft,@"another chat");
    visible = NO;
    [self.composer poll];
    XCTAssertTrue(button.hidden);
}
- (void)testNativePasteCutUndoAndDocumentReset {
    UITextView *input = self.composer.input;
    [input insertText:@"hello"];
    input.selectedRange = NSMakeRange(1, 3);
    [input cut:nil];
    XCTAssertEqualObjects(input.text, @"ho");
    XCTAssertEqualObjects(UIPasteboard.generalPasteboard.string, @"ell");
    [input paste:nil];
    XCTAssertEqualObjects(input.text, @"hello");
    pastedAllowed = NO;
    UIPasteboard.generalPasteboard.string = @"blocked code";
    [input paste:nil];
    XCTAssertEqualObjects(input.text, @"hello");
    [input.undoManager removeAllActions];
    input.selectedRange = NSMakeRange(input.text.length, 0);
    [input.undoManager beginUndoGrouping];
    [input insertText:@"!"];
    [input.undoManager endUndoGrouping];
    [input.undoManager undo];
    XCTAssertEqualObjects(input.text, @"hello");
    [input.undoManager redo];
    XCTAssertEqualObjects(input.text, @"hello!");
    fixture.token++;
    fixture.revision = 1;
    fixture.sequence = 0;
    draft = @"other chat";
    [self.composer poll];
    XCTAssertEqualObjects(self.composer.input.text, @"other chat");
    XCTAssertFalse(self.composer.input.undoManager.canUndo);
}
- (void)testNativeCompositionSurvivesSyncAndCommitsBeforeSend {
    UITextView *input = self.composer.input;
    [input setMarkedText:@"にほん" selectedRange:NSMakeRange(3, 0)];
    [self.composer poll];
    XCTAssertNotNil(input.markedTextRange);
    [self.composer send];
    XCTAssertNil(input.markedTextRange);
    XCTAssertEqualObjects(sent, @"にほん");
}
- (void)testNativeFieldGrowsToFiveLinesAndTracksTextSize {
    UITextView *input = self.composer.input;
    [input insertText:@"1\n2\n3\n4\n5\n6\n7"];
    [self.composer poll];
    XCTAssertEqualWithAccuracy(input.bounds.size.height,
        ceil(input.font.lineHeight * 5 + 20), 1);
    XCTAssertTrue(input.scrollEnabled);
    CGFloat small = input.bounds.size.height;
    fixture.fontSize = 30;
    [self.composer poll];
    [self.composer poll];
    XCTAssertGreaterThan(input.bounds.size.height, small);
    fixture.fontSize = 17;
}
- (void)testNativeFlushAndHardwareKeyboardIndicator {
    UITextView *input = self.composer.input;
    [input setMarkedText:@"にほん" selectedRange:NSMakeRange(3, 0)];
    [self.composer flush];
    XCTAssertNil(input.markedTextRange);
    XCTAssertEqualObjects(draft, @"にほん");
    XCTAssertTrue(input.isFirstResponder);
    [self.composer setKeyboardInput:YES];
    [self.composer poll];
    XCTAssertEqual(input.layer.borderWidth, 2);
    [self.composer setKeyboardInput:NO];
    [self.composer poll];
    XCTAssertEqual(input.layer.borderWidth, 1);
}
- (void)testNativeInputHidesAndClearsForPrivacy {
    [self.composer.input insertText:@"private draft"];
    visible = NO;
    [self.composer poll];
    XCTAssertTrue(self.composer.input.hidden);
    XCTAssertFalse(self.composer.input.isFirstResponder);
    [self.composer suspend:YES];
    XCTAssertEqualObjects(self.composer.input.text, @"");
    XCTAssertFalse(self.composer.input.undoManager.canUndo);
    // A repeated suspend does no work: a mark set after it stays.
    self.composer.input.text = @"mark";
    [self.composer suspend:YES];
    XCTAssertEqualObjects(self.composer.input.text, @"mark");
    // A shown composer is cleared again.
    visible = YES;
    [self.composer poll];
    XCTAssertFalse(self.composer.input.hidden);
    [self.composer suspend:YES];
    XCTAssertEqualObjects(self.composer.input.text, @"");
}
@end
