#import "SettingsDevices.h"

size_t im_ios_settings_words(uint64_t token, uint8_t *output,
                             size_t capacity);
bool im_ios_settings_recovery(uint64_t token, const uint8_t *input,
                              size_t length);

bool im_ios_settings_old_words(uint64_t token, const uint8_t *input,
                               size_t length);

// "Backup", the words of a new recovery key, their check, the words of a
// lost primary, and the guide of a restore. The texts come from Rust.
@interface ImBackupPage : ImSettingsDevicesPage
- (void)submitWords;
// Speaks an error with VoiceOver.
- (void)announce:(NSString *)text;
- (void)finishShare:(BOOL)sent;
@end
