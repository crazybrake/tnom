#import "Settings.h"
#import "LimitedField.h"
#import "SettingsDevices.h"
#import "Backup.h"
#import "Background.h"

@interface ImSettings ()
@property(nonatomic, weak) UINavigationController *navigation;
@property(nonatomic, weak)
    id<UINavigationControllerDelegate> previousDelegate;
@property(nonatomic) BOOL previousBarHidden;
@property(nonatomic, readwrite) uint64_t token;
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
    [self applyTheme];
    self.navigation.delegate = self;
    [self.navigation.view endEditing:YES];
    [self show:[self.data[@"initial_backup"] boolValue] ? @"backup"
        : [self.data[@"initial_connection"] boolValue]
        ? @"connection" : ([self.data[@"initial_devices"] boolValue]
            ? @"devices" : @"root")];
}
- (ImSettingsPage *)page:(NSString *)kind {
    BOOL device = [@[@"devices",@"authorize",@"join",@"link"]
        containsObject:kind];
    BOOL backup = [kind hasPrefix:@"backup"];
    ImSettingsPage *page = backup
        ? [[ImBackupPage alloc]
            initWithStyle:UITableViewStyleInsetGrouped]
        : device
        ? [[ImSettingsDevicesPage alloc]
            initWithStyle:UITableViewStyleInsetGrouped]
        : [[ImSettingsPage alloc]
            initWithStyle:UITableViewStyleInsetGrouped];
    page.kind = kind; page.owner = self;
    page.title = @{@"root":@"Settings", @"appearance":@"Appearance",
        @"connection":@"Connection", @"devices":@"Devices",
        @"servers":@"Servers", @"server":@"Server",
        @"backup":@"Backup", @"backup-words":@"Recovery key",
        @"backup-check":@"Recovery key"}[kind];
    return page;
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
- (void)applyTheme {
    NSInteger mode = [Value(self.data,@"theme") integerValue];
    UIUserInterfaceStyle style = mode == 2 ? UIUserInterfaceStyleDark
        : mode == 1 ? UIUserInterfaceStyleLight
        : UIUserInterfaceStyleUnspecified;
    UIWindow *window = self.navigation.view.window;
    if (window.overrideUserInterfaceStyle != style)
        window.overrideUserInterfaceStyle = style;
}
- (void)poll {
    if (!self.isShowing) return;
    NSDictionary *data = [self read];
    if (!data) { [self close]; return; }
    if ([self.data isEqual:data] && !self.needsRefresh) return;
    self.needsRefresh = NO;
    self.data = data;
    [self applyTheme];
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
@property(nonatomic, strong) UISwitch *bridgeSwitch;
@property(nonatomic, strong) UITextField *serverAlias;
@property(nonatomic, copy) NSString *serverKey;
@property(nonatomic, strong) UIButton *editNameButton;
@property(nonatomic) BOOL editingName;
@property(nonatomic) uint64_t nameRequest;
@property(nonatomic) uint64_t reconnectRequest;
@property(nonatomic, copy) NSString *reconnectMessage;
@property(nonatomic, copy) UIContentSizeCategory sizedCategory;
@property(nonatomic) BOOL valueLayoutPending;
@end

@implementation ImSettingsPage
- (void)viewDidLoad {
    [super viewDidLoad];
    self.tableView.keyboardDismissMode =
        UIScrollViewKeyboardDismissModeInteractive;
    self.tableView.allowsFocus = YES;
    self.tableView.remembersLastFocusedIndexPath = YES;
    self.tableView.estimatedRowHeight = 56;
    self.tableView.sectionFooterHeight = UITableViewAutomaticDimension;
    self.tableView.estimatedSectionFooterHeight = 28;
    [self.tableView registerClass:UITableViewHeaderFooterView.class
        forHeaderFooterViewReuseIdentifier:@"settings-footer"];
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
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if (self.valueLayoutPending) [self refresh];
}
- (void)traitCollectionDidChange:(UITraitCollection *)previous {
    [super traitCollectionDidChange:previous];
    if (previous && ![previous.preferredContentSizeCategory isEqual:
        self.traitCollection.preferredContentSizeCategory]) [self refresh];
}
- (void)prepareControls {
    if ([self.kind isEqual:@"server"]) {
        NSDictionary *server = Value(self.owner.data,@"selected_server");
        self.serverKey = server[@"key"];
        self.serverAlias = [self field:@"settings-server-alias"
            placeholder:@"Local server name" secure:NO];
        self.serverAlias.textAlignment = NSTextAlignmentRight;
        self.serverAlias.clearButtonMode = UITextFieldViewModeWhileEditing;
        self.bridgeLine = [self field:@"settings-bridge-input"
            placeholder:@"obfs4 ... or webtunnel ..." secure:NO];
        self.bridgeSwitch = [UISwitch new];
        self.bridgeSwitch.accessibilityIdentifier =
            @"settings-bridge-snowflake";
        self.bridgeSwitch.accessibilityLabel = @"Snowflake";
        [self.bridgeSwitch addTarget:self
            action:@selector(snowflakeChanged:)
            forControlEvents:UIControlEventValueChanged];
        self.editNameButton = [UIButton buttonWithType:UIButtonTypeSystem];
        [self.editNameButton setImage:[UIImage systemImageNamed:@"pencil"]
            forState:UIControlStateNormal];
        self.editNameButton.accessibilityIdentifier =
            @"settings-server-edit-name";
        self.editNameButton.accessibilityLabel = @"Edit name";
        [self.editNameButton addTarget:self
            action:@selector(beginNameEdit)
            forControlEvents:UIControlEventTouchUpInside];
    }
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
        @{@"id":@"settings-backup", @"title":@"Backup",
          @"push":@"backup"},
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
                @"theme":@(n), @"section":@0}];
        [rows addObject:@{@"id":@"settings-background-default",
            @"title":@"Default", @"color":NSNull.null, @"section":@1}];
        for (NSDictionary *color in data[@"palette"])
            [rows addObject:@{@"id":[@"settings-background-"
                stringByAppendingString:color[@"name"]],
                @"title":color[@"name"], @"color":color[@"color"],
                @"section":@1}];
    }
    if ([@[@"connection",@"servers"] containsObject:self.kind]) {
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
            @[@"name",@"Name",server[@"label"],@0],
            @[@"address",@"Address",server[@"endpoint"],@0],
            @[@"status",@"Status",self.reconnectRequest
                ? @"Reconnecting…" : server[@"status"],@1]
        ];
        for (NSArray *fact in facts) {
            NSMutableDictionary *row = [@{@"id":[@"settings-server-"
                stringByAppendingString:fact[0]], @"title":fact[1],
                @"detail":fact[2], @"section":fact[3], @"value":@YES}
                mutableCopy];
            if ([fact[0] isEqual:@"name"]) {
                if (self.editingName) {
                    [row removeObjectForKey:@"value"];
                    [row removeObjectForKey:@"detail"];
                    row[@"id"] = @"settings-server-name-input";
                    row[@"field"] = self.serverAlias;
                    row[@"name_field"] = @YES;
                } else row[@"edit_name"] = self.editNameButton;
            }
            [rows addObject:row];
        }
        if ([server[@"route"] isEqual:@"Tor"]) {
            [rows addObject:@{@"id":@"settings-bridge-switch",
                @"title":@"Snowflake", @"section":@1,
                @"bridge_switch":@YES}];
            NSString *status = [data[@"tor"] firstObject];
            if (status) [rows addObject:@{@"id":@"settings-tor-status",
                @"title":@"Tor", @"detail":status, @"section":@1,
                @"value":@YES}];
            [rows addObject:@{@"id":@"settings-bridge-line", @"title":@"",
                @"field":self.bridgeLine, @"section":@1}];
            [rows addObject:@{@"id":@"settings-add-bridge",
                @"title":@"Add bridge line", @"section":@1,
                @"action":@YES, @"bridge_action":@YES}];
        }
        [rows addObject:@{@"id":@"settings-server-reconnect",
            @"title":@"Reconnect", @"section":@2, @"action":@YES,
            @"reconnect":self.serverKey,
            @"reconnecting":@(self.reconnectRequest != 0)}];
    }
    if ([self.kind isEqual:@"devices"])
        for (NSDictionary *device in data[@"devices"])
            [rows addObject:@{@"id":device[@"leaf"],
                @"title":device[@"name"],
                @"detail":[device[@"this"] boolValue]
                    ? @"This device" : @"Linked device"}];
    return rows;
}
- (NSArray<NSDictionary *> *)sectionRows:(NSInteger)section {
    if (![@[@"server",@"appearance"] containsObject:self.kind])
        return self.shownRows;
    NSPredicate *match = [NSPredicate predicateWithBlock:
        ^BOOL(NSDictionary *row, NSDictionary *bindings) {
            return [row[@"section"] integerValue] == section;
        }];
    return [self.shownRows filteredArrayUsingPredicate:match];
}
- (NSDictionary *)rowAt:(NSIndexPath *)path {
    return [self sectionRows:path.section][path.row];
}
- (NSInteger)numberOfSectionsInTableView:(UITableView *)tableView {
    if ([self.owner.data[@"overflow"] boolValue]) return 1;
    if ([self.kind isEqual:@"server"] && self.shownRows.count > 1)
        return 3;
    if ([self.kind isEqual:@"appearance"])
        return 2;
    return 1;
}
- (void)refresh {
    if (!self.isViewLoaded) return;
    if (self.reconnectRequest && ![self.owner.data[@"busy"] boolValue] &&
        [self.owner.data[@"request"] unsignedLongLongValue] ==
            self.reconnectRequest) {
        NSDictionary *server = Value(self.owner.data,@"selected_server");
        self.reconnectMessage = [server[@"connected"] boolValue]
            ? @"Connection confirmed."
            : @"Could not reconnect. Check the server status.";
        self.reconnectRequest = 0;
    }
    if (self.nameRequest && ![self.owner.data[@"busy"] boolValue] &&
        [self.owner.data[@"request"] unsignedLongLongValue] ==
            self.nameRequest) {
        self.nameRequest = 0;
        if (!Value(self.owner.data,@"error")) [self endNameEdit];
    }
    if (self.editingName) {
        BOOL enabled = ![self.owner.data[@"busy"] boolValue];
        self.serverAlias.enabled = enabled;
        self.navigationItem.rightBarButtonItem.enabled = enabled;
        self.navigationItem.leftBarButtonItem.enabled = !self.nameRequest;
    }
    NSArray *rows = [self rows];
    UIContentSizeCategory category =
        self.traitCollection.preferredContentSizeCategory;
    BOOL values = [rows indexOfObjectPassingTest:
        ^BOOL(NSDictionary *row, NSUInteger index, BOOL *stop) {
            return [row[@"value"] boolValue];
        }] != NSNotFound;
    self.valueLayoutPending |= values &&
        (![category isEqual:self.sizedCategory] ||
            ![rows isEqual:self.shownRows]);
    self.sizedCategory = category;
    BOOL same = [[rows valueForKey:@"id"] isEqual:
        [self.shownRows valueForKey:@"id"]];
    self.shownRows = rows;
    if (!same) [self.tableView reloadData];
    else for (NSIndexPath *path in self.tableView.indexPathsForVisibleRows)
        [self configure:[self.tableView cellForRowAtIndexPath:path]
                   row:[self rowAt:path]];
    for (NSInteger n = 0;
        n < [self numberOfSectionsInTableView:self.tableView]; ++n) {
        UITableViewHeaderFooterView *footer =
            [self.tableView footerViewForSection:n];
        NSString *title = [self tableView:self.tableView
            titleForFooterInSection:n];
        UIListContentConfiguration *content =
            (id)footer.contentConfiguration;
        if (footer && ![(content.text ?: @"") isEqual:(title ?: @"")]) {
            [self configureFooter:footer title:title];
            self.valueLayoutPending = YES;
        }
    }
    if (self.valueLayoutPending && self.tableView.window) {
        [UIView performWithoutAnimation:^{
            [self.tableView beginUpdates];
            [self.tableView endUpdates];
        }];
        self.valueLayoutPending = NO;
    }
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
// A field with no label fills its row, and its text starts at the margin
// of the cell, as the text of each other row.
- (void)place:(UITextField *)field in:(UITableViewCell *)cell {
    cell.accessoryView = nil;
    cell.isAccessibilityElement = NO;
    cell.selectionStyle = UITableViewCellSelectionStyleNone;
    if (field.superview == cell.contentView) return;
    for (UIView *view in cell.contentView.subviews)
        if ([view isKindOfClass:UITextField.class])
            [view removeFromSuperview];
    field.translatesAutoresizingMaskIntoConstraints = NO;
    [cell.contentView addSubview:field];
    UILayoutGuide *margin = cell.contentView.layoutMarginsGuide;
    [NSLayoutConstraint activateConstraints:@[
        [field.leadingAnchor constraintEqualToAnchor:margin.leadingAnchor],
        [field.trailingAnchor
            constraintEqualToAnchor:margin.trailingAnchor],
        [field.topAnchor
            constraintEqualToAnchor:cell.contentView.topAnchor],
        [field.bottomAnchor
            constraintEqualToAnchor:cell.contentView.bottomAnchor]]];
}
- (void)configure:(UITableViewCell *)cell row:(NSDictionary *)row {
    cell.accessibilityIdentifier = row[@"id"];
    cell.textLabel.text = row[@"title"];
    cell.textLabel.textColor = UIColor.labelColor;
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
    cell.detailTextLabel.textAlignment = row[@"value"]
        ? NSTextAlignmentRight : NSTextAlignmentNatural;
    cell.textLabel.font = [UIFont preferredFontForTextStyle:
        UIFontTextStyleBody
        compatibleWithTraitCollection:self.traitCollection];
    cell.detailTextLabel.font = [UIFont preferredFontForTextStyle:
        UIFontTextStyleFootnote
        compatibleWithTraitCollection:self.traitCollection];
    cell.textLabel.adjustsFontForContentSizeCategory = YES;
    cell.detailTextLabel.adjustsFontForContentSizeCategory = YES;
    cell.accessoryType = (row[@"push"] || row[@"server"]
       ) ?
        UITableViewCellAccessoryDisclosureIndicator :
        UITableViewCellAccessoryNone;
    cell.selectionStyle = UITableViewCellSelectionStyleDefault;
    cell.userInteractionEnabled = YES;
    cell.accessibilityTraits = UIAccessibilityTraitNone;
    cell.isAccessibilityElement = YES;
    if (row[@"action"]) {
        BOOL progress = [row[@"reconnecting"] boolValue];
        BOOL enabled = !progress && ([row[@"bridge_action"] boolValue] ||
            ![self.owner.data[@"busy"] boolValue]);
        cell.userInteractionEnabled = enabled;
        cell.textLabel.textColor = enabled
            ? UIColor.linkColor : UIColor.secondaryLabelColor;
        cell.detailTextLabel.text = nil;
        if (progress) {
            UIActivityIndicatorView *spinner =
                [cell.accessoryView isKindOfClass:
                    UIActivityIndicatorView.class]
                ? (id)cell.accessoryView : [[UIActivityIndicatorView alloc]
                    initWithActivityIndicatorStyle:
                        UIActivityIndicatorViewStyleMedium];
            [spinner startAnimating];
            cell.accessoryView = spinner;
        } else cell.accessoryView = nil;
        cell.selectionStyle = enabled
            ? UITableViewCellSelectionStyleDefault
            : UITableViewCellSelectionStyleNone;
        cell.accessibilityTraits = UIAccessibilityTraitButton |
            (enabled ? 0 : UIAccessibilityTraitNotEnabled);
        return;
    }
    if (row[@"value"]) {
        cell.textLabel.numberOfLines = 1;
        cell.detailTextLabel.font = cell.textLabel.font;
        cell.detailTextLabel.lineBreakMode =
            [row[@"id"] isEqual:@"settings-server-address"]
                ? NSLineBreakByCharWrapping : NSLineBreakByWordWrapping;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
    }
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
    if (row[@"bridge_switch"]) {
        self.bridgeSwitch.on = [self.owner.data[@"bridge_mode"]
            isEqual:@"snowflake"];
        cell.accessoryView = self.bridgeSwitch;
        cell.isAccessibilityElement = NO;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
        return;
    }
    if (row[@"edit_name"]) {
        UIButton *edit = row[@"edit_name"];
        edit.frame = CGRectMake(0,0,44,44);
        edit.enabled = ![self.owner.data[@"busy"] boolValue];
        cell.accessoryView = edit;
        cell.isAccessibilityElement = NO;
        return;
    }
    if (row[@"field"] && ![row[@"title"] length]) {
        [self place:row[@"field"] in:cell];
        return;
    }
    if (row[@"field"]) {
        UITextField *field = row[@"field"];
        CGFloat width = self.tableView.bounds.size.width - 72;
        if (row[@"name_field"]) width -=
            [row[@"title"] sizeWithAttributes:
                @{NSFontAttributeName:cell.textLabel.font}].width + 24;
        field.frame = CGRectMake(0, 0,
            MAX(80,width),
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

    }
    if (row[@"color"]) {
        chosen = [row[@"color"] isEqual:
            self.owner.data[@"background"] ?: NSNull.null];
        if ([self.owner.data[@"busy"] boolValue]) {
            cell.userInteractionEnabled = NO;

        }
    }
    if (row[@"bridge"]) chosen = [row[@"bridge"] isEqual:
        self.owner.data[@"bridge_mode"]];
    if (chosen) {
        cell.accessoryType = UITableViewCellAccessoryCheckmark;
        cell.accessibilityTraits |= UIAccessibilityTraitSelected;
    }
    if (!cell.userInteractionEnabled) {
        cell.accessibilityTraits |= UIAccessibilityTraitNotEnabled;
        cell.textLabel.textColor = UIColor.secondaryLabelColor;
    }
}
- (CGFloat)tableView:(UITableView *)tableView
    heightForRowAtIndexPath:(NSIndexPath *)path {
    NSDictionary *row = [self rowAt:path];
    if (row[@"value"]) {
        // Value1 lays out labels but does not size a multiline table row.
        UIFont *font = [UIFont preferredFontForTextStyle:
            UIFontTextStyleBody
            compatibleWithTraitCollection:self.traitCollection];
        NSMutableParagraphStyle *paragraph = [NSMutableParagraphStyle new];
        paragraph.lineBreakMode =
            [row[@"id"] isEqual:@"settings-server-address"]
                ? NSLineBreakByCharWrapping : NSLineBreakByWordWrapping;
        NSDictionary *attributes = @{NSFontAttributeName:font,
            NSParagraphStyleAttributeName:paragraph};
        CGFloat label = [row[@"title"]
            sizeWithAttributes:attributes].width;
        CGFloat readable =
            tableView.readableContentGuide.layoutFrame.size.width;
        CGFloat available = readable > 0
            ? MIN(tableView.bounds.size.width,readable)
            : tableView.bounds.size.width;
        CGFloat accessory = row[@"edit_name"] ? 44 : 0;
        CGFloat width = MAX(80,available - label - 56 - accessory);
        CGRect value = [row[@"detail"] boundingRectWithSize:
            CGSizeMake(width,CGFLOAT_MAX)
            options:NSStringDrawingUsesLineFragmentOrigin |
                NSStringDrawingUsesFontLeading
            attributes:attributes context:nil];
        return MAX(44,ceil(MAX(font.lineHeight,value.size.height)) + 24);
    }
    UITextField *field = row[@"field"];
    UIButton *button = row[@"button"];
    if (button) {
        CGFloat width = MAX(80,tableView.bounds.size.width - 72);
        CGSize size = [button.titleLabel sizeThatFits:
            CGSizeMake(width,CGFLOAT_MAX)];
        return MAX(44,size.height + 24);
    }
    return field ? MAX(44, field.font.lineHeight + 24)
        : UITableViewAutomaticDimension;
}
- (void)snowflakeChanged:(UISwitch *)control {
    [self.owner run:@{@"op":@"bridges", @"mode":control.on
        ? @"snowflake" : @"off"}];
}
- (void)warning:(UISwitch *)control {
    if (![self.owner run:@{@"op":@"code_warning", @"on":@(control.on)}])
        [self refresh];
}
- (BOOL)textField:(UITextField *)field
    shouldChangeCharactersInRange:(NSRange)range
                replacementString:(NSString *)string {
    return ImLimitEdit(field, range, string, [self limitOf:field]);
}
- (NSUInteger)limitOf:(UITextField *)field {
    return field == self.serverAlias ? 64 : 64 * 1024;
}
- (BOOL)textFieldShouldReturn:(UITextField *)field {
    if (field == self.bridgeLine) [self addBridge];
    else if (field == self.serverAlias) [self saveServerName];
    return NO;
}
- (void)beginNameEdit {
    NSDictionary *server = Value(self.owner.data,@"selected_server");
    if (![server[@"key"] isEqual:self.serverKey] ||
        [self.owner.data[@"busy"] boolValue]) return;
    self.serverAlias.text = server[@"label"];
    self.editingName = YES;
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc]
        initWithBarButtonSystemItem:UIBarButtonSystemItemCancel
        target:self action:@selector(cancelNameEdit)];
    self.navigationItem.rightBarButtonItem = [[UIBarButtonItem alloc]
        initWithBarButtonSystemItem:UIBarButtonSystemItemDone
        target:self action:@selector(saveServerName)];
    [self refresh];
    [self.tableView layoutIfNeeded];
    [self.serverAlias becomeFirstResponder];
}
- (void)endNameEdit {
    [self.serverAlias resignFirstResponder];
    self.editingName = NO;
    self.navigationItem.leftBarButtonItem = nil;
    self.navigationItem.rightBarButtonItem = nil;
}
- (void)cancelNameEdit {
    [self endNameEdit];
    self.nameRequest = 0;
    [self refresh];
}
- (void)saveServerName {
    if (!self.editingName || !self.serverKey) return;
    if ([self.owner run:@{@"op":@"server_alias", @"key":self.serverKey,
        @"alias":self.serverAlias.text ?: @""}]) {
        self.nameRequest = [self.owner.data[@"submitted_request"]
            unsignedLongLongValue];
        [self refresh];
    }
}
- (void)addBridge {
    if ([self.owner run:@{@"op":@"add_bridge",
        @"line":self.bridgeLine.text ?: @""}]) self.bridgeLine.text = @"";
}
- (NSInteger)tableView:(UITableView *)tableView
    numberOfRowsInSection:(NSInteger)section {
    return [self sectionRows:section].count;
}
- (UITableViewCell *)tableView:(UITableView *)tableView
        cellForRowAtIndexPath:(NSIndexPath *)path {
    NSDictionary *row = [self rowAt:path];
    BOOL value = [row[@"value"] boolValue];
    NSString *identifier = value ? @"settings-value" : @"settings-row";
    // its field stays in the cell, so no other row takes the cell
    if (row[@"field"] && ![row[@"title"] length])
        identifier = @"settings-field";
    UITableViewCell *cell = [tableView
        dequeueReusableCellWithIdentifier:identifier];
    if (!cell) cell = [[UITableViewCell alloc] initWithStyle:value
        ? UITableViewCellStyleValue1 : UITableViewCellStyleSubtitle
        reuseIdentifier:identifier];
    [self configure:cell row:row];
    return cell;
}
- (void)configureFooter:(UITableViewHeaderFooterView *)footer
    title:(NSString *)title {
    UIListContentConfiguration *content =
        footer.defaultContentConfiguration;
    content.text = title;
    content.textProperties.numberOfLines = 0;
    footer.contentConfiguration = content;
    footer.isAccessibilityElement = YES;
    footer.accessibilityLabel = title;
    footer.accessibilityTraits = UIAccessibilityTraitStaticText;
}
- (UIView *)tableView:(UITableView *)tableView
    viewForFooterInSection:(NSInteger)section {
    NSString *title = [self tableView:tableView
        titleForFooterInSection:section];
    if (!title.length) return nil;
    UITableViewHeaderFooterView *footer = [tableView
        dequeueReusableHeaderFooterViewWithIdentifier:@"settings-footer"];
    [self configureFooter:footer title:title];
    return footer;
}
- (NSString *)tableView:(UITableView *)tableView
    titleForFooterInSection:(NSInteger)section {
    if ([self.kind isEqual:@"root"]) return self.owner.data[@"version"];
    if ([self.kind isEqual:@"appearance"]) {
        if (section == 0 &&
            [self.owner.data[@"preference_pending"] boolValue])
            return @"Saving appearance…";
        if (section == 1) return [self.owner.data[@"busy"] boolValue]
            ? @"Chat background only. Waiting for the current operation…"
            : @"Changes the chat background only.";
    }
    if ([self.kind isEqual:@"server"]) {
        if (section == 1 && [Value(self.owner.data,@"selected_server")
            [@"route"] isEqual:@"Tor"])
            return [self.owner.data[@"bridge_mode"] isEqual:@"lines"]
                ? @"Custom bridges are active. Bridge settings apply "
                    @"to all onion servers on this device."
                : @"Bridge settings apply to all onion servers "
                    @"on this device.";
        if (section == 2) return self.reconnectRequest
            ? @"Reconnecting…" : self.reconnectMessage;
        if (section == 0 && self.editingName)
            return @"Only on this device. Clear the name to use "
                @"the server name.";
    }
    return nil;
}
- (NSString *)tableView:(UITableView *)tableView
    titleForHeaderInSection:(NSInteger)section {
    if ([self.kind isEqual:@"appearance"])
        return @[@"Theme",@"Chat background"][section];
    if ([self.kind isEqual:@"server"] && self.shownRows.count > 1)
        return @[@"Server",@"Connection",@""][section];
    return nil;
}
- (BOOL)tableView:(UITableView *)tableView
    canFocusRowAtIndexPath:(NSIndexPath *)path {
    NSDictionary *row = [self rowAt:path];
    return !row[@"value"];
}
- (void)tableView:(UITableView *)tableView
    didSelectRowAtIndexPath:(NSIndexPath *)path {
    [tableView deselectRowAtIndexPath:path animated:YES];
    [self select:[self rowAt:path]];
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
    else if (row[@"reconnect"] && !self.reconnectRequest) {
        self.reconnectMessage = nil;
        if ([self.owner run:@{@"op":@"reconnect",
            @"key":row[@"reconnect"]}])
            self.reconnectRequest =
                [self.owner.data[@"submitted_request"]
                    unsignedLongLongValue];
        [self refresh];
    }
    else if (row[@"push"]) [self.owner show:row[@"push"]];
    else if ([row[@"id"] isEqual:@"settings-notifications"])
        im_native_notification_settings();
    else if (row[@"page"]) [self.owner run:@{@"op":@"page",
        @"collection":row[@"page"], @"cursor":row[@"cursor"]}];
}
@end
