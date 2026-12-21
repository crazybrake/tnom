#import "Settings.h"
#import "SettingsDevices.h"
#import "Background.h"

@interface ImSettings ()
@property(nonatomic, weak) UINavigationController *navigation;
@property(nonatomic, weak)
    id<UINavigationControllerDelegate> previousDelegate;
@property(nonatomic) BOOL previousBarHidden;
@property(nonatomic) uint64_t token;
@property(nonatomic) BOOL closing;
@property(nonatomic) BOOL needsRefresh;
@property(nonatomic, readwrite, strong) NSDictionary *data;
@end

static id Value(NSDictionary *data, NSString *key) {
    id value = data[key];
    return value == NSNull.null ? nil : value;
}

@implementation ImSettings
- (instancetype)initWithNavigation:(UINavigationController *)navigation {
    if ((self = [super init])) self.navigation = navigation;
    return self;
}
- (BOOL)isShowing { return self.token != 0; }
- (NSDictionary *)read {
    size_t length = im_ios_settings_snapshot(self.token, NULL, 0);
    if (!length || length > 256 * 1024) return nil;
    NSMutableData *bytes = [NSMutableData dataWithLength:length];
    size_t copied = im_ios_settings_snapshot(self.token,
        bytes.mutableBytes, bytes.length);
    if (!copied || copied > bytes.length) return nil;
    bytes.length = copied;
    id result = [NSJSONSerialization JSONObjectWithData:bytes
        options:0 error:nil];
    return [result isKindOfClass:NSDictionary.class] ? result : nil;
}
- (void)openSource:(uint64_t)source {
    if (self.isShowing || self.closing ||
        self.navigation.transitionCoordinator ||
        self.navigation.viewControllers.count != 1) return;
    self.token = im_ios_settings_open(source);
    if (!self.token) return;
    self.previousDelegate = self.navigation.delegate;
    self.previousBarHidden = self.navigation.navigationBarHidden;
    self.data = [self read];
    if (!self.data) { [self close]; return; }
    self.navigation.delegate = self;
    [self.navigation.view endEditing:YES];
    [self show:[self.data[@"initial_devices"] boolValue]
        ? @"devices" : @"root"];
}
- (ImSettingsPage *)page:(NSString *)kind {
    BOOL device = [@[@"devices",@"authorize",@"join",@"link"]
        containsObject:kind];
    ImSettingsPage *page = device
        ? [[ImSettingsDevicesPage alloc]
            initWithStyle:UITableViewStyleInsetGrouped]
        : [[ImSettingsPage alloc]
            initWithStyle:UITableViewStyleInsetGrouped];
    page.kind = kind; page.owner = self; return page;
}
- (void)show:(NSString *)kind {
    [self.navigation pushViewController:[self page:kind] animated:
        !UIAccessibilityIsReduceMotionEnabled()];
}
- (void)showServer:(NSString *)key {
    if ([self run:@{@"op":@"select_server", @"key":key}])
        [self show:@"server"];
}
- (void)replaceDevicePage:(NSString *)kind {
    UIViewController *source = self.navigation.topViewController;
    uint64_t token = self.token;
    __weak ImSettings *weakSelf = self;
    void (^replace)(void) = ^{
        ImSettings *owner = weakSelf;
        if (!owner.isShowing || owner.token != token ||
            owner.navigation.topViewController != source) return;
        NSMutableArray *pages = [owner.navigation.viewControllers
            mutableCopy];
        if (!pages.count) return;
        pages[pages.count - 1] = [owner page:kind];
        [owner.navigation setViewControllers:pages animated:
            !UIAccessibilityIsReduceMotionEnabled()];
    };
    id<UIViewControllerTransitionCoordinator> transition =
        self.navigation.transitionCoordinator;
    if (transition) [transition animateAlongsideTransition:nil
        completion:^(id<UIViewControllerTransitionCoordinatorContext> c) {
            replace();
        }];
    else replace();
}
- (void)returnToDevices {
    for (UIViewController *page in self.navigation.viewControllers) {
        if ([page isKindOfClass:ImSettingsPage.class] &&
            [((ImSettingsPage *)page).kind isEqual:@"devices"]) {
            [self.navigation popToViewController:page animated:
                !UIAccessibilityIsReduceMotionEnabled()];
            return;
        }
    }
    [self replaceDevicePage:@"devices"];
}
- (NSString *)linkCode {
    size_t length = im_ios_settings_code(self.token,NULL,0);
    if (!length || length > 256 * 1024) return nil;
    NSMutableData *data = [NSMutableData dataWithLength:length];
    size_t copied = im_ios_settings_code(self.token,
        data.mutableBytes,data.length);
    NSString *code = copied == length ? [[NSString alloc]
        initWithData:data encoding:NSUTF8StringEncoding] : nil;
    [data resetBytesInRange:NSMakeRange(0,data.length)];
    return code;
}
- (BOOL)password:(NSString *)password request:(uint64_t)request {
    NSMutableData *data = [[password dataUsingEncoding:
        NSUTF8StringEncoding] mutableCopy];
    BOOL accepted = im_ios_settings_password(self.token,request,
        data.bytes,data.length);
    [data resetBytesInRange:NSMakeRange(0,data.length)];
    [self poll]; return accepted;
}
- (BOOL)joinCode:(NSString *)code name:(NSString *)name {
    NSMutableData *data = [[code dataUsingEncoding:
        NSUTF8StringEncoding] mutableCopy];
    NSData *label = [name dataUsingEncoding:NSUTF8StringEncoding];
    BOOL accepted = im_ios_settings_join(self.token,data.bytes,
        data.length,label.bytes,label.length);
    [data resetBytesInRange:NSMakeRange(0,data.length)];
    [self poll]; return accepted;
}
- (BOOL)biometrics:(uint64_t)request {
    BOOL accepted = im_ios_settings_biometrics(self.token,request);
    [self poll]; return accepted;
}
- (void)cancelDeviceForm {
    im_ios_settings_cancel_authorization(self.token);
    self.needsRefresh = YES;
}
- (void)suspend {
    self.needsRefresh = YES;
    UIViewController *top = self.navigation.topViewController;
    for (UIViewController *page in self.navigation.viewControllers)
        if ([page isKindOfClass:ImSettingsPage.class])
            [(ImSettingsPage *)page clearSensitiveContent];
    if ([top isKindOfClass:ImSettingsPage.class] &&
        [@[@"authorize",@"join"] containsObject:
            ((ImSettingsPage *)top).kind]) {
        [self cancelDeviceForm];
        id<UIViewControllerTransitionCoordinator> transition =
            self.navigation.transitionCoordinator;
        __weak ImSettings *weakSelf = self;
        void (^back)(void) = ^{
            ImSettings *owner = weakSelf;
            if (owner.navigation.topViewController == top)
                [owner.navigation popViewControllerAnimated:NO];
        };
        if (transition) [transition animateAlongsideTransition:nil
            completion:^(
                id<UIViewControllerTransitionCoordinatorContext> c) {
                back();
            }];
        else back();
    }
}
- (BOOL)run:(NSDictionary *)request {
    if (!self.isShowing) return NO;
    NSData *bytes = [NSJSONSerialization dataWithJSONObject:request
        options:0 error:nil];
    if (!bytes || bytes.length > 65536) return NO;
    BOOL accepted = im_ios_settings_action(self.token,
        bytes.bytes, bytes.length);
    [self poll];
    return accepted;
}
- (void)poll {
    if (!self.isShowing) return;
    NSDictionary *data = [self read];
    if (!data) { [self close]; return; }
    if ([self.data isEqual:data] && !self.needsRefresh) return;
    self.needsRefresh = NO;
    self.data = data;
    for (UIViewController *page in self.navigation.viewControllers) {
        if ([page isKindOfClass:ImSettingsPage.class])
            [(ImSettingsPage *)page refresh];
    }
}
- (void)finish {
    uint64_t token = self.token;
    self.token = 0;
    self.data = nil;
    if (token) im_ios_settings_close(token);
    self.navigation.delegate = self.previousDelegate;
    [self.navigation setNavigationBarHidden:self.previousBarHidden
        animated:NO];
}
- (void)close {
    if (!self.isShowing) return;
    self.closing = YES;
    for (UIViewController *page in self.navigation.viewControllers)
        if ([page isKindOfClass:ImSettingsPage.class])
            [(ImSettingsPage *)page clearSensitiveContent];
    [self.navigation.view endEditing:YES];
    [self.navigation.topViewController dismissViewControllerAnimated:NO
        completion:nil];
    id<UIViewControllerTransitionCoordinator> transition =
        self.navigation.transitionCoordinator;
    [self finish];
    for (UIViewController *page in self.navigation.viewControllers)
        if ([page isKindOfClass:ImSettingsPage.class])
            [(ImSettingsPage *)page refresh];
    __weak ImSettings *weakSelf = self;
    void (^restore)(void) = ^{
        ImSettings *owner = weakSelf;
        if (!owner || owner.isShowing) return;
        UIViewController *root =
            owner.navigation.viewControllers.firstObject;
        if (root) [owner.navigation setViewControllers:@[root]
            animated:NO];
        owner.closing = NO;
    };
    if (transition) [transition animateAlongsideTransition:nil
        completion:^(id<UIViewControllerTransitionCoordinatorContext> c) {
            restore();
        }];
    else restore();
}
- (void)navigationController:(UINavigationController *)navigation
    willShowViewController:(UIViewController *)controller
                  animated:(BOOL)animated {
    [navigation setNavigationBarHidden:
        ![controller isKindOfClass:ImSettingsPage.class]
        animated:animated];
}
- (void)navigationController:(UINavigationController *)navigation
    didShowViewController:(UIViewController *)controller
                 animated:(BOOL)animated {
    if (![controller isKindOfClass:ImSettingsPage.class])
        [self finish];
}
@end

