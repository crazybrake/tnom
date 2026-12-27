#import "GroupInfo.h"
#import "LimitedField.h"
#import <CoreImage/CoreImage.h>

NSString *ImInvitationSummary(NSString *code) {
    NSString *payload = [code hasPrefix:@"tnom:"] ? [code substringFromIndex:5] : code;
    if (payload.length <= 24) return code;
    return [NSString stringWithFormat:@"tnom:%@...%@", [payload substringToIndex:12], [payload substringFromIndex:payload.length - 12]];
}

@interface ImGroupCell : UITableViewCell
@property(nonatomic, strong) NSDictionary *target;
@end
@implementation ImGroupCell
@end
@interface ImGroupSwitch : UISwitch
@property(nonatomic, copy) NSString *payload;
@end
@implementation ImGroupSwitch
@end
@interface ImGroupField : UITextField
@property(nonatomic, weak) UIViewController *page;
@end
@implementation ImGroupField
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back =
        [UIKeyCommand keyCommandWithInput:UIKeyInputEscape
                            modifierFlags:0
                                   action:@selector(groupBack:)];
    back.wantsPriorityOverSystemBehavior = YES;
    NSMutableArray *keys = [NSMutableArray arrayWithObject:back];
    for (UIKeyCommand *key in [super keyCommands]) {
        if (![key.input isEqualToString:UIKeyInputEscape]) {
            [keys addObject:key];
        }
    }
    return keys;
}
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    return action == @selector(groupBack:) ||
           [super canPerformAction:action withSender:sender];
}
- (void)groupBack:(UIKeyCommand *)command {
    [self.page.navigationController
        popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
}
@end

@interface ImGroupInfoPage ()
@property(nonatomic, strong) NSArray<UITextField *> *fields;
@property(nonatomic) uint32_t formCode;
@property(nonatomic) BOOL focusedOnce;
@property(nonatomic) BOOL saving;
@property(nonatomic, copy) NSString *lastCode;
@property(nonatomic, strong) UIImage *qr;
@end
@implementation ImGroupInfoPage
- (BOOL)root {
    return [self.kind isEqualToString:@"sections"];
}
- (NSDictionary *)data {
    return self.readData ? self.readData() : @{};
}
- (void)viewDidLoad {
    [super viewDidLoad];
    self.tableView.keyboardDismissMode =
        UIScrollViewKeyboardDismissModeInteractive;
    self.tableView.rowHeight = UITableViewAutomaticDimension;
    self.tableView.estimatedRowHeight = 64;
    self.navigationItem.backButtonDisplayMode =
        UINavigationItemBackButtonDisplayModeMinimal;
    if (self.fields) {
        self.navigationItem.rightBarButtonItem = [[UIBarButtonItem alloc]
            initWithBarButtonSystemItem:UIBarButtonSystemItemSave
                                 target:self
                                 action:@selector(save)];
    }
    if ([self.kind isEqualToString:@"code"]) {
        self.navigationItem.rightBarButtonItem = [[UIBarButtonItem alloc]
            initWithTitle:@"Copy"
                    style:UIBarButtonItemStylePlain
                   target:self
                   action:@selector(copyCode)];
    }
}
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if (self.fields.count && !self.focusedOnce) {
        self.focusedOnce = YES;
        [self.fields.firstObject becomeFirstResponder];
        [self.fields.firstObject selectAll:nil];
    } else if (!self.fields.count)
        [self becomeFirstResponder];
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
    return [[super keyCommands] ?: @[] arrayByAddingObject:back];
}
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    return action == @selector(goBack) || [super canPerformAction:action
                                                       withSender:sender];
}
- (void)goBack {
    [self.navigationController
        popViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled()];
}
- (ImGroupInfoPage *)page:(NSString *)kind title:(NSString *)title {
    ImGroupInfoPage *page = [[ImGroupInfoPage alloc]
        initWithStyle:UITableViewStyleInsetGrouped];
    page.kind = kind;
    page.title = title;
    page.readData = self.readData;
    page.run = self.run;
    page.openMember = self.openMember;
    return page;
}
- (void)push:(ImGroupInfoPage *)page {
    [self.navigationController
        pushViewController:page
                  animated:!UIAccessibilityIsReduceMotionEnabled()];
}
- (UITextField *)field:(NSString *)value
                  name:(NSString *)name
                  page:(ImGroupInfoPage *)page {
    ImGroupField *field = [ImGroupField new];
    field.page = page;
    field.font = [UIFont preferredFontForTextStyle:UIFontTextStyleBody];
    field.adjustsFontForContentSizeCategory = YES;
    field.text = [value isKindOfClass:NSString.class] ? value : @"";
    field.placeholder = name;
    field.accessibilityIdentifier = name;
    field.clearButtonMode = UITextFieldViewModeWhileEditing;
    field.delegate = page;
    field.returnKeyType = UIReturnKeyDone;
    return field;
}
- (void)edit:(NSDictionary *)row {
    uint32_t code = [row[@"code"] unsignedIntValue];
    ImGroupInfoPage *page = [self page:@"form" title:row[@"title"]];
    page.formCode = code;
    NSString *key =
        code == 50 ? @"title" : (code == 51 ? @"own_name" : @"local_name");
    page.fields = @[ [self field:self.data[key]
                            name:@"group-info-name"
                            page:page] ];
    [self push:page];
}
- (void)linkForm {
    ImGroupInfoPage *page = [self page:@"link" title:@"Group link"];
    page.formCode = 53;
    UITextField *uses = [self field:[self.data[@"link_uses"] stringValue]
                               name:@"group-link-uses"
                               page:page];
    UITextField *days = [self field:[self.data[@"link_days"] stringValue]
                               name:@"group-link-days"
                               page:page];
    uses.keyboardType = days.keyboardType =
        UIKeyboardTypeNumbersAndPunctuation;
    uses.returnKeyType = UIReturnKeyNext;
    page.fields = @[ uses, days ];
    [self push:page];
}
- (BOOL)validNumber:(NSString *)text maximum:(unsigned long long)maximum {
    NSScanner *scanner = [NSScanner scannerWithString:text];
    unsigned long long value = 0;
    return [scanner scanUnsignedLongLong:&value] && scanner.isAtEnd &&
           value > 0 && value <= maximum;
}
- (void)save {
    if (self.saving)
        return;
    NSString *text = self.fields.firstObject.text ?: @"";
    if (self.formCode == 53) {
        NSString *days = self.fields.lastObject.text ?: @"";
        if (![self validNumber:text maximum:1000] ||
            ![self validNumber:days maximum:30]) {
            UIAlertController *alert = [UIAlertController
                alertControllerWithTitle:@"Check the link limits"
                                 message:@"Uses: 1 to 1000; days: 1 to 30."
                          preferredStyle:UIAlertControllerStyleAlert];
            [alert addAction:[UIAlertAction
                                 actionWithTitle:@"OK"
                                           style:UIAlertActionStyleCancel
                                         handler:nil]];
            [self presentViewController:alert animated:YES completion:nil];
            return;
        }
        text = [NSString stringWithFormat:@"%@ %@", text, days];
    }
    NSString *trimmed =
        [text stringByTrimmingCharactersInSet:
                  NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if ((self.formCode == 50 &&
         (!trimmed.length ||
          [trimmed lengthOfBytesUsingEncoding:NSUTF8StringEncoding] >
              64)) ||
        (self.formCode == 51 &&
         [trimmed lengthOfBytesUsingEncoding:NSUTF8StringEncoding] >
             ImOwnNameBytes)) {
        UIAlertController *alert = [UIAlertController
            alertControllerWithTitle:@"Check the name"
                             message:self.formCode == 50
                                         ? @"Enter a short group name."
                                         : @"Shorten the name, or leave "
                                           @"it empty."
                      preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction
                             actionWithTitle:@"OK"
                                       style:UIAlertActionStyleCancel
                                     handler:nil]];
        [self presentViewController:alert animated:YES completion:nil];
        return;
    }
    if (self.run(self.formCode, text)) {
        self.saving = YES;
        if (self.formCode == 53) {
            ImGroupInfoPage *page = [self page:@"code"
                                         title:@"Invitation"];
            NSMutableArray *stack =
                self.navigationController.viewControllers.mutableCopy;
            [stack removeLastObject];
            [stack addObject:page];
            [self.navigationController
                setViewControllers:stack
                          animated:
                              !UIAccessibilityIsReduceMotionEnabled()];
        } else
            [self goBack];
    }
}
- (BOOL)textField:(UITextField *)field
    shouldChangeCharactersInRange:(NSRange)range
                replacementString:(NSString *)string {
    NSUInteger maximum = self.formCode == 53   ? 8
                         : self.formCode == 51 ? ImOwnNameBytes
                                               : 64;
    return ImLimitEdit(field, range, string, maximum);
}
- (BOOL)textFieldShouldReturn:(UITextField *)field {
    if (self.fields.count == 2 && field == self.fields.firstObject) {
        [self.fields.lastObject becomeFirstResponder];
        [self.fields.lastObject selectAll:nil];
    } else
        [self save];
    return NO;
}
- (void)copyCode {
    NSString *code = self.data[@"invitation"];
    if ([code isKindOfClass:NSString.class] && code.length) {
        UIPasteboard.generalPasteboard.string = code;
    }
}
- (NSArray *)sections {
    if (self.fields)
        return @[ @{@"rows" : @[]} ];
    if ([self.kind isEqualToString:@"code"]) {
        id code = self.data[@"invitation"];
        NSString *text = [code isKindOfClass:NSString.class] ? code : nil;
        id notice = self.data[@"notice"];
        if (!text)
            text = [notice isKindOfClass:NSString.class]
                       ? notice
                       : ([self.data[@"busy"] boolValue]
                              ? @"Creating invitation…"
                              : @"Waiting for the invitation");
        return @[ @{@"rows" : @[ @{@"code" : @90, @"title" : text} ]} ];
    }
    return self.data[self.kind] ?: @[];
}
- (NSInteger)numberOfSectionsInTableView:(UITableView *)tableView {
    return self.sections.count;
}
- (NSInteger)tableView:(UITableView *)tableView
    numberOfRowsInSection:(NSInteger)section {
    if (self.fields)
        return self.fields.count;
    return [self.sections[section][@"rows"] count];
}
- (NSString *)tableView:(UITableView *)tableView
    titleForHeaderInSection:(NSInteger)section {
    return self.sections[section][@"title"];
}
- (NSString *)tableView:(UITableView *)tableView
    titleForFooterInSection:(NSInteger)section {
    if ([self.kind isEqualToString:@"link"])
        return @"Uses: 1 to 1000; "
                "days: 1 to 30. Each join needs approval by an owner or "
                "admin.";
    if (self.fields)
        return self.formCode == 50
                   ? @"Group name, for all members."
                   : (self.formCode == 51
                          ? @"Your name in this group, seen by all "
                            @"members. Empty removes it."
                          : @"Only on this device. Empty restores the "
                            @"group name.");
    if ([self.kind isEqualToString:@"invites"]) {
        return @"Tap an invitation to revoke it.";
    }
    if ([self.kind isEqualToString:@"requests"]) {
        return @"Compare the request code with the person before "
               @"approving.";
    }
    id notice = self.data[@"notice"];
    return [notice isKindOfClass:NSString.class] ? notice : nil;
}
- (void)refresh {
    if (!self.isViewLoaded || self.fields)
        return;
    self.navigationItem.rightBarButtonItem.enabled =
        [self.data[@"invitation"] isKindOfClass:NSString.class];
    if ([self.kind isEqualToString:@"code"] && self.lastCode &&
        [self.lastCode isEqual:self.data[@"invitation"]])
        return;
    [self.tableView reloadData];
}
- (UITableViewCell *)tableView:(UITableView *)tableView
         cellForRowAtIndexPath:(NSIndexPath *)path {
    ImGroupCell *cell =
        [[ImGroupCell alloc] initWithStyle:UITableViewCellStyleSubtitle
                           reuseIdentifier:nil];
    if (self.fields) {
        UITextField *field = self.fields[path.row];
        field.translatesAutoresizingMaskIntoConstraints = NO;
        [cell.contentView addSubview:field];
        UILayoutGuide *margin = cell.contentView.layoutMarginsGuide;
        [NSLayoutConstraint activateConstraints:@[
            [field.leadingAnchor
                constraintEqualToAnchor:margin.leadingAnchor],
            [field.trailingAnchor
                constraintEqualToAnchor:margin.trailingAnchor],
            [field.topAnchor constraintEqualToAnchor:margin.topAnchor],
            [field.bottomAnchor
                constraintEqualToAnchor:margin.bottomAnchor],
            [field.heightAnchor constraintGreaterThanOrEqualToConstant:44]
        ]];
        return cell;
    }
    NSDictionary *row = self.sections[path.section][@"rows"][path.row];
    cell.target = row;
    NSInteger code = [row[@"code"] integerValue];
    cell.accessibilityIdentifier =
        [NSString stringWithFormat:@"group-info-%ld", (long)code];
    UIListContentConfiguration *content =
        [UIListContentConfiguration subtitleCellConfiguration];
    content.text = row[@"title"];
    content.secondaryText = row[@"detail"];
    content.textProperties.numberOfLines = 0;
    content.secondaryTextProperties.numberOfLines = 0;
    cell.accessoryType = code ? UITableViewCellAccessoryDisclosureIndicator
                              : UITableViewCellAccessoryNone;
    if (!code)
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
    id reason = row[@"reason"];
    BOOL blocked = [reason isKindOfClass:NSString.class];
    if (blocked) {
        NSString *detail = row[@"detail"] ?: @"";
        content.secondaryText =
            detail.length
                ? [NSString stringWithFormat:@"%@\n%@", detail, reason]
                : reason;
        content.textProperties.color = UIColor.secondaryLabelColor;
        cell.accessibilityTraits |= UIAccessibilityTraitNotEnabled;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
    }
    if ([row[@"header"] boolValue]) {
        content.textProperties.font =
            [UIFont preferredFontForTextStyle:UIFontTextStyleTitle1];
        content.image =
            [UIImage systemImageNamed:@"person.3.fill"
                    withConfiguration:[UIImageSymbolConfiguration
                                          configurationWithPointSize:56]];
        content.imageToTextPadding = 16;
        content.imageProperties.maximumSize = CGSizeMake(64, 64);
        content.imageProperties.reservedLayoutSize = CGSizeMake(64, 64);
        content.imageProperties.tintColor = self.view.tintColor;
    }
    if (code == 55 || code == 70) {
        if (!blocked)
            content.textProperties.color = UIColor.systemRedColor;
    }
    if (code == 80) {
        ImGroupSwitch *toggle = [ImGroupSwitch new];
        toggle.payload = row[@"payload"];
        toggle.on = [row[@"on"] boolValue];
        toggle.enabled = !blocked;
        toggle.accessibilityLabel = row[@"title"];
        [toggle addTarget:self
                      action:@selector(rightChanged:)
            forControlEvents:UIControlEventValueChanged];
        cell.accessoryView = toggle;
        cell.accessoryType = UITableViewCellAccessoryNone;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
    }
    if (code == 90) {
        NSString *text = self.data[@"invitation"];
        if ([text isKindOfClass:NSString.class]) {
            if (![text isEqualToString:self.lastCode]) {
                self.lastCode = text;
                CIFilter *filter =
                    [CIFilter filterWithName:@"CIQRCodeGenerator"];
                [filter
                    setValue:[text dataUsingEncoding:NSUTF8StringEncoding]
                      forKey:@"inputMessage"];
                CIImage *qr = filter.outputImage;
                self.qr =
                    qr ? [UIImage
                             imageWithCIImage:
                                 [qr imageByApplyingTransform:
                                         CGAffineTransformMakeScale(6, 6)]]
                       : nil;
            }
            content.image = self.qr;
            content.imageProperties.maximumSize = CGSizeMake(220, 220);
            content.imageProperties.reservedLayoutSize =
                CGSizeMake(220, 220);
        }
        if ([text isKindOfClass:NSString.class]) {
            UIStackView *stack = [UIStackView new];
            stack.axis = UILayoutConstraintAxisVertical;
            stack.spacing = 16;
            stack.alignment = UIStackViewAlignmentFill;
            stack.translatesAutoresizingMaskIntoConstraints = NO;
            UITextView *value = [UITextView new];
            value.editable = NO;
            value.selectable = YES;
            value.scrollEnabled = NO;
            value.text = ImInvitationSummary(text);
            value.font =
                [UIFont preferredFontForTextStyle:UIFontTextStyleBody];
            value.adjustsFontForContentSizeCategory = YES;
            value.textColor = UIColor.labelColor;
            value.backgroundColor = UIColor.clearColor;
            value.accessibilityIdentifier = @"group-invitation-code";
            [stack addArrangedSubview:value];
            if (self.qr) {
                UIImageView *image =
                    [[UIImageView alloc] initWithImage:self.qr];
                image.contentMode = UIViewContentModeScaleAspectFit;
                image.isAccessibilityElement = YES;
                image.accessibilityLabel = @"Invitation QR code";
                image.accessibilityIdentifier = @"group-invitation-qr";
                image.backgroundColor = UIColor.whiteColor;
                image.layer.magnificationFilter = kCAFilterNearest;
                [image.heightAnchor constraintEqualToConstant:220].active =
                    YES;
                [stack addArrangedSubview:image];
            }
            [cell.contentView addSubview:stack];
            UILayoutGuide *margin = cell.contentView.layoutMarginsGuide;
            [NSLayoutConstraint activateConstraints:@[
                [stack.leadingAnchor
                    constraintEqualToAnchor:margin.leadingAnchor],
                [stack.trailingAnchor
                    constraintEqualToAnchor:margin.trailingAnchor],
                [stack.topAnchor constraintEqualToAnchor:margin.topAnchor],
                [stack.bottomAnchor
                    constraintEqualToAnchor:margin.bottomAnchor]
            ]];
            cell.selectionStyle = UITableViewCellSelectionStyleNone;
            return cell;
        }
        cell.accessoryType = UITableViewCellAccessoryNone;
    }
    cell.contentConfiguration = content;
    return cell;
}
- (void)rightChanged:(ImGroupSwitch *)toggle {
    NSString *payload = [NSString
        stringWithFormat:@"%@:%d", toggle.payload, toggle.on ? 1 : 0];
    self.run(80, payload);
    [self refresh];
}
- (void)confirmRow:(NSDictionary *)row {
    uint32_t code = [row[@"code"] unsignedIntValue];
    NSString *title = code == 55
        ? self.data[@"leave_title"] ?: @"Leave group?"
        : @"Revoke invitation?";
    NSString *action = code == 55
        ? self.data[@"leave_action"] ?: @"Leave" : @"Revoke";
    NSString *message =
        code == 55 ? self.data[@"leave_message"] : row[@"detail"];
    UIAlertController *alert = [UIAlertController
        alertControllerWithTitle:title
                         message:message
                  preferredStyle:UIAlertControllerStyleAlert];
    [alert
        addAction:[UIAlertAction actionWithTitle:@"Cancel"
                                           style:UIAlertActionStyleCancel
                                         handler:nil]];
    __weak ImGroupInfoPage *weakSelf = self;
    [alert
        addAction:[UIAlertAction
                      actionWithTitle:action
                                style:UIAlertActionStyleDestructive
                              handler:^(__unused UIAlertAction *tapped) {
                                  ImGroupInfoPage *page = weakSelf;
                                  if (page)
                                      page.run(code,
                                               row[@"payload"] ?: @"");
                              }]];
    [self presentViewController:alert animated:YES completion:nil];
}
- (void)requestRow:(NSDictionary *)row {
    UIAlertController *alert = [UIAlertController
        alertControllerWithTitle:row[@"title"]
                         message:row[@"detail"]
                  preferredStyle:UIAlertControllerStyleAlert];
    __weak ImGroupInfoPage *weakSelf = self;
    for (NSNumber *code in @[ @71, @72 ]) {
        [alert
            addAction:[UIAlertAction
                          actionWithTitle:code.intValue == 71 ? @"Approve"
                                                              : @"Reject"
                                    style:UIAlertActionStyleDefault
                                  handler:^(
                                      __unused UIAlertAction *action) {
                                      ImGroupInfoPage *page = weakSelf;
                                      if (page)
                                          page.run(code.unsignedIntValue,
                                                   row[@"payload"]);
                                  }]];
    }
    [alert
        addAction:[UIAlertAction actionWithTitle:@"Cancel"
                                           style:UIAlertActionStyleCancel
                                         handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}
- (void)tableView:(UITableView *)tableView
    didSelectRowAtIndexPath:(NSIndexPath *)path {
    [tableView deselectRowAtIndexPath:path animated:YES];
    if (self.fields)
        return;
    NSDictionary *row =
        ((ImGroupCell *)[tableView cellForRowAtIndexPath:path]).target;
    uint32_t code = [row[@"code"] unsignedIntValue];
    if ([row[@"reason"] isKindOfClass:NSString.class])
        return;
    switch (code) {
    case 50:
    case 51:
    case 54:
        [self edit:row];
        break;
    case 52:
        if (self.run(52, @""))
            [self push:[self page:@"code" title:@"Invitation"]];
        break;
    case 53:
        [self linkForm];
        break;
    case 55:
    case 70:
        [self confirmRow:row];
        break;
    case 56:
        [self push:[self page:@"members" title:@"Members"]];
        break;
    case 57:
        [self push:[self page:@"invites" title:@"Invitations"]];
        break;
    case 58:
        [self push:[self page:@"requests" title:@"Join requests"]];
        break;
    case 59:
        [self push:[self page:@"rights" title:@"Admin rights"]];
        break;
    case 64:
        if (self.openMember)
            self.openMember(row[@"payload"]);
        break;
    case 71:
        [self requestRow:row];
        break;
    case 67:
        self.run(67, row[@"payload"]);
        break;
    case 90:
        [self copyCode];
        break;
    default:
        break;
    }
}
@end
