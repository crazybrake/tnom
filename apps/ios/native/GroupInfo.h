#import <UIKit/UIKit.h>

FOUNDATION_EXPORT NSString *ImInvitationSummary(NSString *code);

/// Group pages share the existing token-bound navigation session.
@interface ImGroupInfoPage : UITableViewController <UITextFieldDelegate>
@property(nonatomic, copy) NSDictionary * (^readData)(void);
@property(nonatomic, copy) BOOL (^run)(uint32_t, NSString *);
@property(nonatomic, copy) void (^openMember)(NSString *);
@property(nonatomic, copy) NSString *kind;
@property(nonatomic, readonly) BOOL root;
- (void)refresh;
@end
