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

int im_native_read_password(const char *account, uint8_t *output,
                            size_t capacity, size_t *length) {
    @autoreleasepool {
        NSMutableDictionary *attributes = query(account);
        LAContext *context = [LAContext new];
        context.localizedReason = @"Unlock your im profile";
        context.touchIDAuthenticationAllowableReuseDuration = 0;
        attributes[(__bridge id)kSecUseAuthenticationContext] = context;
        attributes[(__bridge id)kSecReturnData] = @YES;
        CFTypeRef item = NULL;
        OSStatus result = SecItemCopyMatching(
            (__bridge CFDictionaryRef)attributes, &item);
        if (result != errSecSuccess) return status(result);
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

static void secure_view(UIView *view, bool secure) {
    if ([view isKindOfClass:UITextView.class]) {
        UITextView *input = (UITextView *)view;
        if (input.secureTextEntry != secure) {
            if (!secure) {
                [input performSelector:@selector(resignFirstResponder)
                            withObject:nil afterDelay:0];
            }
            input.secureTextEntry = secure;
            input.textContentType = @"";
            [input reloadInputViews];
        }
    }
    for (UIView *child in view.subviews) secure_view(child, secure);
}

void im_native_password_input(bool secure) {
    // Shared views call this only from the UIKit main thread.
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows)
            secure_view(window, secure);
    }
}
