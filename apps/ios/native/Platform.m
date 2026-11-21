#import "Bridge.h"
#import <Security/Security.h>
#import <LocalAuthentication/LocalAuthentication.h>

static NSMutableDictionary *query(const char *account) {
    NSString *name = [NSString stringWithUTF8String:account];
    return [@{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: @"local.im.client.profile",
        (__bridge id)kSecAttrAccount: name,
        (__bridge id)kSecAttrSynchronizable: @NO
    } mutableCopy];
}

static int status(OSStatus result) {
    if (result == errSecSuccess) return 0;
    if (result == errSecItemNotFound) return 1;
    if (result == errSecUserCanceled) return 2;
    if (result == errSecAuthFailed) return 3;
    return 4;
}

// The scene state and current read context belong to the main queue.
static bool biometryActive;
static bool protectedDataLocking;
static LAContext *biometryRead;

bool im_native_biometry_active(bool active) {
    biometryActive = active && !protectedDataLocking
        && UIApplication.sharedApplication.protectedDataAvailable;
    return biometryActive;
}

void im_native_cancel_biometry(void) {
    biometryActive = false;
    [biometryRead invalidate];
    biometryRead = nil;
}

void im_native_biometry_protected_data(bool available) {
    // The will-lock notification arrives before the UIKit flag changes.
    protectedDataLocking = !available;
    if (!available) im_native_cancel_biometry();
}

int im_native_read_password(const char *account, uint8_t *output,
                            size_t capacity, size_t *length) {
    @autoreleasepool {
        // The Rust worker waits, leaving UIKit free to cancel the read.
        __block LAContext *context = nil;
        dispatch_sync(dispatch_get_main_queue(), ^{
            UIApplication *app = UIApplication.sharedApplication;
            if (!biometryActive || !app.protectedDataAvailable
                || biometryRead) return;
            context = [LAContext new];
            context.localizedReason = @"Unlock your im profile";
            context.touchIDAuthenticationAllowableReuseDuration = 0;
            biometryRead = context;
        });
        if (!context) return 2;

        NSMutableDictionary *attributes = query(account);
        attributes[(__bridge id)kSecUseAuthenticationContext] = context;
        attributes[(__bridge id)kSecReturnData] = @YES;
        CFTypeRef item = NULL;
        OSStatus result = SecItemCopyMatching(
            (__bridge CFDictionaryRef)attributes, &item);

        __block bool current = false;
        dispatch_sync(dispatch_get_main_queue(), ^{
            current = biometryRead == context
                && UIApplication.sharedApplication.protectedDataAvailable;
            if (biometryRead == context) biometryRead = nil;
        });
        if (!current || result != errSecSuccess) {
            if (item) CFRelease(item);
            return current ? status(result) : 2;
        }
        NSData *data = CFBridgingRelease(item);
        if (![data isKindOfClass:NSData.class] || data.length > capacity)
            return 4;
        *length = data.length;
        memcpy(output, data.bytes, data.length);
        return 0;
    }
}

int im_native_save_password(const char *account, const uint8_t *data,
                            size_t length) {
    @autoreleasepool {
        LAContext *context = [LAContext new];
        if (![context canEvaluatePolicy:
                LAPolicyDeviceOwnerAuthenticationWithBiometrics
                                  error:nil]) return 4;
        CFErrorRef error = NULL;
        SecAccessControlRef access = SecAccessControlCreateWithFlags(
            NULL, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly,
            kSecAccessControlBiometryCurrentSet, &error);
        if (!access) {
            if (error) CFRelease(error);
            return 4;
        }
        NSMutableDictionary *attributes = query(account);
        attributes[(__bridge id)kSecAttrAccessControl] =
            (__bridge id)access;
        // NSData references the caller's zeroizing buffer only here.
        attributes[(__bridge id)kSecValueData] =
            [NSData dataWithBytesNoCopy:(void *)data length:length
                          freeWhenDone:NO];
        OSStatus result = SecItemAdd(
            (__bridge CFDictionaryRef)attributes, NULL);
        if (result == errSecDuplicateItem) {
            NSDictionary *value = @{
                (__bridge id)kSecValueData:
                    attributes[(__bridge id)kSecValueData],
                (__bridge id)kSecAttrAccessControl: (__bridge id)access
            };
            NSDictionary *find = query(account);
            result = SecItemUpdate((__bridge CFDictionaryRef)find,
                                   (__bridge CFDictionaryRef)value);
        }
        CFRelease(access);
        return status(result);
    }
}

void im_native_delete_password(const char *account) {
    @autoreleasepool {
        SecItemDelete((__bridge CFDictionaryRef)query(account));
    }
}

@interface UITextView (ImComposition)
- (void)gpuiResetComposition;
@end

static void replace_input(bool secure) {
    void *window = gpui_ios_get_window();
    UITextView *old = (__bridge UITextView *)
        gpui_ios_text_input_view(window);
    if (!old || old.secureTextEntry == secure) return;

    // UIKit keeps password suggestions on a reused UITextView even
    // after secureTextEntry and textContentType have been cleared.
    UITextView *input = [[[old class] alloc] initWithFrame:old.frame];
    input.alpha = old.alpha;
    input.userInteractionEnabled = old.userInteractionEnabled;
    input.scrollEnabled = old.scrollEnabled;
    input.keyboardType = old.keyboardType;
    input.autocorrectionType = old.autocorrectionType;
    input.autocapitalizationType = old.autocapitalizationType;
    input.secureTextEntry = secure;
    input.textContentType = secure ? UITextContentTypePassword : nil;

    // Discard composition before resigning: the current GPUI handler
    // can already belong to the next logical field.
    [NSObject cancelPreviousPerformRequestsWithTarget:old];
    [old gpuiResetComposition];
    [old resignFirstResponder];
    UIView *parent = old.superview;
    gpui_ios_set_text_input_view(window, (__bridge void *)input);
    [old removeFromSuperview];
    [parent addSubview:input];
}

void im_native_password_input(bool secure) {
    // Shared views call this only from the UIKit main thread.
    static bool requested;
    static bool pending;
    requested = secure;
    if (pending) return;
    pending = true;
    // UIKit focus callbacks must run outside GPUI's entity borrow.
    dispatch_async(dispatch_get_main_queue(), ^{
        pending = false;
        replace_input(requested);
    });
}
