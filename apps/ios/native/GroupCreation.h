#import "GroupInfo.h"

/// Creation, server choice, and local aliases share native navigation.
@interface ImGroupCreationPage : UIViewController
    <UITableViewDataSource, UITableViewDelegate, UITextFieldDelegate>
@property(nonatomic, copy) NSDictionary * (^readData)(void);
@property(nonatomic, copy) BOOL (^run)(uint32_t, NSString *);
@property(nonatomic, copy) NSString *kind;
- (instancetype)initWithStyle:(UITableViewStyle)style;
- (void)refresh;
@end
