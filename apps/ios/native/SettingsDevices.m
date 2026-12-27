#import "SettingsDevices.h"
#import <CoreImage/CoreImage.h>

static id Present(NSDictionary *data, NSString *key) {
    id value = data[key];
    return value == NSNull.null ? nil : value;
}

static NSString *Registration(NSDictionary *device) {
    NSTimeInterval seconds = [device[@"added_at"] doubleValue];
    if (seconds <= 0) return @"Registration date unknown";
    return [@"Registered " stringByAppendingString:
        [NSDateFormatter localizedStringFromDate:
            [NSDate dateWithTimeIntervalSince1970:seconds]
            dateStyle:NSDateFormatterMediumStyle
            timeStyle:NSDateFormatterShortStyle]];
}

UIImage *ImQRImage(NSString *text) {
    if (!text) return nil;
    CIFilter *filter = [CIFilter filterWithName:@"CIQRCodeGenerator"];
    [filter setValue:[text dataUsingEncoding:NSUTF8StringEncoding]
        forKey:@"inputMessage"];
    [filter setValue:@"M" forKey:@"inputCorrectionLevel"];
    CIImage *output = filter.outputImage;
    if (!output) return nil;
    CGImageRef image = [[CIContext contextWithOptions:nil]
        createCGImage:output fromRect:output.extent];
    if (!image) return nil;
    UIImage *result = [UIImage imageWithCGImage:image];
    CGImageRelease(image);
    return result;
}

@interface ImSettingsDevicesPage ()
@property(nonatomic, strong) UITextField *password;
@property(nonatomic, strong) UITextField *code;
@property(nonatomic, strong) UITextField *deviceName;
@property(nonatomic, strong) NSDictionary *authorization;
@property(nonatomic) BOOL triedBiometrics;
@property(nonatomic) BOOL submitting;
@property(nonatomic) BOOL completed;
@property(nonatomic) uint64_t submitted;
@property(nonatomic, copy) NSString *shownCode;
@property(nonatomic, strong) UIImageView *qr;
@end

