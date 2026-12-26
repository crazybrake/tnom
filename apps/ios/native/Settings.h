#import <UIKit/UIKit.h>

uint64_t im_ios_settings_open(uint64_t source);
uint64_t im_ios_settings_pending(void);
bool im_ios_settings_password(uint64_t token, uint64_t request,
    const uint8_t *input, size_t length);
bool im_ios_settings_biometrics(uint64_t token, uint64_t request);
bool im_ios_settings_join(uint64_t token, const uint8_t *code,
    size_t codeLength, const uint8_t *name, size_t nameLength);
size_t im_ios_settings_code(uint64_t token, uint8_t *output,
    size_t capacity);
void im_ios_settings_cancel_authorization(uint64_t token);
size_t im_ios_settings_snapshot(uint64_t token, uint8_t *output,
                                size_t capacity);
bool im_ios_settings_action(uint64_t token, const uint8_t *input,
                            size_t length);
void im_ios_settings_close(uint64_t token);

@class ImSettingsPage;
@interface ImSettings : NSObject <UINavigationControllerDelegate>
@property(nonatomic, readonly) BOOL isShowing;
@property(nonatomic, readonly) uint64_t token;
@property(nonatomic, readonly) NSDictionary *data;
- (instancetype)initWithNavigation:(UINavigationController *)navigation;
- (void)openSource:(uint64_t)source;
- (void)poll;
- (void)close;
- (BOOL)run:(NSDictionary *)request;
- (void)show:(NSString *)kind;
- (void)showServer:(NSString *)key;
- (void)replaceDevicePage:(NSString *)kind;
- (void)returnToDevices;
- (void)cancelDeviceForm;
- (void)suspend;
- (NSString *)linkCode;
- (BOOL)password:(NSString *)password request:(uint64_t)request;
- (BOOL)joinCode:(NSString *)code name:(NSString *)name;
- (BOOL)biometrics:(uint64_t)request;
@end

// Child pages share the same native flow and the same Rust session.
@interface ImSettingsPage : UITableViewController <UITextFieldDelegate>
@property(nonatomic, weak) ImSettings *owner;
@property(nonatomic, copy) NSString *kind;
@property(nonatomic, strong) UITextField *bridgeLine;
- (void)prepareControls;
- (void)clearSensitiveContent;
- (void)configure:(UITableViewCell *)cell row:(NSDictionary *)row;
- (UITextField *)field:(NSString *)identifier
           placeholder:(NSString *)placeholder secure:(BOOL)secure;
- (NSArray<NSDictionary *> *)rows;
- (NSArray<NSDictionary *> *)sectionRows:(NSInteger)section;
- (void)select:(NSDictionary *)row;
- (void)refresh;
- (NSUInteger)limitOf:(UITextField *)field;
@end