@interface ImSettingsField : UITextField
@property(nonatomic, weak) ImSettingsPage *page;
@end
@implementation ImSettingsField
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back = [UIKeyCommand keyCommandWithInput:UIKeyInputEscape
        modifierFlags:0 action:@selector(settingsBack:)];
    back.wantsPriorityOverSystemBehavior = YES;
    return [(super.keyCommands ?: @[]) arrayByAddingObject:back];
}
- (void)settingsBack:(UIKeyCommand *)command {
    [self.page.navigationController popViewControllerAnimated:
        !UIAccessibilityIsReduceMotionEnabled()];
}
@end

@interface ImSettingsPage ()
@property(nonatomic, strong) NSArray<NSDictionary *> *shownRows;
@property(nonatomic, strong) UILabel *errorLabel;
@property(nonatomic, strong) UISwitch *codeWarning;
@property(nonatomic, strong) UITextField *serverAlias;
@property(nonatomic, copy) NSString *serverKey;
@end

@implementation ImSettingsPage
- (void)viewDidLoad {
    [super viewDidLoad];
    self.title = @{@"root":@"Settings", @"appearance":@"Appearance",
        @"connection":@"Connection", @"devices":@"Devices",
        @"servers":@"Servers", @"server":@"Server"}[self.kind];
    self.tableView.keyboardDismissMode =
        UIScrollViewKeyboardDismissModeInteractive;
    self.tableView.allowsFocus = YES;
    self.tableView.remembersLastFocusedIndexPath = YES;
    self.tableView.estimatedRowHeight = 56;
    self.errorLabel = [UILabel new];
    self.errorLabel.font = [UIFont preferredFontForTextStyle:
        UIFontTextStyleBody];
    self.errorLabel.adjustsFontForContentSizeCategory = YES;
    self.errorLabel.numberOfLines = 0;
    self.errorLabel.textColor = UIColor.systemRedColor;
    self.errorLabel.accessibilityIdentifier = @"settings-error";
    [self prepareControls];
    [self refresh];
}
- (void)prepareControls {
    if ([self.kind isEqual:@"server"]) {
        NSDictionary *server = Value(self.owner.data,@"selected_server");
        self.serverKey = server[@"key"];
        self.serverAlias = [self field:@"settings-server-alias"
            placeholder:@"Local server name" secure:NO];
        self.serverAlias.text = Value(server,@"alias") ?: @"";
    }
    if ([self.kind isEqual:@"connection"])
        self.bridgeLine = [self field:@"settings-bridge-input"
            placeholder:@"obfs4 ... or webtunnel ..." secure:NO];
}
- (void)clearSensitiveContent {}

