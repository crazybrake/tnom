#import "Settings.h"

// The QR code of a secret text; nil for no text.
UIImage *ImQRImage(NSString *text);

@interface ImSettingsDevicesPage : ImSettingsPage
- (NSDictionary *)action:(NSString *)identifier title:(NSString *)title
                    run:(void (^)(void))run;
- (void)typeOldWords;
@end
