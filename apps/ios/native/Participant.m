#import "Participant.h"
#import "LimitedField.h"
#import "GroupCreation.h"
#import "GroupInfo.h"
#import "InviteSomeone.h"

typedef NS_ENUM(NSInteger, ImParticipantPageKind) {
    ImProfilePage, ImAliasPage, ImVerifyPage, ImRolePage, ImAppearancePage
};
@class ImParticipantPage;
@interface ImParticipant ()
@property(nonatomic, weak) UINavigationController *navigation;
@property(nonatomic, strong) NSDictionary *data;
@property(nonatomic) uint64_t token;
@property(nonatomic) BOOL verifying;
@property(nonatomic) BOOL groupInvitation;
@property(nonatomic) UIUserInterfaceStyle previousStyle;
- (BOOL)run:(uint32_t)code text:(NSString *)text;
- (void)show:(ImParticipantPageKind)kind;
- (void)finish;
@end

@interface ImParticipantPage : UITableViewController
    <UITextFieldDelegate>
@property(nonatomic, weak) ImParticipant *owner;
@property(nonatomic) ImParticipantPageKind kind;
@property(nonatomic, strong) UITextField *alias;
@property(nonatomic) BOOL focusedOnce;
@property(nonatomic) BOOL saving;
@property(nonatomic, strong) UISegmentedControl *format;
- (void)refresh;
@end

@interface ImParticipantAliasField : UITextField
@property(nonatomic, weak) UIViewController *page;
@end
@implementation ImParticipantAliasField
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back = [UIKeyCommand
        keyCommandWithInput:UIKeyInputEscape modifierFlags:0
        action:@selector(participantBack:)];
    back.wantsPriorityOverSystemBehavior = YES;
    NSMutableArray *commands = [NSMutableArray arrayWithObject:back];
    for (UIKeyCommand *command in [super keyCommands]) {
        if (![command.input isEqualToString:UIKeyInputEscape]) {
            [commands addObject:command];
        }
    }
    return commands;
}
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    if (action == @selector(participantBack:)) return YES;
    return [super canPerformAction:action withSender:sender];
}
- (void)participantBack:(UIKeyCommand *)command {
    [self.page.navigationController popViewControllerAnimated:
        !UIAccessibilityIsReduceMotionEnabled()];
}
@end