@implementation ImSettingsDevicesPage
- (void)prepareControls {
    [super prepareControls];
    if ([self.kind isEqual:@"authorize"]) {
        self.authorization = Present(self.owner.data,@"authorization");
        self.title = [self.authorization[@"kind"] isEqual:@"remove"]
            ? @"Remove device" : @"Add a device";
        self.password = [self field:@"settings-device-password"
            placeholder:@"Profile password" secure:YES];
    } else if ([self.kind isEqual:@"join"]) {
        self.title = @"Link this device";
        self.code = [self field:@"settings-join-code"
            placeholder:@"Device link code" secure:YES];
        self.deviceName = [self field:@"settings-join-name"
            placeholder:@"Device name" secure:NO];
    } else if ([self.kind isEqual:@"link"]) {
        self.title = @"Device link";
    }
}
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if ([self.kind isEqual:@"authorize"] && !self.triedBiometrics &&
        [self.authorization[@"kind"] isEqual:@"link"] &&
        [self.owner.data[@"biometrics"] boolValue]) {
        self.triedBiometrics = YES;
        [self useBiometrics];
    }
}
- (void)viewWillDisappear:(BOOL)animated {
    [super viewWillDisappear:animated];
    if (self.isMovingFromParentViewController && !self.completed &&
        [@[@"authorize",@"join"] containsObject:self.kind]) {
        [self.owner cancelDeviceForm];
        [self clearSensitiveContent];
    }
}
- (void)clearSensitiveContent {
    self.password.text = @"";
    self.code.text = @"";
    [self.password.undoManager removeAllActions];
    [self.code.undoManager removeAllActions];
    self.shownCode = nil;
    self.qr.image = nil;
}
- (UIButton *)button:(NSString *)title identifier:(NSString *)identifier
                 run:(void (^)(void))run {
    UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
    [button setTitle:title forState:UIControlStateNormal];
    button.accessibilityIdentifier = identifier;
    button.titleLabel.font = [UIFont preferredFontForTextStyle:
        UIFontTextStyleBody];
    button.titleLabel.adjustsFontForContentSizeCategory = YES;
    button.titleLabel.numberOfLines = 0;
    [button addAction:[UIAction actionWithHandler:^(UIAction *action) {
        run();
    }] forControlEvents:UIControlEventTouchUpInside];
    return button;
}
- (NSDictionary *)action:(NSString *)identifier title:(NSString *)title
                    run:(void (^)(void))run {
    return @{@"id":identifier,@"title":@"",@"button":
        [self button:title identifier:identifier run:run]};
}
- (void)updateCode {
    NSString *code = [self.owner linkCode];
    if ([self.shownCode isEqual:code]) return;
    self.shownCode = code;
    if (!self.qr) {
        self.qr = [UIImageView new];
        self.qr.contentMode = UIViewContentModeScaleAspectFit;
        self.qr.isAccessibilityElement = YES;
        self.qr.accessibilityIdentifier = @"settings-link-qr";
        self.qr.accessibilityLabel = @"Device link QR code";
        self.qr.layer.magnificationFilter = kCAFilterNearest;
    }
    self.qr.image = ImQRImage(code);
}
- (NSArray<NSDictionary *> *)rows {
    NSDictionary *data = self.owner.data;
    if (!data || [data[@"overflow"] boolValue]) return @[];
    NSMutableArray *rows = [NSMutableArray new];
    __weak ImSettingsDevicesPage *weakSelf = self;
    if ([self.kind isEqual:@"authorize"]) {
        NSDictionary *device = nil;
        for (NSDictionary *candidate in data[@"devices"])
            if ([candidate[@"leaf"] isEqual:self.authorization[@"leaf"]])
                device = candidate;
        if ([self.authorization[@"kind"] isEqual:@"remove"]) {
            [rows addObject:@{@"id":@"settings-remove-target",
                @"title":device[@"name"] ?: @"Device unavailable",
                @"detail":[NSString stringWithFormat:@"%@\nID: %@",
                    Registration(device),
                    self.authorization[@"leaf"] ?: @""]}];
        }
        [rows addObject:@{@"id":@"settings-password-row",@"title":@"",
            @"field":self.password}];
        [rows addObject:[self action:@"settings-authorize"
            title:[self.authorization[@"kind"] isEqual:@"remove"]
                ? @"Remove this device" : @"Create device link"
            run:^{ [weakSelf submitPassword]; }]];
        if ([self.authorization[@"kind"] isEqual:@"link"] &&
            [data[@"biometrics"] boolValue])
            [rows addObject:[self action:@"settings-use-biometrics"
                title:@"Try biometrics" run:^{
                    [weakSelf useBiometrics];
                }]];
        if ([data[@"busy"] boolValue] ||
            [data[@"biometric_pending"] boolValue])
            [rows addObject:@{@"id":@"settings-device-waiting",
                @"title":@"Waiting for authorization…"}];
    } else if ([self.kind isEqual:@"join"]) {
        [rows addObject:@{@"id":@"settings-join-code-row",@"title":@"",
            @"field":self.code}];
        [rows addObject:@{@"id":@"settings-join-name-row",@"title":@"",
            @"field":self.deviceName}];
        [rows addObject:[self action:@"settings-join-submit"
            title:@"Link this device" run:^{ [weakSelf submitJoin]; }]];
    } else if ([self.kind isEqual:@"link"]) {
        [self updateCode];
        if (self.qr.image) {
            [rows addObject:@{@"id":@"settings-qr-row",@"title":@"",
                @"qr":@YES}];
            [rows addObject:@{@"id":@"settings-link-instructions",
                @"title":@"Scan this code on your other device",
                @"detail":[NSString stringWithFormat:
                    @"Expires in %@ minute(s)",
                    data[@"expires_minutes"] ?: @0]}];
            [rows addObject:[self action:@"settings-copy-link"
                title:@"Copy full link code" run:^{
                    [weakSelf copyCode];
                }]];
        } else [rows addObject:@{@"id":@"settings-link-expired",
            @"title":Present(data,@"confirmation")
                ? @"Compare the codes below"
                : @"This device link has expired"}];
        [self addConfirmation:rows];
    } else {
        [rows addObject:@{@"id":@"settings-add-device",
            @"title":@"Add a device",
            @"detail":Present(data,@"link_problem") ?: @""}];
        if (Present(data[@"backup"],@"words_text"))
            [rows addObject:[self action:@"settings-backup-old"
                title:Present(data[@"backup"],@"words_action") ?: @""
                run:^{ [weakSelf typeOldWords]; }]];
        if ([data[@"can_join"] boolValue])
            [rows addObject:@{@"id":@"settings-join-device",
                @"title":@"Link to my other device"}];
        [self addConfirmation:rows];
        for (NSDictionary *device in data[@"devices"]) {
            NSString *leaf = device[@"leaf"];
            NSString *role = [device[@"this"] boolValue]
                ? @"This device" : @"Linked device";
            if ([device[@"primary"] boolValue])
                role = [role stringByAppendingString:@" · Primary"];
            [rows addObject:@{@"id":[@"device-"
                stringByAppendingString:leaf],@"title":device[@"name"],
                @"detail":[NSString stringWithFormat:@"%@\n%@\nID: %@",
                    role,Registration(device),leaf]}];
            if (![device[@"this"] boolValue]) {
                NSString *identifier = [@"settings-remove-"
                    stringByAppendingString:leaf];
                [rows addObject:[self action:identifier
                    title:[@"Remove " stringByAppendingString:
                        device[@"name"]] run:^{
                        [weakSelf beginRemoval:leaf];
                    }]];
            }
        }
        if (Present(data,@"history")) [rows addObject:@{
            @"id":@"settings-history",@"title":data[@"history"]}];
        for (NSString *line in data[@"history_details"])
            [rows addObject:@{@"id":[@"history-"
                stringByAppendingString:line],@"title":line}];
        if ([data[@"retry_history"] boolValue])
            [rows addObject:@{@"id":@"settings-history-retry",
                @"title":@"Get older messages"}];
        for (NSDictionary *job in data[@"transfers"])
            [rows addObject:@{@"id":[NSString stringWithFormat:
                @"transfer-%@-%@",job[@"chat"],job[@"device"]],
                @"title":job[@"label"],@"detail":
                [NSString stringWithFormat:@"%@\n%@ · %@",
                    job[@"status"],job[@"device_name"],job[@"device"]]}];
        for (NSString *direction in @[@"previous",@"next"]) {
            NSString *key = [direction
                stringByAppendingString:@"_transfers"];
            if (Present(data,key)) [rows addObject:@{@"id":key,
                @"title":[direction isEqual:@"next"]
                    ? @"Next transfers" : @"Previous transfers",
                @"page":@"transfers",@"cursor":data[key]}];
        }
    }
    return rows;
}
- (void)typeOldWords {
    if ([self.owner run:@{@"op":@"backup_old"}])
        [self.owner show:@"backup-old"];
}
- (void)addConfirmation:(NSMutableArray *)rows {
    NSDictionary *confirmation = Present(self.owner.data,@"confirmation");
    if (!confirmation) {
        NSString *sas = Present(self.owner.data,@"sas");
        if (sas) [rows addObject:@{@"id":@"settings-secondary-sas",
            @"title":[@"Compare: " stringByAppendingString:sas],
            @"detail":@"Confirm this code on your primary device"}];
        return;
    }
    [rows addObject:@{@"id":@"settings-link-sas",@"title":
        [NSString stringWithFormat:@"Compare: %@",
            confirmation[@"sas"]],@"detail":
            confirmation[@"display_name"] ?: confirmation[@"name"]}];
    __weak ImSettingsDevicesPage *weakSelf = self;
    for (NSNumber *accept in @[@YES,@NO])
        [rows addObject:[self action:[accept boolValue]
            ? @"settings-link-accept" : @"settings-link-reject"
            title:[accept boolValue] ? @"They match" : @"Do not link"
            run:^{
                ImSettingsDevicesPage *page = weakSelf;
                if (!page || ![Present(page.owner.data,@"confirmation")
                    isEqual:confirmation]) return;
                page.submitting = YES; page.submitted = 0;
                [page.owner run:@{@"op":@"confirm_link",
                    @"name":confirmation[@"name"],
                    @"sas":confirmation[@"sas"],
                    @"expires_at":confirmation[@"expires_at"],
                    @"accept":accept}];
            }]];
}
- (void)configure:(UITableViewCell *)cell row:(NSDictionary *)row {
    [super configure:cell row:row];
    if (row[@"qr"]) {
        CGFloat side = [self qrSide];
        self.qr.frame = CGRectMake(0,0,side,side);
        cell.accessoryView = self.qr;
        cell.isAccessibilityElement = NO;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
    }
    if ([row[@"id"] isEqual:@"settings-add-device"] &&
        Present(self.owner.data,@"link_problem")) {
        cell.userInteractionEnabled = NO;
        cell.accessibilityTraits |= UIAccessibilityTraitNotEnabled;
    }
    if (row[@"button"] || row[@"field"]) {
        BOOL pending = [self.owner.data[@"busy"] boolValue] ||
            [self.owner.data[@"biometric_pending"] boolValue];
        cell.userInteractionEnabled = !pending;
        if (row[@"button"]) [row[@"button"] setEnabled:!pending];
        if (row[@"field"]) [row[@"field"] setEnabled:!pending];
    }
}
- (CGFloat)qrSide {
    CGFloat height = self.tableView.bounds.size.height -
        self.tableView.adjustedContentInset.top -
        self.tableView.adjustedContentInset.bottom;
    return MAX(80,MIN(320,MIN(self.tableView.bounds.size.width - 72,
        height - 32)));
}
- (CGFloat)tableView:(UITableView *)tableView
    heightForRowAtIndexPath:(NSIndexPath *)path {
    if ([self.kind isEqual:@"link"] && self.qr.image && path.row == 0)
        return [self qrSide] + 16;
    return [super tableView:tableView heightForRowAtIndexPath:path];
}
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    if (self.qr.image) {
        CGFloat side = [self qrSide];
        if (fabs(self.qr.bounds.size.width - side) > 0.5) {
            self.qr.frame = CGRectMake(0,0,side,side);
            [self.tableView beginUpdates]; [self.tableView endUpdates];
        }
    }
}
- (void)select:(NSDictionary *)row {
    if ([row[@"id"] isEqual:@"settings-add-device"]) {
        if ([self.owner run:@{@"op":@"begin_link"}])
            [self.owner show:@"authorize"];
    } else if ([row[@"id"] isEqual:@"settings-join-device"])
        [self.owner show:@"join"];
    else if ([row[@"id"] isEqual:@"settings-history-retry"])
        [self.owner run:@{@"op":@"history_retry"}];
    else [super select:row];
}
- (void)beginRemoval:(NSString *)leaf {
    if ([self.owner run:@{@"op":@"begin_remove",@"leaf":leaf}])
        [self.owner show:@"authorize"];
}
- (NSUInteger)limitOf:(UITextField *)field {
    return field == self.deviceName ? 32 : [super limitOf:field];
}
- (BOOL)textFieldShouldReturn:(UITextField *)field {
    if (field == self.password) [self submitPassword];
    else if (field == self.code || field == self.deviceName)
        [self submitJoin];
    else return [super textFieldShouldReturn:field];
    return NO;
}
- (void)submitPassword {
    if (self.completed || [self.owner.data[@"busy"] boolValue]) return;
    self.submitting = YES; self.submitted = 0;
    BOOL accepted = [self.owner password:self.password.text ?: @""
        request:[self.authorization[@"request"] unsignedLongLongValue]];
    [self.password resignFirstResponder];
    self.password.text = @"";
    [self.password.undoManager removeAllActions];
    if (!accepted) self.submitting = NO;
}
- (void)useBiometrics {
    if (self.completed) return;
    self.submitting = YES; self.submitted = 0;
    if (![self.owner biometrics:
        [self.authorization[@"request"] unsignedLongLongValue]])
        self.submitting = NO;
}
- (void)submitJoin {
    if (self.completed || [self.owner.data[@"busy"] boolValue]) return;
    self.submitting = YES; self.submitted = 0;
    if ([self.owner joinCode:self.code.text ?: @""
        name:self.deviceName.text ?: @""]) {
        self.code.text = @"";
        [self.code.undoManager removeAllActions];
    } else self.submitting = NO;
}
- (void)copyCode {
    NSString *current = [self.owner linkCode];
    if (!current || ![current isEqual:self.shownCode]) return;
    NSDate *expiry = [NSDate dateWithTimeIntervalSince1970:
        [self.owner.data[@"expires_at"] doubleValue]];
    if (expiry.timeIntervalSinceNow <= 0) return;
    [UIPasteboard.generalPasteboard setItems:@[
        @{@"public.utf8-plain-text":current}]
        options:@{UIPasteboardOptionLocalOnly:@YES,
            UIPasteboardOptionExpirationDate:expiry}];
}
- (void)refresh {
    [super refresh];
    if (self.completed || !self.submitting) return;
    NSDictionary *data = self.owner.data;
    uint64_t submitted = [data[@"submitted_request"]
        unsignedLongLongValue];
    if (!self.submitted) self.submitted = submitted;
    if ([self.kind isEqual:@"authorize"] &&
        [self.authorization[@"kind"] isEqual:@"link"] &&
        [data[@"has_code"] boolValue]) {
        self.completed = YES;
        [self clearSensitiveContent];
        [self.view endEditing:YES];
        [self.owner cancelDeviceForm];
        [self.owner replaceDevicePage:@"link"];
    } else if (self.submitted &&
        [data[@"request"] unsignedLongLongValue] == self.submitted &&
        ![data[@"busy"] boolValue]) {
        self.submitting = NO;
        if (!Present(data,@"error")) {
            self.completed = YES;
            [self clearSensitiveContent];
            [self.view endEditing:YES];
            [self.owner cancelDeviceForm];
            [self.owner returnToDevices];
        }
    }
}
@end
