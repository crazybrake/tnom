#import <UIKit/UIKit.h>

uint64_t im_ios_settings_open(uint64_t source);
size_t im_ios_settings_snapshot(uint64_t token, uint8_t *output,
                                size_t capacity);
bool im_ios_settings_action(uint64_t token, const uint8_t *input,
                            size_t length);
void im_ios_settings_close(uint64_t token);

@class ImSettingsPage;
@interface ImSettings : NSObject <UINavigationControllerDelegate>
@property(nonatomic, readonly) BOOL isShowing;
@property(nonatomic, readonly) NSDictionary *data;
- (instancetype)initWithNavigation:(UINavigationController *)navigation;
- (void)openSource:(uint64_t)source;
- (void)poll;
- (void)close;
- (BOOL)run:(NSDictionary *)request;
- (void)show:(NSString *)kind;
@end

// Child pages share the same native flow and the same Rust session.
@interface ImSettingsPage : UITableViewController <UITextFieldDelegate>
@property(nonatomic, weak) ImSettings *owner;
@property(nonatomic, copy) NSString *kind;
@property(nonatomic, strong) UITextField *bridgeLine;
- (UITextField *)field:(NSString *)identifier
           placeholder:(NSString *)placeholder secure:(BOOL)secure;
- (NSArray<NSDictionary *> *)rows;
- (void)select:(NSDictionary *)row;
- (void)refresh;
@end
