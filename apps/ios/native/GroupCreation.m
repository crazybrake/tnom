#import "GroupCreation.h"
#import "LimitedField.h"
#import <CoreImage/CoreImage.h>

@interface ImCreationField : UITextField
@property(nonatomic, weak) UIViewController *page;
@end
@implementation ImCreationField
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back = [UIKeyCommand keyCommandWithInput:UIKeyInputEscape modifierFlags:0 action:@selector(creationBack:)];
    back.wantsPriorityOverSystemBehavior = YES;
    return [([super keyCommands] ?: @[]) arrayByAddingObject:back];
}
- (void)creationBack:(UIKeyCommand *)command {
    [self.page.navigationController popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
}
@end

@interface ImServerButton : UIButton
@property(nonatomic, copy) NSString *serverKey;
@end
@implementation ImServerButton
@end

@interface ImGroupCreationPage ()
@property(nonatomic, strong) UITableView *tableView;
@property(nonatomic, strong) UILabel *serverName;
@property(nonatomic, strong) UILabel *serverAddress;
@property(nonatomic, weak) ImGroupCreationPage *form;
@property(nonatomic, strong) UITextField *input;
@property(nonatomic, copy) NSString *server;
@property(nonatomic, copy) NSString *aliasServer;
@property(nonatomic, strong) NSDictionary *lastData;
@property(nonatomic, copy) NSString *draft;
@property(nonatomic) BOOL focused;
@property(nonatomic) BOOL savingAlias;
@property(nonatomic) BOOL removingServer;
@property(nonatomic, copy) NSString *aliasError;
@property(nonatomic) CGSize inputViewport;
@end

@implementation ImGroupCreationPage
- (instancetype)initWithStyle:(UITableViewStyle)style {
    return [super initWithNibName:nil bundle:nil];
}
- (BOOL)canBecomeFirstResponder { return YES; }
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back = [UIKeyCommand keyCommandWithInput:UIKeyInputEscape modifierFlags:0 action:@selector(goBack)];
    back.wantsPriorityOverSystemBehavior = YES;
    return [([super keyCommands] ?: @[]) arrayByAddingObject:back];
}
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    return action == @selector(goBack) || [super canPerformAction:action withSender:sender];
}
- (void)goBack {
    [self.navigationController popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
}
- (void)buildLayout {
    self.view.backgroundColor = UIColor.systemGroupedBackgroundColor;
    self.tableView = [[UITableView alloc] initWithFrame:CGRectZero style:UITableViewStyleInsetGrouped];
    self.tableView.translatesAutoresizingMaskIntoConstraints = NO;
    self.tableView.dataSource = self;
    self.tableView.delegate = self;
    self.tableView.rowHeight = UITableViewAutomaticDimension;
    self.tableView.estimatedRowHeight = 56;
    self.tableView.keyboardDismissMode = UIScrollViewKeyboardDismissModeInteractive;
    self.tableView.sectionHeaderTopPadding = 8;
    [self.view addSubview:self.tableView];
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    NSLayoutYAxisAnchor *top = safe.topAnchor;
    if (self.aliasPage) {
        self.serverName = [UILabel new];
        self.serverName.font = [[UIFontMetrics metricsForTextStyle:UIFontTextStyleHeadline] scaledFontForFont:[UIFont systemFontOfSize:17 weight:UIFontWeightSemibold] maximumPointSize:22];
        self.serverName.adjustsFontForContentSizeCategory = YES;
        self.serverName.accessibilityIdentifier = @"server-editor-name";
        self.serverAddress = [UILabel new];
        self.serverAddress.font = [[UIFontMetrics metricsForTextStyle:UIFontTextStyleFootnote] scaledFontForFont:[UIFont monospacedSystemFontOfSize:13 weight:UIFontWeightRegular] maximumPointSize:18];
        self.serverAddress.adjustsFontForContentSizeCategory = YES;
        self.serverAddress.numberOfLines = 0;
        self.serverAddress.lineBreakMode = NSLineBreakByCharWrapping;
        self.serverAddress.textColor = UIColor.secondaryLabelColor;
        self.serverAddress.accessibilityIdentifier = @"server-editor-address";
        UIStackView *identity = [[UIStackView alloc] initWithArrangedSubviews:@[self.serverName, self.serverAddress]];
        identity.axis = UILayoutConstraintAxisVertical;
        identity.spacing = 4;
        identity.translatesAutoresizingMaskIntoConstraints = NO;
        [self.view addSubview:identity];
        [NSLayoutConstraint activateConstraints:@[
            [identity.topAnchor constraintEqualToAnchor:safe.topAnchor constant:8],
            [identity.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor constant:20],
            [identity.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor constant:-20]]];
        top = identity.bottomAnchor;
    }
    [NSLayoutConstraint activateConstraints:@[
        [self.tableView.topAnchor constraintEqualToAnchor:top constant:8],
        [self.tableView.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor],
        [self.tableView.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor],
        [self.tableView.bottomAnchor constraintEqualToAnchor:self.view.keyboardLayoutGuide.topAnchor]]];
}
- (NSDictionary *)current { return self.readData ? self.readData() : @{}; }
- (BOOL)created { return [self.current[@"created"] isKindOfClass:NSString.class]; }
- (BOOL)busy { return [self.current[@"busy"] boolValue]; }
- (BOOL)serversPage { return [self.kind isEqual:@"servers"]; }
- (BOOL)aliasPage { return [self.kind isEqual:@"server-alias"]; }
- (NSArray *)servers {
    NSArray *rows = self.current[@"servers"] ?: @[];
    return [rows sortedArrayUsingComparator:^NSComparisonResult(NSDictionary *a, NSDictionary *b) {
        BOOL first = [a[@"available"] boolValue], second = [b[@"available"] boolValue];
        return first == second ? NSOrderedSame : (first ? NSOrderedAscending : NSOrderedDescending);
    }];
}
- (NSDictionary *)selected:(NSString *)identifier {
    for (NSDictionary *row in self.servers)
        if ([row[@"id"] isEqual:identifier]) return row;
    return nil;
}
- (void)viewDidLoad {
    [super viewDidLoad];
    [self buildLayout];
    self.tableView.accessibilityIdentifier = @"group-creation-table";
    self.kind = self.kind ?: @"creation";
    if (!self.form && !self.aliasPage && !self.serversPage) {
        NSArray *available = [self.servers filteredArrayUsingPredicate:
            [NSPredicate predicateWithBlock:^BOOL(NSDictionary *row, NSDictionary *bindings) {
                return [row[@"available"] boolValue];
            }]];
        id last = self.current[@"last_server"];
        NSDictionary *remembered = [last isKindOfClass:NSString.class] ? [self selected:last] : nil;
        if ([remembered[@"available"] boolValue] && ![remembered[@"reason"] isKindOfClass:NSString.class]) self.server = last;
        else if (![last isKindOfClass:NSString.class] && available.count == 1) self.server = available.firstObject[@"id"];
    }
    if (!self.serversPage) {
        ImCreationField *field = [ImCreationField new];
        field.page = self;
        self.input = field;
        self.input.font = [UIFont preferredFontForTextStyle:UIFontTextStyleBody];
        self.input.adjustsFontForContentSizeCategory = YES;
        self.input.delegate = self;
        self.input.clearButtonMode = UITextFieldViewModeWhileEditing;
        self.input.returnKeyType = UIReturnKeyDone;
        self.input.autocapitalizationType = UITextAutocapitalizationTypeSentences;
        self.input.placeholder = self.aliasPage ? @"Server alias" : @"Group name";
        self.input.accessibilityIdentifier = self.aliasPage ? @"server-alias-input" : @"group-name-input";
        id initial = self.aliasPage ? [self selected:self.aliasServer][@"alias"] : self.draft;
        self.input.text = [initial isKindOfClass:NSString.class] ? initial : @"";
        [self.input addTarget:self action:@selector(edited) forControlEvents:UIControlEventEditingChanged];
    }
    [self refresh];
}
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if (self.serversPage || self.created) [self becomeFirstResponder];
    else if (!self.focused) {
        self.focused = YES;
        [self.input becomeFirstResponder];
        self.inputViewport = CGSizeZero;
        [self.view setNeedsLayout];
        [self.view layoutIfNeeded];
    }
}
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    CGSize viewport = self.tableView.bounds.size;
    if (CGSizeEqualToSize(viewport, self.inputViewport)) return;
    self.inputViewport = viewport;
    if (self.input.isFirstResponder) {
        [self.tableView layoutIfNeeded];
        CGRect field = [self.input convertRect:self.input.bounds toView:self.tableView];
        [self.tableView scrollRectToVisible:CGRectInset(field, 0, -6) animated:NO];
    }
}
- (void)edited { self.draft = self.input.text; [self updateButton]; }
- (BOOL)validInput {
    NSString *text = [self.input.text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return (self.aliasPage || text.length) && [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding] <= 64 &&
        [text rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location == NSNotFound;
}
- (void)updateButton {
    if (self.serversPage) return;
    NSString *title = self.aliasPage ? @"Save" : (self.created ? @"Open chat" : (self.busy ? @"Creating…" : @"Create"));
    self.navigationItem.rightBarButtonItem = [[UIBarButtonItem alloc] initWithTitle:title
        style:UIBarButtonItemStyleDone target:self action:@selector(primary)];
    self.navigationItem.rightBarButtonItem.accessibilityIdentifier = @"group-creation-primary";
    self.navigationItem.rightBarButtonItem.enabled = !self.busy && (self.created ||
        (self.validInput && (self.aliasPage ||
            ([[self selected:self.server][@"available"] boolValue] &&
             ![[self selected:self.server][@"reason"] isKindOfClass:NSString.class]))));
    self.input.enabled = !self.busy && !self.created;
}
- (void)refresh {
    NSDictionary *data = self.current;
    if (self.aliasPage) {
        NSDictionary *server = [self selected:self.aliasServer];
        self.serverName.text = server[@"name"];
        self.serverAddress.text = server[@"endpoint"];
    }
    if (self.aliasPage && ![self selected:self.aliasServer]) {
        [self.navigationController popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
        return;
    }
    if (self.removingServer && !self.busy) {
        self.removingServer = NO;
        id notice = data[@"notice"];
        self.aliasError = [notice isKindOfClass:NSString.class] ? notice : @"Could not remove server; try again.";
    }
    if (self.savingAlias && !self.busy) {
        NSString *saved = [self selected:self.aliasServer][@"alias"];
        NSString *wanted = [self.input.text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
        if ((!wanted.length && ![saved isKindOfClass:NSString.class]) || [wanted isEqual:saved]) {
            self.savingAlias = NO;
            [self.navigationController popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
            return;
        }
        id notice = self.current[@"notice"];
        self.aliasError = [notice isKindOfClass:NSString.class] ? notice : @"Could not save alias; try again.";
        self.savingAlias = NO;
    }
    self.title = self.serversPage ? @"Choose server" : (self.aliasPage ? @"Server" : (self.created ? @"Invite participants" : @"Create group"));
    if (self.created) {
        [self.input resignFirstResponder];
        if (self.navigationController.topViewController == self && !self.presentedViewController) {
            [self becomeFirstResponder];
        }
    }
    [self updateButton];
    if (![self.lastData isEqual:data]) {
        self.lastData = data;
        // Keep the native field and its selection while snapshots refresh.
        if (self.input.isFirstResponder && !self.created) {
            [self.tableView reloadSections:[NSIndexSet indexSetWithIndexesInRange:NSMakeRange(1, self.aliasPage ? 2 : 1)] withRowAnimation:UITableViewRowAnimationNone];
        } else [self.tableView reloadData];
    }
}
- (BOOL)textField:(UITextField *)field
    shouldChangeCharactersInRange:(NSRange)range
                replacementString:(NSString *)string {
    return ImLimitEdit(field, range, string, 64);
}
- (BOOL)textFieldShouldReturn:(UITextField *)textField { [self primary]; return NO; }
- (void)primary {
    if (!self.navigationItem.rightBarButtonItem.enabled) return;
    if (self.created && !self.aliasPage) { self.run(104, @""); return; }
    NSMutableDictionary *payload = [NSMutableDictionary dictionary];
    payload[@"server"] = self.aliasPage ? self.aliasServer : self.server;
    payload[self.aliasPage ? @"alias" : @"title"] = self.input.text ?: @"";
    NSData *json = [NSJSONSerialization dataWithJSONObject:payload options:0 error:nil];
    if (!self.aliasPage && !self.run(105, self.server)) return;
    if (self.aliasPage) { self.aliasError = nil; self.savingAlias = YES; }
    BOOL accepted = self.run(self.aliasPage ? 103 : 100, [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding]);
    if (!accepted) self.savingAlias = NO;
    else if (!self.aliasPage) [self.input resignFirstResponder];
    [self refresh];
}
- (NSInteger)numberOfSectionsInTableView:(UITableView *)tableView {
    return self.serversPage ? 1 : (self.aliasPage ? 3 : 2);
}
- (NSInteger)tableView:(UITableView *)tableView numberOfRowsInSection:(NSInteger)section {
    if (self.serversPage) return self.servers.count;
    if (self.aliasPage) return section == 1 ? 0 : 1;
    if (!self.created) return 1;
    BOOL code = [self.current[@"invitation"] isKindOfClass:NSString.class];
    return section == 0 ? 2 : (code ? 3 : 0);
}
- (NSString *)tableView:(UITableView *)tableView titleForHeaderInSection:(NSInteger)section {
    if (self.serversPage) return @"Servers";
    if (self.aliasPage) return section == 0 ? @"Alias on this device" : nil;
    if (self.created) return section == 0 ? self.current[@"title"] : @"Invitation";
    return section == 0 ? @"Group name" : @"Server";
}
- (NSString *)tableView:(UITableView *)tableView titleForFooterInSection:(NSInteger)section {
    if (self.serversPage) return @"Tap the edit button to give a server a name on this device.";
    if (self.aliasPage) {
        if (section == 0) return @"Leave empty to use the server address.";
        if (section == 1) return self.aliasError;
        id problem = [self selected:self.aliasServer][@"remove_problem"];
        return [problem isKindOfClass:NSString.class] ? problem : @"Remove this unused server and its saved access from this device.";
    }
    if (section != 1) return nil;
    id error = self.current[@"error"];
    if ([error isKindOfClass:NSString.class]) return error;
    id notice = self.current[@"notice"];
    if ([notice isKindOfClass:NSString.class]) return notice;
    NSDictionary *server = [self selected:self.server];
    id reason = server[@"reason"];
    if ([reason isKindOfClass:NSString.class]) return reason;
    if (!self.created) return self.server ? @"The group and its invitations use this server." : @"Choose the server where this group will live.";
    return @"Copy or share the invitation, or let the other person scan the QR code.";
}
- (UITableViewCell *)fieldCell {
    UITableViewCell *cell = [[UITableViewCell alloc] initWithStyle:UITableViewCellStyleDefault reuseIdentifier:nil];
    self.input.translatesAutoresizingMaskIntoConstraints = NO;
    [cell.contentView addSubview:self.input];
    [NSLayoutConstraint activateConstraints:@[
        [self.input.leadingAnchor constraintEqualToAnchor:cell.contentView.layoutMarginsGuide.leadingAnchor],
        [self.input.trailingAnchor constraintEqualToAnchor:cell.contentView.layoutMarginsGuide.trailingAnchor],
        [self.input.topAnchor constraintEqualToAnchor:cell.contentView.topAnchor constant:12],
        [self.input.bottomAnchor constraintEqualToAnchor:cell.contentView.bottomAnchor constant:-12],
        [self.input.heightAnchor constraintGreaterThanOrEqualToConstant:24]]];
    cell.selectionStyle = UITableViewCellSelectionStyleNone;
    return cell;
}
- (UITableViewCell *)tableView:(UITableView *)tableView cellForRowAtIndexPath:(NSIndexPath *)path {
    if (!self.serversPage && !self.created && path.section == 0) return [self fieldCell];
    if (self.aliasPage) {
        if (path.section == 0) return [self fieldCell];
        UITableViewCell *cell = [[UITableViewCell alloc] initWithStyle:UITableViewCellStyleDefault reuseIdentifier:nil];
        UIListContentConfiguration *content = cell.defaultContentConfiguration;
        BOOL blocked = self.busy || [[self selected:self.aliasServer][@"remove_problem"] isKindOfClass:NSString.class];
        content.text = @"Remove server";
        content.textProperties.color = blocked ? UIColor.secondaryLabelColor : UIColor.systemRedColor;
        cell.contentConfiguration = content;
        cell.accessibilityIdentifier = @"server-remove";
        cell.selectionStyle = blocked ? UITableViewCellSelectionStyleNone : UITableViewCellSelectionStyleDefault;
        if (blocked) cell.accessibilityTraits |= UIAccessibilityTraitNotEnabled;
        return cell;
    }
    UITableViewCell *cell = [[UITableViewCell alloc] initWithStyle:UITableViewCellStyleSubtitle reuseIdentifier:nil];
    UIListContentConfiguration *content = cell.defaultContentConfiguration;
    content.textProperties.numberOfLines = 0;
    content.secondaryTextProperties.numberOfLines = 0;
    if (self.serversPage) {
        NSDictionary *server = self.servers[path.row];
        BOOL available = [server[@"available"] boolValue];
        content.text = server[@"name"];
        NSString *reason = [server[@"reason"] isKindOfClass:NSString.class] ? server[@"reason"] : nil;
        content.secondaryText = reason ? [NSString stringWithFormat:@"%@\n%@", server[@"endpoint"], reason] : server[@"endpoint"];
        content.textProperties.color = available ? UIColor.labelColor : UIColor.secondaryLabelColor;
        cell.accessibilityIdentifier = [NSString stringWithFormat:@"creation-server-%@", server[@"id"]];
        ImServerButton *edit = [ImServerButton buttonWithType:UIButtonTypeSystem];
        [edit setImage:[UIImage systemImageNamed:@"pencil"] forState:UIControlStateNormal];
        edit.frame = CGRectMake(0, 0, 44, 44);
        edit.serverKey = server[@"id"];
        edit.accessibilityLabel = [NSString stringWithFormat:@"Edit alias for %@", server[@"name"]];
        edit.accessibilityIdentifier = [NSString stringWithFormat:@"server-alias-%@", server[@"id"]];
        [edit addTarget:self action:@selector(editAlias:) forControlEvents:UIControlEventTouchUpInside];
        cell.accessoryView = edit;
        if ([server[@"id"] isEqual:self.form.server]) content.image = [UIImage systemImageNamed:@"checkmark.circle.fill"];
    } else if (!self.created) {
        NSDictionary *server = [self selected:self.server];
        content.text = server ? server[@"name"] : @"Choose server";
        content.secondaryText = server[@"endpoint"];
        cell.accessoryType = UITableViewCellAccessoryDisclosureIndicator;
        cell.accessibilityIdentifier = @"group-server-choice";
    } else if (path.section == 0) {
        content.text = path.row == 0 ? @"Invite one person" : @"Create group link";
        content.secondaryText = path.row == 0 ? @"One-time invitation" : @"Each join needs approval";
        content.image = [UIImage systemImageNamed:path.row == 0 ? @"person.badge.plus" : @"link"];
        content.textProperties.color = self.busy ? UIColor.secondaryLabelColor : self.view.tintColor;
        cell.accessibilityIdentifier = path.row == 0 ? @"creation-invite-one" : @"creation-invite-link";
    } else if (path.row == 0) {
        NSString *code = self.current[@"invitation"];
        UIStackView *stack = [UIStackView new];
        stack.axis = UILayoutConstraintAxisVertical;
        stack.alignment = UIStackViewAlignmentCenter;
        stack.spacing = 16;
        stack.translatesAutoresizingMaskIntoConstraints = NO;
        CIFilter *filter = [CIFilter filterWithName:@"CIQRCodeGenerator"];
        [filter setValue:[code dataUsingEncoding:NSUTF8StringEncoding] forKey:@"inputMessage"];
        CIImage *qr = filter.outputImage;
        if (qr) {
            UIImageView *image = [[UIImageView alloc] initWithImage:[UIImage imageWithCIImage:[qr imageByApplyingTransform:CGAffineTransformMakeScale(6, 6)]]];
            image.contentMode = UIViewContentModeScaleAspectFit;
            image.layer.magnificationFilter = kCAFilterNearest;
            [stack addArrangedSubview:image];
            [NSLayoutConstraint activateConstraints:@[
                [image.widthAnchor constraintEqualToConstant:220],
                [image.heightAnchor constraintEqualToConstant:220]]];
        }
        UILabel *label = [UILabel new];
        label.font = [UIFont preferredFontForTextStyle:UIFontTextStyleFootnote];
        label.adjustsFontForContentSizeCategory = YES;
        label.textColor = UIColor.secondaryLabelColor;
        label.textAlignment = NSTextAlignmentCenter;
        label.numberOfLines = 0;
        label.text = ImInvitationSummary(code);
        [stack addArrangedSubview:label];
        [cell.contentView addSubview:stack];
        [NSLayoutConstraint activateConstraints:@[
            [stack.leadingAnchor constraintEqualToAnchor:cell.contentView.layoutMarginsGuide.leadingAnchor],
            [stack.trailingAnchor constraintEqualToAnchor:cell.contentView.layoutMarginsGuide.trailingAnchor],
            [stack.topAnchor constraintEqualToAnchor:cell.contentView.topAnchor constant:20],
            [stack.bottomAnchor constraintEqualToAnchor:cell.contentView.bottomAnchor constant:-20]]];
        cell.accessibilityIdentifier = @"creation-invitation-summary";
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
        return cell;
    } else {
        content.text = path.row == 1 ? @"Copy invitation" : @"Share invitation";
        content.textProperties.color = self.view.tintColor;
        cell.accessibilityIdentifier = path.row == 1 ? @"creation-invite-copy" : @"creation-invite-share";
    }
    cell.contentConfiguration = content;
    return cell;
}
- (ImGroupCreationPage *)child:(NSString *)kind {
    ImGroupCreationPage *page = [[ImGroupCreationPage alloc] initWithStyle:UITableViewStyleInsetGrouped];
    page.kind = kind; page.readData = self.readData; page.run = self.run;
    page.form = self.form ?: self;
    return page;
}
- (void)editAlias:(ImServerButton *)sender {
    if (self.busy) return;
    ImGroupCreationPage *page = [self child:@"server-alias"];
    page.aliasServer = sender.serverKey;
    [self.navigationController pushViewController:page animated:!UIAccessibilityIsReduceMotionEnabled()];
}
- (void)tableView:(UITableView *)tableView didSelectRowAtIndexPath:(NSIndexPath *)path {
    [tableView deselectRowAtIndexPath:path animated:YES];
    if (self.busy) return;
    if (self.aliasPage) {
        if (path.section != 2 || [[self selected:self.aliasServer][@"remove_problem"] isKindOfClass:NSString.class]) return;
        NSDictionary *server = [self selected:self.aliasServer];
        NSString *message = [NSString stringWithFormat:@"%@\n%@\n\nThis removes the server and its saved access from this device. You may need a new invitation or voucher to add it again.", server[@"name"], server[@"endpoint"]];
        UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"Remove server?" message:message preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel handler:nil]];
        __weak ImGroupCreationPage *weakSelf = self;
        [alert addAction:[UIAlertAction actionWithTitle:@"Remove" style:UIAlertActionStyleDestructive handler:^(UIAlertAction *action) {
            weakSelf.removingServer = YES;
            weakSelf.aliasError = nil;
            if (!weakSelf.run(106, weakSelf.aliasServer)) weakSelf.removingServer = NO;
        }]];
        [self presentViewController:alert animated:YES completion:nil];
        return;
    }
    if (self.serversPage) {
        NSDictionary *row = self.servers[path.row];
        if (![row[@"available"] boolValue]) return;
        if (!self.run(105, row[@"id"])) return;
        self.form.server = row[@"id"];
        self.form.lastData = nil;
        [self.form refresh];
        [self.navigationController popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
    } else if (!self.created && path.section == 1) {
        [self.input resignFirstResponder];
        self.focused = NO;
        [self.navigationController pushViewController:[self child:@"servers"] animated:!UIAccessibilityIsReduceMotionEnabled()];
    } else if (self.created && path.section == 0) {
        self.run(path.row == 0 ? 101 : 102, @"");
    } else if (self.created && path.section == 1 && path.row > 0) {
        NSString *code = self.current[@"invitation"];
        if (![code isKindOfClass:NSString.class]) return;
        if (path.row == 1) UIPasteboard.generalPasteboard.string = code;
        else {
            UIActivityViewController *share = [[UIActivityViewController alloc] initWithActivityItems:@[code] applicationActivities:nil];
            share.popoverPresentationController.sourceView = [tableView cellForRowAtIndexPath:path];
            share.popoverPresentationController.sourceRect = [tableView cellForRowAtIndexPath:path].bounds;
            [self presentViewController:share animated:YES completion:nil];
        }
    }
}
@end