@implementation ImParticipant
- (instancetype)initWithNavigation:(UINavigationController *)navigation {
    if ((self = [super init])) {
        self.navigation = navigation;
        navigation.delegate = self;
    }
    return self;
}
- (BOOL)isShowing { return self.token != 0; }
- (NSDictionary *)read {
    size_t length = im_ios_participant_snapshot(self.token, NULL, 0);
    if (!length || length > 256 * 1024) return nil;
    NSMutableData *bytes = [NSMutableData dataWithLength:length];
    size_t copied = im_ios_participant_snapshot(self.token,
        bytes.mutableBytes, bytes.length);
    if (!copied || copied > bytes.length) return nil;
    bytes.length = copied;
    id json = [NSJSONSerialization JSONObjectWithData:bytes
        options:0 error:nil];
    return [json isKindOfClass:NSDictionary.class] ? json : nil;
}
- (void)openSource:(uint64_t)source {
    if (self.isShowing || self.navigation.transitionCoordinator) return;
    self.token = im_ios_participant_open(source);
    if (!self.token) return;
    self.data = [self read];
    if (!self.data) { [self finish]; return; }
    self.previousStyle = self.navigation.overrideUserInterfaceStyle;
    self.navigation.overrideUserInterfaceStyle =
        [self.data[@"dark"] boolValue]
            ? UIUserInterfaceStyleDark : UIUserInterfaceStyleLight;
    [self.navigation.view endEditing:YES];
    if ([self.data[@"personal_invitation"]
            isKindOfClass:NSDictionary.class]) {
        ImInviteSomeonePage *page = [[ImInviteSomeonePage alloc]
            initWithStyle:UITableViewStyleInsetGrouped];
        __weak ImParticipant *weakSelf = self;
        page.readData = ^NSDictionary * {
          return weakSelf.data[@"personal_invitation"];
        };
        page.run = ^BOOL(uint32_t code, NSString *text) {
          return [weakSelf run:code text:text];
        };
        [self.navigation
            pushViewController:page
                      animated:!UIAccessibilityIsReduceMotionEnabled()];
    } else if ([self.data[@"creation"] isKindOfClass:NSDictionary.class]) {
        ImGroupCreationPage *page = [[ImGroupCreationPage alloc] initWithStyle:UITableViewStyleInsetGrouped];
        page.kind = @"creation";
        __weak ImParticipant *weakSelf = self;
        page.readData = ^NSDictionary *{ return weakSelf.data[@"creation"]; };
        page.run = ^BOOL(uint32_t code, NSString *text) { return [weakSelf run:code text:text]; };
        [self.navigation pushViewController:page animated:!UIAccessibilityIsReduceMotionEnabled()];
    } else if ([self.data[@"group_info"]
                   isKindOfClass:NSDictionary.class]) {
        ImGroupInfoPage *page = [[ImGroupInfoPage alloc]
            initWithStyle:UITableViewStyleInsetGrouped];
        page.kind = @"sections";
        page.title = @"Info";
        __weak ImParticipant *weakSelf = self;
        page.readData = ^NSDictionary *{
            return weakSelf.data[@"group_info"];
        };
        page.run = ^BOOL(uint32_t code, NSString *text) {
            return [weakSelf run:code text:text];
        };
        page.openMember = ^(NSString *payload) {
            if ([weakSelf run:64 text:payload]) {
                [weakSelf show:ImProfilePage];
            }
        };
        [self.navigation pushViewController:page animated:
            !UIAccessibilityIsReduceMotionEnabled()];
    } else
        [self show:ImProfilePage];
}
- (void)show:(ImParticipantPageKind)kind {
    ImParticipantPage *page = [[ImParticipantPage alloc]
        initWithStyle:UITableViewStyleInsetGrouped];
    page.owner = self;
    page.kind = kind;
    [self.navigation pushViewController:page animated:
        !UIAccessibilityIsReduceMotionEnabled()];
}
- (void)poll {
    if (!self.isShowing) return;
    NSDictionary *next = [self read];
    if (!next) { [self close]; return; }
    if ([next isEqual:self.data]) return;
    self.data = next;
    if ([next[@"member_missing"] boolValue]) {
        for (UIViewController *page in
            self.navigation.viewControllers.reverseObjectEnumerator) {
            if ([page isKindOfClass:ImGroupInfoPage.class]) {
                im_ios_participant_action(self.token, 65, NULL, 0);
                self.verifying = NO;
                self.data = [self read];
                [self.navigation popToViewController:page animated:NO];
                break;
            }
        }
    }
    for (UIViewController *page in self.navigation.viewControllers) {
        if ([page isKindOfClass:ImParticipantPage.class]) {
            [(ImParticipantPage *)page refresh];
        } else if ([page isKindOfClass:ImGroupInfoPage.class]) {
            [(ImGroupInfoPage *)page refresh];
        } else if ([page isKindOfClass:ImInviteSomeonePage.class]) {
            [(ImInviteSomeonePage *)page refresh];
        } else if ([page isKindOfClass:ImGroupCreationPage.class]) {
            [(ImGroupCreationPage *)page refresh];
        }
    }
}
- (BOOL)run:(uint32_t)code text:(NSString *)text {
    // A code page may disappear while lock already closes the flow.
    if (code == 66) {
        return im_ios_participant_action(self.token, code, NULL, 0);
    }
    NSData *utf8 = [text dataUsingEncoding:NSUTF8StringEncoding];
    BOOL accepted = im_ios_participant_action(self.token, code,
        utf8.bytes, utf8.length);
    if (!accepted) {
        [self poll];
        if (!self.isShowing) return NO;
        if ([self.data[@"personal_invitation"]
                isKindOfClass:NSDictionary.class])
            return NO;
        UIAlertController *alert = [UIAlertController
            alertControllerWithTitle:@"Action unavailable"
            message:@"The chat, participant, or permissions changed."
            preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction actionWithTitle:@"OK"
            style:UIAlertActionStyleCancel handler:nil]];
        [self.navigation.topViewController presentViewController:alert
            animated:YES completion:nil];
    }
    if (accepted && (code == 52 || code == 53)) {
        self.groupInvitation = YES;
    }
    [self poll];
    if (accepted && code == 104) [self close];
    return accepted;
}
- (void)finish {
    uint64_t token = self.token;
    self.token = 0;
    self.verifying = NO;
    self.groupInvitation = NO;
    self.data = nil;
    self.navigation.overrideUserInterfaceStyle = self.previousStyle;
    if (token) im_ios_participant_close(token);
}
- (void)close {
    if (!self.isShowing) return;
    [self.navigation.topViewController dismissViewControllerAnimated:NO
        completion:nil];
    UIViewController *root = self.navigation.viewControllers.firstObject;
    [self.navigation setViewControllers:@[root] animated:NO];
    [self finish];
}
- (void)navigationController:(UINavigationController *)navigation
    willShowViewController:(UIViewController *)page
    animated:(BOOL)animated {
    [navigation setNavigationBarHidden:
                    ![page isKindOfClass:ImParticipantPage.class] &&
                    ![page isKindOfClass:ImGroupInfoPage.class] &&
                    ![page isKindOfClass:ImGroupCreationPage.class] &&
                    ![page isKindOfClass:ImInviteSomeonePage.class]
                              animated:animated];
}
- (void)navigationController:(UINavigationController *)navigation
    didShowViewController:(UIViewController *)page
    animated:(BOOL)animated {
    if (![page isKindOfClass:ImParticipantPage.class] &&
        ![page isKindOfClass:ImGroupInfoPage.class] &&
        ![page isKindOfClass:ImGroupCreationPage.class] &&
        ![page isKindOfClass:ImInviteSomeonePage.class]) {
        if (self.isShowing) [self finish];
        return;
    }
    BOOL hasVerification = NO;
    BOOL hasInvitation = NO;
    for (UIViewController *item in navigation.viewControllers) {
        if ([item isKindOfClass:ImParticipantPage.class]
            && ((ImParticipantPage *)item).kind == ImVerifyPage) {
            hasVerification = YES;
        }
        if ([item isKindOfClass:ImGroupInfoPage.class]
            && [((ImGroupInfoPage *)item).kind isEqualToString:@"code"]) {
            hasInvitation = YES;
        }
    }
    if (self.groupInvitation && !hasInvitation) {
        self.groupInvitation = NO;
        im_ios_participant_action(self.token, 66, NULL, 0);
        [self poll];
    }
    if (self.verifying && !hasVerification) {
        im_ios_participant_action(self.token, 13, NULL, 0);
        self.verifying = NO;
        [self poll];
    }
    if ([page isKindOfClass:ImGroupInfoPage.class]
        && [self.data[@"member_selected"] boolValue]) {
        im_ios_participant_action(self.token, 65, NULL, 0);
        [self poll];
    }
}
@end