- (UITextField *)field:(NSString *)identifier
           placeholder:(NSString *)placeholder secure:(BOOL)secure {
    ImSettingsField *field = [ImSettingsField new];
    field.page = self;
    field.delegate = self;
    field.placeholder = placeholder;
    field.accessibilityIdentifier = identifier;
    field.accessibilityLabel = placeholder;
    field.font = [UIFont preferredFontForTextStyle:UIFontTextStyleBody];
    field.adjustsFontForContentSizeCategory = YES;
    field.secureTextEntry = secure;
    field.autocorrectionType = UITextAutocorrectionTypeNo;
    field.autocapitalizationType = UITextAutocapitalizationTypeNone;
    field.returnKeyType = UIReturnKeyDone;
    return field;
}
- (BOOL)canBecomeFirstResponder { return YES; }
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back = [UIKeyCommand keyCommandWithInput:
        UIKeyInputEscape modifierFlags:0 action:@selector(settingsBack:)];
    back.wantsPriorityOverSystemBehavior = YES;
    return [(super.keyCommands ?: @[]) arrayByAddingObject:back];
}
- (void)settingsBack:(UIKeyCommand *)command {
    [self.navigationController popViewControllerAnimated:
        !UIAccessibilityIsReduceMotionEnabled()];
}
- (NSArray<NSDictionary *> *)rows {
    NSDictionary *data = self.owner.data;
    if ([data[@"overflow"] boolValue]) return @[];
    if ([self.kind isEqual:@"root"]) return @[
        @{@"id":@"settings-appearance", @"title":@"Appearance",
          @"push":@"appearance"},
        @{@"id":@"settings-notifications", @"title":@"Notifications"},
        @{@"id":@"settings-connection", @"title":@"Connection",
          @"detail":Value(data, @"connection") ?: @"",
          @"push":@"connection"},
        @{@"id":@"settings-devices", @"title":@"Devices",
          @"push":@"devices"},
        @{@"id":@"settings-code-warning",
          @"title":@"Warn before a code goes into a chat"}
    ];
    NSMutableArray *rows = [NSMutableArray new];
    if ([self.kind isEqual:@"appearance"]) {
        NSArray *names = @[@"System", @"Light", @"Dark"];
        NSArray *ids = @[@"system", @"light", @"dark"];
        for (NSUInteger n = 0; n < names.count; ++n)
            [rows addObject:@{@"id":[@"settings-theme-"
                stringByAppendingString:ids[n]], @"title":names[n],
                @"theme":@(n), @"detail":@"Appearance"}];
        [rows addObject:@{@"id":@"settings-background-default",
            @"title":@"Default background", @"color":NSNull.null}];
        for (NSDictionary *color in data[@"palette"])
            [rows addObject:@{@"id":[@"settings-background-"
                stringByAppendingString:color[@"name"]],
                @"title":[color[@"name"] stringByAppendingString:
                    @" background"], @"color":color[@"color"]}];
    }
    if ([self.kind isEqual:@"connection"]) {
        [rows addObject:@{@"id":@"settings-connection-summary",
            @"title":@"Servers", @"push":@"servers",
            @"detail":Value(data,@"connection") ?: @""}];
        [rows addObject:@{@"id":@"settings-bridge-off",
            @"title":@"No bridge", @"bridge":@"off"}];
        [rows addObject:@{@"id":@"settings-bridge-snowflake",
            @"title":@"Snowflake", @"bridge":@"snowflake"}];
        [rows addObject:@{@"id":@"settings-bridge-line", @"title":@"",
            @"field":self.bridgeLine}];
        [rows addObject:@{@"id":@"settings-add-bridge",
            @"title":@"Add bridge line"}];
        if (Value(data,@"tor_hint")) [rows addObject:@{
            @"id":@"settings-tor-hint", @"title":data[@"tor_hint"]}];
        NSUInteger n = 0;
        for (NSString *line in data[@"tor"])
            [rows addObject:@{@"id":[NSString stringWithFormat:
                @"tor-line-%lu", (unsigned long)n++], @"title":line}];
    }
    if ([self.kind isEqual:@"servers"]) {
        for (NSDictionary *server in data[@"servers"])
            [rows addObject:@{@"id":[@"server-" stringByAppendingString:
                server[@"key"]], @"title":server[@"label"],
                @"detail":server[@"status"], @"server":server[@"key"],
                @"connected":server[@"connected"],
                @"connecting":server[@"connecting"]}];
        for (NSString *direction in @[@"previous", @"next"]) {
            NSString *key = [direction
                stringByAppendingString:@"_servers"];
            if (Value(data,key)) [rows addObject:@{@"id":key,
                @"title":[direction isEqual:@"next"]
                    ? @"Next servers" : @"Previous servers",
                @"page":@"servers", @"cursor":data[key]}];
        }
        if (!rows.count) [rows addObject:@{@"id":@"settings-no-servers",
            @"title":@"No servers"}];
    }
    if ([self.kind isEqual:@"server"]) {
        NSDictionary *server = Value(data,@"selected_server");
        if (!server || ![server[@"key"] isEqual:self.serverKey])
            return @[@{@"id":@"settings-server-missing",
                @"title":@"Server is no longer available"}];
        NSArray *facts = @[
            @[@"name",@"Name",server[@"label"]],
            @[@"status",@"Status",server[@"status"]],
            @[@"address",@"Address",server[@"endpoint"]],
            @[@"route",@"Route",server[@"route"]],
            @[@"transport",@"Transport",server[@"transport"]],
            @[@"protocol",@"Client protocol",[NSString stringWithFormat:
                @"tnom v%@",server[@"client_protocol"]]],
            @[@"access",@"Server access",[server[@"registered"] boolValue]
                ? @"Registered" : @"Not registered"],
            @[@"tokens",@"Chat tokens",[server[@"chat_tokens"]
                stringValue]]
        ];
        for (NSArray *fact in facts)
            [rows addObject:@{@"id":[@"settings-server-"
                stringByAppendingString:fact[0]],
                @"title":fact[1], @"detail":fact[2]}];
        [rows addObject:@{@"id":@"settings-server-reconnect",
            @"title":@"Reconnect", @"reconnect":self.serverKey}];
        [rows addObject:@{@"id":@"settings-server-name-field",
            @"title":@"", @"field":self.serverAlias}];
        [rows addObject:@{@"id":@"settings-server-save-name",
            @"title":@"Save local name"}];
    }
    if ([self.kind isEqual:@"devices"])
        for (NSDictionary *device in data[@"devices"])
            [rows addObject:@{@"id":device[@"leaf"],
                @"title":device[@"name"],
                @"detail":[device[@"this"] boolValue]
                    ? @"This device" : @"Linked device"}];
    return rows;
}
- (void)refresh {
    if (!self.isViewLoaded) return;
    NSArray *rows = [self rows];
    BOOL same = [[rows valueForKey:@"id"] isEqual:
        [self.shownRows valueForKey:@"id"]];
    self.shownRows = rows;
    if (!same) [self.tableView reloadData];
    else for (NSIndexPath *path in self.tableView.indexPathsForVisibleRows)
        [self configure:[self.tableView cellForRowAtIndexPath:path]
                   row:rows[path.row]];
    NSString *error = Value(self.owner.data, @"error");
    if (![self.errorLabel.text isEqual:error]) {
        self.errorLabel.text = error;
        if (error.length) {
            CGFloat width = MAX(1, self.tableView.bounds.size.width - 40);
            CGSize size = [self.errorLabel sizeThatFits:
                CGSizeMake(width, CGFLOAT_MAX)];
            self.errorLabel.frame = CGRectMake(20, 8, width,
                size.height + 16);
            self.tableView.tableHeaderView = self.errorLabel;
        } else self.tableView.tableHeaderView = nil;
    }
}
- (void)configure:(UITableViewCell *)cell row:(NSDictionary *)row {
    cell.accessibilityIdentifier = row[@"id"];
    cell.textLabel.text = row[@"title"];
    cell.detailTextLabel.text = row[@"detail"];
    cell.textLabel.numberOfLines = row[@"server"] ? 1 : 0;
    cell.textLabel.lineBreakMode = row[@"server"]
        ? NSLineBreakByTruncatingTail : NSLineBreakByWordWrapping;
    cell.detailTextLabel.textColor = UIColor.secondaryLabelColor;
    [cell.detailTextLabel.layer removeAnimationForKey:@"server-progress"];
    if (row[@"server"]) {
        BOOL connecting = [row[@"connecting"] boolValue];
        cell.detailTextLabel.textColor = connecting
            ? UIColor.systemOrangeColor
            : ([row[@"connected"] boolValue]
                ? UIColor.systemGreenColor : UIColor.systemRedColor);
        if (connecting && !UIAccessibilityIsReduceMotionEnabled()) {
            CABasicAnimation *pulse = [CABasicAnimation
                animationWithKeyPath:@"opacity"];
            pulse.fromValue = @1; pulse.toValue = @0.45;
            pulse.duration = 0.8; pulse.autoreverses = YES;
            pulse.repeatCount = HUGE_VALF;
            [cell.detailTextLabel.layer addAnimation:pulse
                forKey:@"server-progress"];
        }
    }
    cell.detailTextLabel.numberOfLines = 0;
    cell.textLabel.font = [UIFont preferredFontForTextStyle:
        UIFontTextStyleBody];
    cell.detailTextLabel.font = [UIFont preferredFontForTextStyle:
        UIFontTextStyleFootnote];
    cell.textLabel.adjustsFontForContentSizeCategory = YES;
    cell.detailTextLabel.adjustsFontForContentSizeCategory = YES;
    cell.accessoryType = (row[@"push"] || row[@"server"]) ?
        UITableViewCellAccessoryDisclosureIndicator :
        UITableViewCellAccessoryNone;
    cell.selectionStyle = UITableViewCellSelectionStyleDefault;
    cell.userInteractionEnabled = YES;
    cell.accessibilityTraits = UIAccessibilityTraitNone;
    if (row[@"reconnect"] ||
        [row[@"id"] isEqual:@"settings-server-save-name"]) {
        cell.userInteractionEnabled =
            ![self.owner.data[@"busy"] boolValue];
        cell.accessibilityTraits |= UIAccessibilityTraitButton;
        if (!cell.userInteractionEnabled)
            cell.detailTextLabel.text =
                @"Waiting for the current operation…";
    }
    cell.isAccessibilityElement = YES;
    if (row[@"button"]) {
        UIButton *button = row[@"button"];
        CGFloat width = MAX(80,self.tableView.bounds.size.width - 72);
        CGSize size = [button.titleLabel sizeThatFits:
            CGSizeMake(width,CGFLOAT_MAX)];
        button.frame = CGRectMake(0,0,width,MAX(44,size.height + 16));
        if (cell.accessoryView != button) cell.accessoryView = button;
        cell.isAccessibilityElement = NO;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
        return;
    }
    if (row[@"field"]) {
        UITextField *field = row[@"field"];
        field.frame = CGRectMake(0, 0,
            MAX(80, self.tableView.bounds.size.width - 72),
            MAX(44, field.font.lineHeight + 16));
        if (cell.accessoryView != field) cell.accessoryView = field;
        cell.isAccessibilityElement = NO;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
        return;
    }
    if ([row[@"id"] isEqual:@"settings-code-warning"]) {
        if (!self.codeWarning) {
            self.codeWarning = [UISwitch new];
            self.codeWarning.accessibilityIdentifier =
                @"settings-code-warning-switch";
            self.codeWarning.accessibilityLabel = row[@"title"];
            [self.codeWarning addTarget:self action:@selector(warning:)
                forControlEvents:UIControlEventValueChanged];
        }
        self.codeWarning.enabled = ![self.owner.data[@"busy"] boolValue];
        if (self.codeWarning.enabled)
            self.codeWarning.on =
                [self.owner.data[@"code_warning"] boolValue];
        cell.accessoryView = self.codeWarning;
        cell.isAccessibilityElement = NO;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
        return;
    }
    cell.accessoryView = nil;
    BOOL chosen = NO;
    if (row[@"theme"]) {
        chosen = [row[@"theme"] isEqual:self.owner.data[@"theme"]];
        cell.userInteractionEnabled =
            ![self.owner.data[@"preference_pending"] boolValue];
        if (!cell.userInteractionEnabled)
            cell.detailTextLabel.text = @"Saving appearance…";
    }
    if (row[@"color"]) {
        chosen = [row[@"color"] isEqual:
            self.owner.data[@"background"] ?: NSNull.null];
        if ([self.owner.data[@"busy"] boolValue]) {
            cell.userInteractionEnabled = NO;
            cell.detailTextLabel.text =
                @"Waiting for the current operation…";
        }
    }
    if (row[@"bridge"]) chosen = [row[@"bridge"] isEqual:
        self.owner.data[@"bridge_mode"]];
    if (chosen) {
        cell.accessoryType = UITableViewCellAccessoryCheckmark;
        cell.accessibilityTraits |= UIAccessibilityTraitSelected;
    }
    if (!cell.userInteractionEnabled)
        cell.accessibilityTraits |= UIAccessibilityTraitNotEnabled;
}
- (CGFloat)tableView:(UITableView *)tableView
    heightForRowAtIndexPath:(NSIndexPath *)path {
    UITextField *field = self.shownRows[path.row][@"field"];
    UIButton *button = self.shownRows[path.row][@"button"];
    if (button) {
        CGFloat width = MAX(80,tableView.bounds.size.width - 72);
        CGSize size = [button.titleLabel sizeThatFits:
            CGSizeMake(width,CGFLOAT_MAX)];
        return MAX(44,size.height + 24);
    }
    return field ? MAX(44, field.font.lineHeight + 24)
        : UITableViewAutomaticDimension;
}
- (void)warning:(UISwitch *)control {
    if (![self.owner run:@{@"op":@"code_warning", @"on":@(control.on)}])
        [self refresh];
}
- (BOOL)textFieldShouldReturn:(UITextField *)field {
    if (field == self.bridgeLine) [self addBridge];
    else if (field == self.serverAlias) [self saveServerName];
    return NO;
}
- (void)saveServerName {
    if (self.serverKey && [self.owner run:@{@"op":@"server_alias",
        @"key":self.serverKey, @"alias":self.serverAlias.text ?: @""}])
        [self.serverAlias resignFirstResponder];
}
- (void)addBridge {
    if ([self.owner run:@{@"op":@"add_bridge",
        @"line":self.bridgeLine.text ?: @""}]) self.bridgeLine.text = @"";
}
- (NSInteger)tableView:(UITableView *)tableView
    numberOfRowsInSection:(NSInteger)section {
    return self.shownRows.count;
}
- (UITableViewCell *)tableView:(UITableView *)tableView
        cellForRowAtIndexPath:(NSIndexPath *)path {
    UITableViewCell *cell = [tableView dequeueReusableCellWithIdentifier:
        @"settings-row"];
    if (!cell) cell = [[UITableViewCell alloc]
        initWithStyle:UITableViewCellStyleSubtitle
        reuseIdentifier:@"settings-row"];
    [self configure:cell row:self.shownRows[path.row]];
    return cell;
}
- (NSString *)tableView:(UITableView *)tableView
    titleForFooterInSection:(NSInteger)section {
    return [self.kind isEqual:@"root"]
        ? self.owner.data[@"version"] : nil;
}
- (void)tableView:(UITableView *)tableView
    didSelectRowAtIndexPath:(NSIndexPath *)path {
    [tableView deselectRowAtIndexPath:path animated:YES];
    [self select:self.shownRows[path.row]];
}
- (void)select:(NSDictionary *)row {
    if (row[@"theme"]) [self.owner run:@{@"op":@"theme",
        @"choice":row[@"theme"]}];
    else if (row[@"color"]) [self.owner run:@{@"op":@"background",
        @"color":row[@"color"]}];
    else if (row[@"bridge"]) [self.owner run:@{@"op":@"bridges",
        @"mode":row[@"bridge"]}];
    else if ([row[@"id"] isEqual:@"settings-add-bridge"]) [self addBridge];
    else if (row[@"server"]) [self.owner showServer:row[@"server"]];
    else if (row[@"reconnect"]) [self.owner run:@{@"op":@"reconnect",
        @"key":row[@"reconnect"]}];
    else if ([row[@"id"] isEqual:@"settings-server-save-name"])
        [self saveServerName];
    else if (row[@"push"]) [self.owner show:row[@"push"]];
    else if ([row[@"id"] isEqual:@"settings-notifications"])
        im_native_notification_settings();
    else if (row[@"page"]) [self.owner run:@{@"op":@"page",
        @"collection":row[@"page"], @"cursor":row[@"cursor"]}];
}
@end
