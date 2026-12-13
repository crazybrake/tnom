#import "GroupInfo.h"

@interface ImInviteSomeonePage
    : UIViewController <UITableViewDataSource, UITableViewDelegate,
                        UITextFieldDelegate>
@property(nonatomic, copy) NSDictionary * (^readData)(void);
@property(nonatomic, copy) BOOL (^run)(uint32_t, NSString *);
@property(nonatomic, copy) NSString *kind;
- (instancetype)initWithStyle:(UITableViewStyle)style;
- (void)refresh;
@end
