#import <UIKit/UIKit.h>
#import "Composer.h"

int im_ios_start(const char *profile);
bool im_ios_open_url(const uint8_t *bytes, size_t length);
bool im_ios_poll(void);
bool im_ios_back(bool commit, float offset);
bool im_ios_back_touch_allowed(float x, float y);
bool im_ios_pull_search(float y, bool upward, bool finish);
bool im_ios_can_paste(void);
void im_ios_paste(void);
void im_ios_active(bool active);
bool im_ios_background(void);
bool im_ios_session_open(void);
bool im_ios_take_notice(void);
int64_t im_ios_unread_count(void);
void im_ios_network(bool active);
void im_ios_close_profile(void);
void im_ios_metrics(float top, float bottom, float left, float right,
                    float keyboard, bool reduce_motion);
void im_ios_text_sizes(float body, float footnote, float subheadline,
                       float headline, bool accessibility);
void gpui_ios_set_embedded(void);
void *gpui_ios_get_window(void);
void gpui_ios_handle_touch(void *window, void *touch, void *event);
void *gpui_ios_view_controller(void *window);
void gpui_ios_handle_key_event(void *window, uint32_t code,
                               uint32_t modifiers, bool down);
bool gpui_ios_request_frame(void *window);
void gpui_ios_set_frame_waker(void *window, void (*wake)(void *),
                              void *context);
void gpui_ios_did_become_active(void *app);
void gpui_ios_will_resign_active(void *app);
void gpui_ios_did_enter_background(void *app);
void gpui_ios_will_enter_foreground(void *app);
void gpui_ios_hide_keyboard(void *window);
void *gpui_ios_text_input_view(void *window);
void gpui_ios_set_text_input_view(void *window, void *input);
bool gpui_ios_caret_rect(void *window, CGRect *rect);
bool gpui_ios_focused_input_rect(void *window, CGRect *rect);

bool im_native_biometry_active(bool active);
void im_native_biometry_protected_data(bool available);
void im_native_cancel_biometry(void);
int im_native_read_password(const char *account, uint8_t *output,
                            size_t capacity, size_t *length);
int im_native_save_password(const char *account, const uint8_t *data,
                            size_t length);
void im_native_delete_password(const char *account);
void im_native_password_input(bool secure);
void im_native_theme_mode(int mode);
void im_native_menu_feedback(void);
void im_native_member_menu(uint64_t token);

@interface ImEditMenu : UIView
- (instancetype)initWithView:(UIView *)view window:(void *)window;
- (void)dismiss;
@end

