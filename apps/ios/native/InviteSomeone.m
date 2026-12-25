#import <CoreImage/CoreImage.h>
#import "InviteSomeone.h"
#import "LimitedField.h"

@interface ImInviteField : UITextField
@property(nonatomic, weak) UIViewController *page;
@property(nonatomic, weak) UITextField *nextField;
@property(nonatomic, weak) UITextField *previousField;
@end
@implementation ImInviteField
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back =
        [UIKeyCommand keyCommandWithInput:UIKeyInputEscape
                            modifierFlags:0
                                   action:@selector(inviteBack:)];
    back.wantsPriorityOverSystemBehavior = YES;
    NSMutableArray *commands = [NSMutableArray arrayWithObject:back];
    if (self.nextField) {
        UIKeyCommand *next =
            [UIKeyCommand keyCommandWithInput:@"\t"
                                modifierFlags:0
                                       action:@selector(inviteNext:)];
        next.wantsPriorityOverSystemBehavior = YES;
        [commands addObject:next];
    }
    if (self.previousField) {
        UIKeyCommand *previous =
            [UIKeyCommand keyCommandWithInput:@"\t"
                                modifierFlags:UIKeyModifierShift
                                       action:@selector(invitePrevious:)];
        previous.wantsPriorityOverSystemBehavior = YES;
        [commands addObject:previous];
    }
    for (UIKeyCommand *command in [super keyCommands]) {
        if ([command.input isEqual:UIKeyInputEscape])
            continue;
        if ([command.input isEqual:@"\t"] &&
            ((!command.modifierFlags && self.nextField) ||
             (command.modifierFlags == UIKeyModifierShift &&
              self.previousField)))
            continue;
        [commands addObject:command];
    }
    return commands;
}
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    return action == @selector(inviteBack:) ||
           (action == @selector(inviteNext:) && self.nextField) ||
           (action == @selector(invitePrevious:) && self.previousField) ||
           [super canPerformAction:action withSender:sender];
}
- (void)inviteNext:(UIKeyCommand *)command {
    [self.nextField becomeFirstResponder];
}
- (void)invitePrevious:(UIKeyCommand *)command {
    [self.previousField becomeFirstResponder];
}
- (void)inviteBack:(UIKeyCommand *)command {
    [self.page.navigationController
        popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
}
@end

@interface ImInviteCodePage : ImGroupInfoPage
@property(nonatomic, strong) UILabel *summary;
@property(nonatomic, strong) UIImageView *codeImage;
@property(nonatomic, copy) NSString *renderedCode;
@end
@implementation ImInviteCodePage
- (void)viewDidLoad {
    [super viewDidLoad];
    self.tableView = [[UITableView alloc]
        initWithFrame:CGRectZero style:UITableViewStylePlain];
    self.tableView.backgroundColor = UIColor.systemBackgroundColor;
    self.tableView.separatorStyle = UITableViewCellSeparatorStyleNone;
    self.tableView.dataSource = self;
    self.tableView.delegate = self;
    UIView *content = [UIView new];
    self.summary = [UILabel new];
    self.summary.font =
        [UIFont preferredFontForTextStyle:UIFontTextStyleBody];
    self.summary.adjustsFontForContentSizeCategory = YES;
    self.summary.numberOfLines = 2;
    self.summary.lineBreakMode = NSLineBreakByTruncatingMiddle;
    self.summary.accessibilityIdentifier = @"group-invitation-code";
    self.codeImage = [UIImageView new];
    self.codeImage.contentMode = UIViewContentModeScaleAspectFit;
    self.codeImage.backgroundColor = UIColor.whiteColor;
    self.codeImage.layer.magnificationFilter = kCAFilterNearest;
    self.codeImage.isAccessibilityElement = YES;
    self.codeImage.accessibilityLabel = @"Invitation QR code";
    self.codeImage.accessibilityIdentifier = @"group-invitation-qr";
    [content addSubview:self.summary];
    [content addSubview:self.codeImage];
    self.tableView.tableHeaderView = content;
    UIBarButtonItem *share = [[UIBarButtonItem alloc]
        initWithBarButtonSystemItem:UIBarButtonSystemItemAction
                             target:self
                             action:@selector(shareCode:)];
    share.accessibilityIdentifier = @"invite-share";
    self.navigationItem.rightBarButtonItems =
        @[ self.navigationItem.rightBarButtonItem, share ];
    [self refresh];
}
- (NSInteger)numberOfSectionsInTableView:(UITableView *)tableView {
    return 0;
}
- (void)refresh {
    if (!self.summary)
        return;
    id code = self.readData()[@"invitation"];
    BOOL available = [code isKindOfClass:NSString.class];
    for (UIBarButtonItem *item in self.navigationItem.rightBarButtonItems)
        item.enabled = available;
    if (!available || [self.renderedCode isEqual:code])
        return;
    self.renderedCode = code;
    self.summary.text = ImInvitationSummary(code);
    CIFilter *filter = [CIFilter filterWithName:@"CIQRCodeGenerator"];
    [filter setValue:[code dataUsingEncoding:NSUTF8StringEncoding]
             forKey:@"inputMessage"];
    CIImage *qr = filter.outputImage;
    self.codeImage.image =
        qr ? [UIImage imageWithCIImage:[qr imageByApplyingTransform:
                CGAffineTransformMakeScale(6, 6)]] : nil;
    [self.view setNeedsLayout];
}
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    if (!self.summary)
        return;
    CGFloat width = self.tableView.bounds.size.width;
    UIEdgeInsets inset = self.tableView.adjustedContentInset;
    CGFloat availableHeight = self.tableView.bounds.size.height
        - inset.top - inset.bottom;
    CGFloat textHeight = [self.summary sizeThatFits:
        CGSizeMake(MAX(0, width - 32), CGFLOAT_MAX)].height;
    CGFloat side = MAX(0, MIN(width - 32,
                              availableHeight - textHeight - 48));
    self.summary.frame =
        CGRectMake(16, 16, MAX(0, width - 32), textHeight);
    self.codeImage.frame = CGRectMake((width - side) / 2,
                                      textHeight + 32, side, side);
    UIView *content = self.tableView.tableHeaderView;
    CGSize size =
        CGSizeMake(width, CGRectGetMaxY(self.codeImage.frame) + 16);
    if (!CGSizeEqualToSize(content.frame.size, size)) {
        content.frame = (CGRect){CGPointZero, size};
        self.tableView.tableHeaderView = content;
    }
}
- (void)shareCode:(UIBarButtonItem *)sender {
    id code = self.readData()[@"invitation"];
    if (![code isKindOfClass:NSString.class])
        return;
    UIActivityViewController *sheet =
        [[UIActivityViewController alloc] initWithActivityItems:@[ code ]
                                          applicationActivities:nil];
    sheet.popoverPresentationController.barButtonItem = sender;
    [self presentViewController:sheet animated:YES completion:nil];
}
@end

