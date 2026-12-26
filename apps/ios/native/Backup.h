#import "SettingsDevices.h"

size_t im_ios_settings_words(uint64_t token, uint8_t *output,
                             size_t capacity);
bool im_ios_settings_recovery(uint64_t token, const uint8_t *input,
                              size_t length);

// "Backup", the words of a new recovery key, and their check.
@interface ImBackupPage : ImSettingsDevicesPage
- (void)submitWords;
- (void)finishShare:(BOOL)sent;
@end