@implementation ImParticipantPage
- (void)viewDidLoad {
    [super viewDidLoad];
    NSArray *titles = @[@"Participant", @"Alias", @"Verify identity",
                        @"Role", @"Appearance"];
    self.title = titles[self.kind];
    if (self.kind == ImProfilePage && self.owner.data[@"title"]) {
        self.title = self.owner.data[@"title"];
    }
    if (self.kind == ImAliasPage && self.owner.data[@"editor_title"]) {
        self.title = self.owner.data[@"editor_title"];
    }
    self.navigationItem.backButtonDisplayMode =
        UINavigationItemBackButtonDisplayModeMinimal;
    self.tableView.keyboardDismissMode =
        UIScrollViewKeyboardDismissModeInteractive;
    self.tableView.rowHeight = UITableViewAutomaticDimension;
    self.tableView.estimatedRowHeight = 64;
    if (self.kind == ImAliasPage) {
        ImParticipantAliasField *alias = [ImParticipantAliasField new];
        alias.page = self;
        self.alias = alias;
        self.alias.font = [UIFont preferredFontForTextStyle:
            UIFontTextStyleBody];
        self.alias.adjustsFontForContentSizeCategory = YES;
        self.alias.text = self.owner.data[@"alias"];
        self.alias.placeholder = self.title;
        self.alias.accessibilityIdentifier = @"participant-alias-input";
        self.alias.clearButtonMode = UITextFieldViewModeWhileEditing;
        self.alias.returnKeyType = UIReturnKeyDone;
        self.alias.delegate = self;
        self.navigationItem.rightBarButtonItem = [[UIBarButtonItem alloc]
            initWithBarButtonSystemItem:UIBarButtonSystemItemSave
            target:self action:@selector(saveAlias)];
    }
    if (self.kind == ImVerifyPage) {
        self.format = [[UISegmentedControl alloc]
            initWithItems:@[@"Emoji", @"Words", @"Code"]];
        self.format.selectedSegmentIndex = 0;
        [self.format addTarget:self action:@selector(refresh)
            forControlEvents:UIControlEventValueChanged];
        UIView *header = [[UIView alloc] initWithFrame:
            CGRectMake(0, 0, 320, 60)];
        self.format.translatesAutoresizingMaskIntoConstraints = NO;
        [header addSubview:self.format];
        [NSLayoutConstraint activateConstraints:@[
            [self.format.leadingAnchor constraintEqualToAnchor:
                header.leadingAnchor constant:20],
            [self.format.trailingAnchor constraintEqualToAnchor:
                header.trailingAnchor constant:-20],
            [self.format.centerYAnchor constraintEqualToAnchor:
                header.centerYAnchor]
        ]];
        self.tableView.tableHeaderView = header;
    }
}
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if (self.kind == ImAliasPage && !self.focusedOnce) {
        self.focusedOnce = YES;
        [self.alias becomeFirstResponder];
        [self.alias selectAll:nil];
    } else if (self.kind != ImAliasPage) {
        [self becomeFirstResponder];
    }
}
- (BOOL)canBecomeFirstResponder { return YES; }
- (BOOL)canPerformAction:(SEL)action withSender:(id)sender {
    if (action == @selector(goBack)) return YES;
    return [super canPerformAction:action withSender:sender];
}
- (NSArray<UIKeyCommand *> *)keyCommands {
    UIKeyCommand *back = [UIKeyCommand
        keyCommandWithInput:UIKeyInputEscape modifierFlags:0
        action:@selector(goBack)];
    back.wantsPriorityOverSystemBehavior = YES;
    return [[super keyCommands] ?: @[] arrayByAddingObject:back];
}
- (void)goBack {
    [self.navigationController popViewControllerAnimated:
        !UIAccessibilityIsReduceMotionEnabled()];
}
- (void)saveAlias {
    if (self.saving) return;
    if ([self.owner run:2 text:self.alias.text ?: @""]) {
        self.saving = YES;
        [self goBack];
    }
}
- (BOOL)textField:(UITextField *)field
    shouldChangeCharactersInRange:(NSRange)range
                replacementString:(NSString *)string {
    return ImLimitEdit(field, range, string, ImOwnNameBytes);
}
- (BOOL)textFieldShouldReturn:(UITextField *)field {
    [self saveAlias];
    return NO;
}
- (void)refresh {
    if (self.isViewLoaded && self.kind != ImAliasPage) {
        [self.tableView reloadData];
    }
}
- (NSDictionary *)action:(NSInteger)code {
    for (NSDictionary *action in self.owner.data[@"actions"]) {
        if ([action[@"code"] integerValue] == code) return action;
    }
    for (NSArray *colors in self.owner.data[@"appearance"]) {
        for (NSDictionary *action in colors) {
            if ([action[@"code"] integerValue] == code) return action;
        }
    }
    return nil;
}
- (NSArray<NSArray<NSDictionary *> *> *)groups {
    if (self.kind == ImAppearancePage) {
        return self.owner.data[@"appearance"];
    }
    if (self.kind == ImAliasPage) return @[@[@{@"code": @2}]];
    if (self.kind == ImVerifyPage) return @[
        @[@{@"code": @30}], @[@{@"code": @12}]];
    NSMutableArray *roles = [NSMutableArray new];
    for (NSInteger code = 4; code <= 7; code++) {
        if ([self action:code]) [roles addObject:[self action:code]];
    }
    if (self.kind == ImRolePage) return @[roles];
    NSMutableArray *details = [NSMutableArray new];
    for (NSNumber *code in @[@2, @1]) {
        if ([self action:code.integerValue]) {
            [details addObject:[self action:code.integerValue]];
        }
    }
    if ([self.owner.data[@"direct"] boolValue]) {
        if ([self action:40]) [details addObject:[self action:40]];
    } else {
        [details addObject:@{@"code": @20}];
    }
    NSMutableArray *groups = [NSMutableArray arrayWithArray:
        @[@[@{@"code": @0}], details]];
    NSMutableArray *access = [NSMutableArray new];
    for (NSNumber *code in @[@9, @10]) {
        if ([self action:code.integerValue]) {
            [access addObject:[self action:code.integerValue]];
        }
    }
    if ([self.owner.data[@"server"] isKindOfClass:NSDictionary.class]) {
        [groups addObject:@[@{@"code": @41}]];
    }
    if (access.count) [groups addObject:access];
    if ([self action:8]) [groups addObject:@[[self action:8]]];
    return groups;
}
- (NSInteger)numberOfSectionsInTableView:(UITableView *)tableView {
    return self.groups.count;
}
- (NSInteger)tableView:(UITableView *)tableView
    numberOfRowsInSection:(NSInteger)section {
    return self.groups[section].count;
}
- (NSString *)tableView:(UITableView *)tableView
    titleForHeaderInSection:(NSInteger)section {
    if (self.kind == ImAppearancePage) {
        return section == 0 ? @"Background" : @"Chat circle";
    }
    return nil;
}
- (NSString *)tableView:(UITableView *)tableView
    titleForFooterInSection:(NSInteger)section {
    if (self.kind == ImAliasPage) {
        return self.owner.data[@"editor_help"]
            ?: @"Only on this device. Leave empty to remove the alias.";
    }
    if (self.kind == ImVerifyPage && section == 0) {
        NSString *help = @"Compare this code with the other person in "
            "person "
            "or on a call. Confirm only when the codes match.";
        return [self.owner.data[@"identity_changed"] boolValue]
            ? [@"The other person's identity changed. "
                stringByAppendingString:help] : help;
    }
    if (self.kind == ImProfilePage && section == self.groups.count - 1) {
        id notice = self.owner.data[@"notice"];
        return [notice isKindOfClass:NSString.class] ? notice : nil;
    }
    return nil;
}
- (UITableViewCell *)tableView:(UITableView *)tableView
    cellForRowAtIndexPath:(NSIndexPath *)path {
    UITableViewCell *cell = [[UITableViewCell alloc]
        initWithStyle:UITableViewCellStyleSubtitle reuseIdentifier:nil];
    NSInteger code = [self.groups[path.section][path.row][@"code"]
        integerValue];
    cell.tag = code;
    NSDictionary *data = self.owner.data;
    UIListContentConfiguration *content =
        [UIListContentConfiguration subtitleCellConfiguration];
    content.textProperties.numberOfLines = 0;
    content.secondaryTextProperties.numberOfLines = 0;
    content.textProperties.font = [UIFont preferredFontForTextStyle:
        UIFontTextStyleBody];
    cell.accessoryType = UITableViewCellAccessoryDisclosureIndicator;
    NSString *reason = [self action:code][@"reason"];
    if (![reason isKindOfClass:NSString.class]) reason = nil;
    switch (code) {
        case 0: {
            content.text = data[@"name"];
            NSMutableArray<NSString *> *details = [NSMutableArray new];
            NSString *aliasLine = [@"alias: "
                stringByAppendingString:data[@"alias"]];
            for (NSString *line in data[@"header"]) {
                if (![line isEqualToString:data[@"name"]]
                    && ![line isEqualToString:aliasLine]) {
                    [details addObject:line];
                }
            }
            content.secondaryText = details.count
                ? [details componentsJoinedByString:@"\n"]
                : ([data[@"direct"] boolValue] ? @"Personal chat"
                    : @"Chat participant");
            content.image = [UIImage systemImageNamed:
                @"person.crop.circle.fill" withConfiguration:
                    [UIImageSymbolConfiguration
                        configurationWithPointSize:56]];
            content.imageProperties.tintColor = self.view.tintColor;
            content.imageProperties.maximumSize = CGSizeMake(64, 64);
            content.imageProperties.reservedLayoutSize =
                CGSizeMake(64, 64);
            content.imageToTextPadding = 16;
            content.textProperties.font = [UIFont
                preferredFontForTextStyle:UIFontTextStyleTitle1];
            cell.accessoryType = UITableViewCellAccessoryNone;
            cell.selectionStyle = UITableViewCellSelectionStyleNone;
            break;
        }
        case 2:
            cell.accessibilityIdentifier = @"participant-alias";
            if (self.kind == ImAliasPage) {
                self.alias.translatesAutoresizingMaskIntoConstraints = NO;
                [cell.contentView addSubview:self.alias];
                UILayoutGuide *margin =
                    cell.contentView.layoutMarginsGuide;
                [NSLayoutConstraint activateConstraints:@[
                    [self.alias.leadingAnchor constraintEqualToAnchor:
                        margin.leadingAnchor],
                    [self.alias.trailingAnchor constraintEqualToAnchor:
                        margin.trailingAnchor],
                    [self.alias.topAnchor constraintEqualToAnchor:
                        margin.topAnchor],
                    [self.alias.bottomAnchor constraintEqualToAnchor:
                        margin.bottomAnchor],
                    [self.alias.heightAnchor
                        constraintGreaterThanOrEqualToConstant:44]
                ]];
                cell.accessoryType = UITableViewCellAccessoryNone;
                return cell;
            }
            content.text = [data[@"direct"] boolValue]
                ? @"Chat name" : @"Alias on this device";
            content.secondaryText = [data[@"alias"] length]
                ? data[@"alias"] : @"Not set";
            content.image = [UIImage systemImageNamed:@"pencil"];
            break;
        case 1:
            cell.accessibilityIdentifier = @"participant-verify";
            content.text = @"Verify identity";
            content.secondaryText = data[@"identity"]
                ?: ([data[@"verified"] boolValue]
                    ? @"Verified" : @"Not verified");
            if ([data[@"identity_changed"] boolValue]) {
                content.secondaryTextProperties.color =
                    UIColor.systemRedColor;
            }
            content.image = [UIImage systemImageNamed:@"checkmark.shield"];
            break;
        case 40:
            cell.accessibilityIdentifier = @"direct-info-appearance";
            content.text = @"Appearance";
            content.image = [UIImage systemImageNamed:@"paintpalette"];
            break;
        case 41: {
            cell.accessibilityIdentifier = @"direct-info-server";
            content.text = @"Server of this chat";
            NSDictionary *server = data[@"server"];
            content.secondaryText = [NSString stringWithFormat:@"%@\n%@",
                server[@"address"], server[@"invitations"]];
            content.image = [UIImage systemImageNamed:@"server.rack"];
            cell.accessoryType = UITableViewCellAccessoryNone;
            cell.selectionStyle = UITableViewCellSelectionStyleNone;
            break;
        }
        case 20:
            cell.accessibilityIdentifier = @"participant-role";
            content.text = @"Role";
            content.secondaryText = [data[@"role"] capitalizedString];
            content.image = [UIImage systemImageNamed:@"person.badge.key"];
            if (![self action:4] && ![self action:5]
                && ![self action:6] && ![self action:7]) {
                cell.accessoryType = UITableViewCellAccessoryNone;
            }
            break;
        case 30: {
            NSArray *forms = @[@"emoji", @"words", @"hex"];
            id verification = data[@"verification"];
            content.text = [verification isKindOfClass:NSDictionary.class]
                ? [verification[forms[self.format.selectedSegmentIndex]]
                    componentsJoinedByString:@"\n"]
                : @"The verification code changed. Go back and try again.";
            content.textProperties.alignment =
                UIListContentTextAlignmentCenter;
            if (self.format.selectedSegmentIndex == 0) {
                content.textProperties.font = [UIFont
                    preferredFontForTextStyle:UIFontTextStyleTitle1];
            } else if (self.format.selectedSegmentIndex == 2) {
                content.textProperties.font = [[UIFontMetrics
                    metricsForTextStyle:UIFontTextStyleBody]
                    scaledFontForFont:[UIFont monospacedSystemFontOfSize:17
                        weight:UIFontWeightRegular]];
            }
            cell.accessoryType = UITableViewCellAccessoryNone;
            cell.selectionStyle = UITableViewCellSelectionStyleNone;
            cell.accessibilityIdentifier = @"participant-code";
            break;
        }
        case 12:
            content.text = @"They match";
            content.image = [UIImage systemImageNamed:@"checkmark.shield"];
            content.textProperties.color = self.view.tintColor;
            cell.accessibilityIdentifier = @"participant-match";
            cell.accessoryType = UITableViewCellAccessoryNone;
            if (![data[@"verification"]
                isKindOfClass:NSDictionary.class]) {
                reason = @"Code changed";
            }
            break;
        default:
            content.text = [self action:code][@"title"];
            content.secondaryText = reason;
            cell.accessoryType = UITableViewCellAccessoryNone;
            if (code == 8) {
                content.text = [data[@"direct"] boolValue]
                    ? @"Delete chat" : @"Remove from group";
                content.textProperties.color = UIColor.systemRedColor;
                content.imageProperties.tintColor = UIColor.systemRedColor;
                cell.accessibilityIdentifier = @"participant-remove";
                content.image = [UIImage systemImageNamed:
                    [data[@"direct"] boolValue] ? @"trash"
                        : @"person.crop.circle.badge.minus"];
            } else if (code >= 100) {
                NSDictionary *action = [self action:code];
                cell.accessibilityIdentifier = [NSString
                    stringWithFormat:@"direct-info-color-%ld", (long)code];
                cell.accessoryType = [action[@"selected"] boolValue]
                    ? UITableViewCellAccessoryCheckmark
                    : UITableViewCellAccessoryNone;
                content.image = [UIImage systemImageNamed:@"circle.fill"];
                id color = action[@"color"];
                if ([color isKindOfClass:NSNumber.class]) {
                    uint32_t rgb = [color unsignedIntValue];
                    content.imageProperties.tintColor = [UIColor
                        colorWithRed:((rgb >> 16) & 255) / 255.0
                        green:((rgb >> 8) & 255) / 255.0
                        blue:(rgb & 255) / 255.0 alpha:1];
                } else {
                    content.imageProperties.tintColor =
                        UIColor.secondaryLabelColor;
                }
            }
            break;
    }
    if (reason) {
        content.secondaryText = reason;
        content.textProperties.color = UIColor.secondaryLabelColor;
        cell.accessibilityTraits |= UIAccessibilityTraitNotEnabled;
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
    }
    cell.contentConfiguration = content;
    return cell;
}
- (void)confirm:(NSInteger)code {
    BOOL transfer = code == 4;
    BOOL direct = [self.owner.data[@"direct"] boolValue];
    NSString *name = self.owner.data[@"name"];
    NSString *message = transfer
        ? [NSString stringWithFormat:@"Make %@ the owner? You become "
            "an admin.", name]
        : [NSString stringWithFormat:@"Remove %@ from this group?", name];
    if (direct) message = self.owner.data[@"remove_message"];
    UIAlertController *alert = [UIAlertController
        alertControllerWithTitle:transfer ? @"Transfer ownership?"
            : (direct ? @"Delete chat?" : @"Remove participant?")
        message:message
        preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel"
        style:UIAlertActionStyleCancel handler:nil]];
    __weak ImParticipantPage *weakSelf = self;
    [alert addAction:[UIAlertAction actionWithTitle:transfer
        ? @"Transfer" : (direct ? @"Delete" : @"Remove")
        style:UIAlertActionStyleDestructive
        handler:^(__unused UIAlertAction *action) {
            if (![weakSelf.owner run:(uint32_t)code text:@""]) return;
            if (transfer) [weakSelf goBack];
            else [weakSelf askRemovalAgain];
        }]];
    [self presentViewController:alert animated:YES completion:nil];
}
// In a group with no proof the first press removes nobody: Rust gives
// the reason, and only this second button removes.
- (void)askRemovalAgain {
    NSString *question = self.owner.data[@"remove_question"];
    if (![question isKindOfClass:NSString.class]) return;
    UIAlertController *alert = [UIAlertController
        alertControllerWithTitle:@"Remove participant?" message:question
        preferredStyle:UIAlertControllerStyleAlert];
    __weak ImParticipantPage *weakSelf = self;
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel"
        style:UIAlertActionStyleCancel handler:^(UIAlertAction *action) {
            // the question can end by itself: no error then
            if ([weakSelf.owner.data[@"remove_question"]
                isKindOfClass:NSString.class])
                [weakSelf.owner run:14 text:@""];
        }]];
    [alert addAction:[UIAlertAction
        actionWithTitle:self.owner.data[@"remove_anyway"]
        style:UIAlertActionStyleDestructive
        handler:^(UIAlertAction *action) {
            if ([weakSelf.owner run:8 text:@""])
                [weakSelf askRemovalAgain];
        }]];
    [self presentViewController:alert animated:YES completion:nil];
}
- (void)tableView:(UITableView *)tableView
    didSelectRowAtIndexPath:(NSIndexPath *)path {
    [tableView deselectRowAtIndexPath:path animated:YES];
    if (self.kind == ImAliasPage) return;
    NSInteger code = [tableView cellForRowAtIndexPath:path].tag;
    id reason = [self action:code][@"reason"];
    if ([reason isKindOfClass:NSString.class]) return;
    if (code == 0 || code == 30 || code == 41) return;
    if (code == 40) {
        if ([self.owner run:40 text:@""]) {
            [self.owner show:ImAppearancePage];
        }
        return;
    }
    if (code == 2) { [self.owner show:ImAliasPage]; return; }
    if (code == 20) {
        if ([self action:4] || [self action:5]
            || [self action:6] || [self action:7]) {
            [self.owner show:ImRolePage];
        }
        return;
    }
    if (code == 1) {
        if ([self.owner run:1 text:@""]) {
            self.owner.verifying = YES;
            [self.owner show:ImVerifyPage];
        }
        return;
    }
    if (code == 4 || code == 8) { [self confirm:code]; return; }
    if ([self.owner run:(uint32_t)code text:@""]
        && (self.kind == ImRolePage || code == 12)) [self goBack];
}
@end