@interface ImInviteSomeonePage ()
@property(nonatomic, strong) UITableView *table;
@property(nonatomic, strong) UITextField *nameInput;
@property(nonatomic, strong) UITextField *noteInput;
@property(nonatomic, strong) UILabel *serverName;
@property(nonatomic, strong) UILabel *serverAddress;
@property(nonatomic, strong) UILabel *operationNotice;
@property(nonatomic, weak) ImInviteSomeonePage *form;
@property(nonatomic, copy) NSString *server;
@property(nonatomic, copy) NSString *shownCode;
@property(nonatomic, copy) NSString *localError;
@property(nonatomic, strong) NSDictionary *lastData;
@property(nonatomic) BOOL withAccess;
@property(nonatomic) CGSize inputViewport;
@end

@implementation ImInviteSomeonePage
- (instancetype)initWithStyle:(UITableViewStyle)style {
    return [super initWithNibName:nil bundle:nil];
}
- (BOOL)canBecomeFirstResponder {
    return YES;
}
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back =
        [UIKeyCommand keyCommandWithInput:UIKeyInputEscape
                            modifierFlags:0
                                   action:@selector(goBack)];
    back.wantsPriorityOverSystemBehavior = YES;
    return @[ back ];
}
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    return action == @selector(goBack) || [super canPerformAction:action
                                                       withSender:sender];
}
- (void)goBack {
    [self.navigationController
        popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
}
- (BOOL)serversPage {
    return [self.kind isEqual:@"servers"];
}
- (NSDictionary *)current {
    return self.readData ? (self.readData() ?: @{}) : @{};
}
- (BOOL)busy {
    return [self.current[@"busy"] boolValue];
}
- (BOOL)pending {
    return [self.current[@"pending"] boolValue];
}
- (NSString *)code {
    id value = self.current[@"invitation"];
    return [value isKindOfClass:NSString.class] ? value : nil;
}
- (NSArray *)servers {
    return self.current[@"servers"] ?: @[];
}
- (NSDictionary *)selected {
    NSString *key = (self.form ?: self).server;
    for (NSDictionary *row in self.servers)
        if ([row[@"id"] isEqual:key])
            return row;
    return nil;
}
- (NSString *)problem:(NSDictionary *)row {
    if (!row)
        return self.servers.count
                   ? @"Choose a server for this invitation."
                   : @"Add server access before creating an invitation.";
    BOOL access = (self.form ?: self).withAccess;
    id reason = row[access ? @"access_reason" : @"reason"];
    if ([reason isKindOfClass:NSString.class])
        return reason;
    return [row[@"available"] boolValue]
               ? nil
               : @"Cannot create chats on this server.";
}
- (UITextField *)field:(NSString *)placeholder
            identifier:(NSString *)identifier {
    ImInviteField *field = [ImInviteField new];
    field.page = self;
    field.font = [UIFont preferredFontForTextStyle:UIFontTextStyleBody];
    field.adjustsFontForContentSizeCategory = YES;
    field.placeholder = placeholder;
    field.accessibilityIdentifier = identifier;
    field.returnKeyType = UIReturnKeyGo;
    field.delegate = self;
    [field addTarget:self
                  action:@selector(edited)
        forControlEvents:UIControlEventEditingChanged];
    return field;
}
- (void)viewDidLoad {
    [super viewDidLoad];
    self.kind = self.kind ?: @"invitation";
    self.title = self.serversPage ? @"Choose server" : @"Invite someone";
    self.view.backgroundColor = UIColor.systemGroupedBackgroundColor;
    self.navigationItem.backButtonDisplayMode =
        UINavigationItemBackButtonDisplayModeMinimal;
    self.table =
        [[UITableView alloc] initWithFrame:CGRectZero
                                     style:UITableViewStyleInsetGrouped];
    self.table.dataSource = self;
    self.table.delegate = self;
    self.table.rowHeight = UITableViewAutomaticDimension;
    self.table.estimatedRowHeight = 64;
    self.table.keyboardDismissMode =
        UIScrollViewKeyboardDismissModeInteractive;
    self.table.accessibilityIdentifier = @"personal-invitation-table";
    self.table.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:self.table];
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    NSLayoutYAxisAnchor *top = safe.topAnchor;
    if (!self.serversPage) {
        self.withAccess = [self.current[@"with_access"] boolValue];
        NSArray *eligible = [self.servers
            filteredArrayUsingPredicate:[NSPredicate
                                            predicateWithBlock:^BOOL(
                                                NSDictionary *row,
                                                NSDictionary *bindings) {
                                              return [self problem:row] ==
                                                     nil;
                                            }]];
        if (eligible.count == 1)
            self.server = eligible.firstObject[@"id"];
        self.nameInput = [self field:@"Name for your chat list"
                          identifier:@"invite-name-input"];
        self.noteInput = [self field:@"Note for the recipient (optional)"
                          identifier:@"invite-note-input"];
        ((ImInviteField *)self.nameInput).nextField = self.noteInput;
        ((ImInviteField *)self.noteInput).previousField = self.nameInput;
        self.serverName = [UILabel new];
        self.serverAddress = [UILabel new];
        self.serverName.font =
            [UIFont preferredFontForTextStyle:UIFontTextStyleHeadline];
        self.serverAddress.font =
            [UIFont preferredFontForTextStyle:UIFontTextStyleFootnote];
        self.serverAddress.textColor = UIColor.secondaryLabelColor;
        self.serverName.adjustsFontForContentSizeCategory = YES;
        self.serverAddress.adjustsFontForContentSizeCategory = YES;
        self.serverName.numberOfLines = 0;
        self.serverAddress.numberOfLines = 0;
        self.serverAddress.lineBreakMode = NSLineBreakByCharWrapping;
        self.serverName.accessibilityIdentifier = @"invite-server-name";
        self.serverAddress.accessibilityIdentifier =
            @"invite-server-address";
        self.operationNotice = [UILabel new];
        self.operationNotice.font =
            [UIFont preferredFontForTextStyle:UIFontTextStyleFootnote];
        self.operationNotice.adjustsFontForContentSizeCategory = YES;
        self.operationNotice.numberOfLines = 0;
        self.operationNotice.textColor = UIColor.systemRedColor;
        self.operationNotice.accessibilityIdentifier = @"invite-error";
        self.operationNotice.hidden = YES;
        UIStackView *identity =
            [[UIStackView alloc] initWithArrangedSubviews:@[
                self.serverName, self.serverAddress, self.operationNotice
            ]];
        identity.axis = UILayoutConstraintAxisVertical;
        identity.spacing = 4;
        identity.translatesAutoresizingMaskIntoConstraints = NO;
        [self.view addSubview:identity];
        [NSLayoutConstraint activateConstraints:@[
            [identity.topAnchor constraintEqualToAnchor:safe.topAnchor
                                               constant:8],
            [identity.leadingAnchor
                constraintEqualToAnchor:safe.leadingAnchor
                               constant:20],
            [identity.trailingAnchor
                constraintEqualToAnchor:safe.trailingAnchor
                               constant:-20]
        ]];
        top = identity.bottomAnchor;
    }
    [NSLayoutConstraint activateConstraints:@[
        [self.table.topAnchor constraintEqualToAnchor:top constant:8],
        [self.table.leadingAnchor
            constraintEqualToAnchor:safe.leadingAnchor],
        [self.table.trailingAnchor
            constraintEqualToAnchor:safe.trailingAnchor],
        [self.table.bottomAnchor
            constraintEqualToAnchor:self.view.keyboardLayoutGuide
                                        .topAnchor]
    ]];
    [self refresh];
}
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    [self becomeFirstResponder];
    [self refresh];
}
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    CGSize viewport = self.table.bounds.size;
    if (CGSizeEqualToSize(viewport, self.inputViewport))
        return;
    self.inputViewport = viewport;
    UITextField *field =
        self.nameInput.isFirstResponder
            ? self.nameInput
            : (self.noteInput.isFirstResponder ? self.noteInput : nil);
    if (field) {
        [self.table layoutIfNeeded];
        CGRect rect = [field convertRect:field.bounds toView:self.table];
        [self.table scrollRectToVisible:CGRectInset(rect, 0, -8)
                               animated:NO];
    }
}
- (BOOL)valid:(NSString *)text
     required:(BOOL)required
          max:(NSUInteger)maximum {
    NSString *value =
        [text stringByTrimmingCharactersInSet:
                  NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return (!required || value.length) &&
           [value lengthOfBytesUsingEncoding:NSUTF8StringEncoding] <=
               maximum &&
           [value
               rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet]
                   .location == NSNotFound;
}
- (void)edited {
    self.localError = nil;
    [self refresh];
    [self.table reloadSections:[NSIndexSet indexSetWithIndex:2]
              withRowAnimation:UITableViewRowAnimationNone];
}
- (void)updateButton {
    if (self.serversPage)
        return;
    NSString *title =
        self.code
            ? @"Show invitation"
            : (self.pending
                   ? @"Creating…"
                   : (self.busy ? @"Waiting…" : @"Create invitation"));
    self.navigationItem.rightBarButtonItem =
        [[UIBarButtonItem alloc] initWithTitle:title
                                         style:UIBarButtonItemStyleDone
                                        target:self
                                        action:@selector(primary)];
    self.navigationItem.rightBarButtonItem.accessibilityIdentifier =
        @"invite-primary";
    self.navigationItem.rightBarButtonItem.enabled =
        !self.busy && (self.code || ([self valid:self.nameInput.text
                                         required:YES
                                              max:64] &&
                                     [self valid:self.noteInput.text
                                         required:NO
                                              max:64] &&
                                     ![self problem:self.selected]));
    self.nameInput.enabled = !self.busy && !self.code;
    self.noteInput.enabled = !self.busy && !self.code;
}
- (void)refresh {
    if (!self.isViewLoaded)
        return;
    if (!self.serversPage) {
        NSString *name = self.selected[@"name"];
        NSString *address = self.selected[@"endpoint"];
        self.serverName.text =
            name ? ([name isEqual:address] ? @"Selected server" : name)
                 : (self.server ? @"Selected server unavailable"
                                : @"Choose a server");
        self.serverAddress.text = self.selected[@"endpoint"] ?: @"";
    }
    [self updateButton];
    id error = self.localError ?: self.current[@"error"];
    self.operationNotice.text =
        [error isKindOfClass:NSString.class] ? error : nil;
    self.operationNotice.hidden = self.operationNotice.text.length == 0;
    NSDictionary *data = self.current;
    if (![self.lastData isEqual:data]) {
        self.lastData = data;
        if (self.nameInput.isFirstResponder ||
            self.noteInput.isFirstResponder) {
            [self.table reloadSections:[NSIndexSet indexSetWithIndex:0]
                      withRowAnimation:UITableViewRowAnimationNone];
            [self.table reloadSections:[NSIndexSet indexSetWithIndex:2]
                      withRowAnimation:UITableViewRowAnimationNone];
        } else
            [self.table reloadData];
    }
    if (!self.serversPage && self.code &&
        ![self.shownCode isEqual:self.code] &&
        self.navigationController.topViewController == self)
        [self showCode];
}
- (void)showCode {
    if (!self.code)
        return;
    [self.view endEditing:YES];
    self.shownCode = self.code;
    ImGroupInfoPage *page = [[ImInviteCodePage alloc]
        initWithStyle:UITableViewStyleInsetGrouped];
    page.kind = @"code";
    page.title = @"Invitation";
    __weak ImInviteSomeonePage *weakSelf = self;
    page.readData = ^NSDictionary * {
      return weakSelf.current;
    };
    page.run = ^BOOL(uint32_t code, NSString *text) {
      return code == 66;
    };
    [self.navigationController
        pushViewController:page
                  animated:!UIAccessibilityIsReduceMotionEnabled()];
}
- (void)primary {
    if (self.code) {
        [self showCode];
        return;
    }
    if (!self.navigationItem.rightBarButtonItem.enabled)
        return;
    NSDictionary *payload = @{
        @"server" : self.server,
        @"name" : self.nameInput.text ?: @"",
        @"note" : self.noteInput.text ?: @"",
        @"with_access" : @(self.withAccess)
    };
    NSData *json = [NSJSONSerialization dataWithJSONObject:payload
                                                   options:0
                                                     error:nil];
    self.localError = nil;
    if (!self.run ||
        !self.run(100,
                  [[NSString alloc] initWithData:json
                                        encoding:NSUTF8StringEncoding]))
        self.localError =
            @"Check the name, note, and selected server, then try again.";
    [self refresh];
    [self.table reloadSections:[NSIndexSet indexSetWithIndex:2]
              withRowAnimation:UITableViewRowAnimationNone];
}
- (void)textFieldDidBeginEditing:(UITextField *)field {
    [self.table layoutIfNeeded];
    CGRect rect = [field convertRect:field.bounds toView:self.table];
    [self.table scrollRectToVisible:CGRectInset(rect, 0, -8) animated:YES];
}
- (BOOL)textField:(UITextField *)field
    shouldChangeCharactersInRange:(NSRange)range
                replacementString:(NSString *)string {
    return ImLimitEdit(field, range, string, 64);
}
- (BOOL)textFieldShouldReturn:(UITextField *)textField {
    [self primary];
    return NO;
}
- (NSInteger)numberOfSectionsInTableView:(UITableView *)tableView {
    return self.serversPage ? 1 : 3;
}
- (NSInteger)tableView:(UITableView *)tableView
    numberOfRowsInSection:(NSInteger)section {
    return self.serversPage ? self.servers.count : (section == 0 ? 1 : 2);
}
- (NSString *)tableView:(UITableView *)tableView
    titleForHeaderInSection:(NSInteger)section {
    if (self.serversPage || section == 0)
        return @"Server";
    return section == 1 ? @"Recipient" : @"Invitation kind";
}
- (NSString *)tableView:(UITableView *)tableView
    titleForFooterInSection:(NSInteger)section {
    if (self.serversPage)
        return @"The invitation will use the checked server.";
    if (section == 1)
        return @"The name is for your chat list. Only the optional note "
               @"goes to the recipient.";
    if (section != 2)
        return nil;
    if (self.pending)
        return @"Creating invitation…";
    if (self.busy)
        return @"Waiting for the previous action to finish.";
    NSString *reason = [self problem:self.selected];
    if (reason)
        return reason;
    if (![self valid:self.nameInput.text required:YES max:64])
        return @"Enter a short name for the recipient.";
    if (![self valid:self.noteInput.text required:NO max:64])
        return @"The note is too long: at most 64 bytes.";
    return self.withAccess ? @"Gives the recipient server access and a "
                             @"private chat. Uses one server invitation."
                           : @"Creates a private chat. Does not give the "
                             @"recipient access to create other chats.";
}
- (UITableViewCell *)tableView:(UITableView *)tableView
         cellForRowAtIndexPath:(NSIndexPath *)path {
    UITableViewCell *cell =
        [[UITableViewCell alloc] initWithStyle:UITableViewCellStyleSubtitle
                               reuseIdentifier:nil];
    UIListContentConfiguration *content = cell.defaultContentConfiguration;
    content.textProperties.numberOfLines = 0;
    content.secondaryTextProperties.numberOfLines = 0;
    if (!self.serversPage && path.section == 1) {
        UITextField *field =
            path.row == 0 ? self.nameInput : self.noteInput;
        field.translatesAutoresizingMaskIntoConstraints = NO;
        [cell.contentView addSubview:field];
        UILayoutGuide *margin = cell.contentView.layoutMarginsGuide;
        [NSLayoutConstraint activateConstraints:@[
            [field.leadingAnchor
                constraintEqualToAnchor:margin.leadingAnchor],
            [field.trailingAnchor
                constraintEqualToAnchor:margin.trailingAnchor],
            [field.topAnchor constraintEqualToAnchor:margin.topAnchor
                                            constant:6],
            [field.bottomAnchor constraintEqualToAnchor:margin.bottomAnchor
                                               constant:-6],
            [field.heightAnchor constraintGreaterThanOrEqualToConstant:36]
        ]];
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
        return cell;
    }
    if (self.serversPage) {
        NSDictionary *row = self.servers[path.row];
        content.text = row[@"name"];
        NSString *reason = [self problem:row];
        content.secondaryText =
            reason ? [NSString stringWithFormat:@"%@\n%@",
                                                row[@"endpoint"], reason]
                   : row[@"endpoint"];
        cell.accessoryType = [row[@"id"] isEqual:self.form.server]
                                 ? UITableViewCellAccessoryCheckmark
                                 : UITableViewCellAccessoryNone;
        cell.accessibilityIdentifier =
            [@"invite-server-row-" stringByAppendingString:row[@"id"]];
        if ([row[@"id"] isEqual:self.form.server])
            cell.accessibilityTraits |= UIAccessibilityTraitSelected;
    } else if (path.section == 0) {
        content.text = self.selected[@"name"] ?: @"Choose server";
        content.secondaryText =
            self.selected[@"endpoint"]
                ?: @"Choose where this invitation will work";
        cell.accessoryType = UITableViewCellAccessoryDisclosureIndicator;
        cell.accessibilityIdentifier = @"invite-server-choice";
    } else {
        content.text = path.row == 0 ? @"Private chat" : @"Server access";
        cell.accessoryType = (self.withAccess == (path.row == 1))
                                 ? UITableViewCellAccessoryCheckmark
                                 : UITableViewCellAccessoryNone;
        cell.accessibilityIdentifier =
            path.row == 0 ? @"invite-kind-private" : @"invite-kind-access";
    }
    if (!self.serversPage && path.section == 2 &&
        self.withAccess == (path.row == 1))
        cell.accessibilityTraits |= UIAccessibilityTraitSelected;
    cell.contentConfiguration = content;
    return cell;
}
- (void)tableView:(UITableView *)tableView
    didSelectRowAtIndexPath:(NSIndexPath *)path {
    [tableView deselectRowAtIndexPath:path animated:YES];
    if (self.busy || self.code)
        return;
    if (self.serversPage) {
        self.form.server = self.servers[path.row][@"id"];
        [self.form refresh];
        [self.navigationController
            popViewControllerAnimated:
                !UIAccessibilityIsReduceMotionEnabled()];
    } else if (path.section == 0) {
        [self.view endEditing:YES];
        ImInviteSomeonePage *page = [[ImInviteSomeonePage alloc]
            initWithStyle:UITableViewStyleInsetGrouped];
        page.kind = @"servers";
        page.form = self;
        page.readData = self.readData;
        page.run = self.run;
        [self.navigationController
            pushViewController:page
                      animated:!UIAccessibilityIsReduceMotionEnabled()];
    } else if (path.section == 2) {
        self.withAccess = path.row == 1;
        [self updateButton];
        [self.table reloadData];
    }
}
@end
