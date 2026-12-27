#import "Backup.h"

static const NSUInteger WordCount = 24;

@interface ImBackupPage ()
// The last error that VoiceOver spoke; a new entry clears it.
@property(nonatomic, copy) NSString *spoken;
@property(nonatomic, strong) UITextField *words;
@property(nonatomic, strong) UIImageView *wordsImage;
@property(nonatomic) BOOL done;
@property(nonatomic) BOOL sharing;
@property(nonatomic) BOOL presented;
@end

@implementation ImBackupPage
- (void)prepareControls {
    [super prepareControls];
    BOOL old = [self.kind isEqual:@"backup-old"];
    if (old || [self.kind isEqual:@"backup-check"]) {
        self.words = [self field:@"settings-backup-words"
            placeholder:old ? @"24 words" : @"Three words" secure:NO];
        // no keyboard keeps or checks a word
        self.words.spellCheckingType = UITextSpellCheckingTypeNo;
        self.words.inlinePredictionType = UITextInlinePredictionTypeNo;
    }
    if (old) self.title = [self state:@"words_title"];
    if ([self.kind isEqual:@"backup-guide"])
        self.title = [self shown:@"guide"][@"title"];
    if ([self.kind isEqual:@"backup-words"]) {
        self.wordsImage = [UIImageView new];
        self.wordsImage.contentMode = UIViewContentModeScaleAspectFit;
        self.wordsImage.isAccessibilityElement = YES;
        self.wordsImage.accessibilityLabel = @"QR code of the words";
        self.wordsImage.layer.magnificationFilter = kCAFilterNearest;
    }
}
- (NSDictionary *)backup { return self.owner.data[@"backup"]; }
- (id)state:(NSString *)key {
    id value = self.backup[key];
    return value == NSNull.null ? nil : value;
}
- (id)shown:(NSString *)key {
    id value = self.owner.data[key];
    return value == NSNull.null ? nil : value;
}
- (void)viewWillDisappear:(BOOL)animated {
    [super viewWillDisappear:animated];
    if (!self.isMovingFromParentViewController) return;
    if (!self.done && [@[@"backup-words", @"backup-check", @"backup-old"]
        containsObject:self.kind])
        [self.owner run:@{@"op":@"backup_cancel"}];
    if (self.sharing) [self finishShare:NO];
    [self clearSensitiveContent];
}
- (void)clearSensitiveContent {
    [super clearSensitiveContent];
    self.words.text = @"";
    [self.words.undoManager removeAllActions];
    if (!self.wordsImage) return;
    self.wordsImage.image = nil;
    // a visible cell keeps its text until the next refresh
    for (UITableViewCell *cell in self.tableView.visibleCells) {
        cell.textLabel.attributedText = nil;
        cell.textLabel.text = nil;
        cell.detailTextLabel.text = nil;
    }
}
// The words of the core, only while they are to be written down.
- (NSArray<NSString *> *)newWords {
    uint64_t token = self.owner.token;
    size_t length = im_ios_settings_words(token, NULL, 0);
    if (!length || length > 4096) return nil;
    NSMutableData *data = [NSMutableData dataWithLength:length];
    size_t copied = im_ios_settings_words(token, data.mutableBytes,
        data.length);
    NSString *text = copied == length ? [[NSString alloc]
        initWithData:data encoding:NSUTF8StringEncoding] : nil;
    [data resetBytesInRange:NSMakeRange(0, data.length)];
    if (!self.wordsImage.image) self.wordsImage.image = ImQRImage(text);
    NSArray *words = [text componentsSeparatedByString:@" "];
    return words.count == WordCount ? words : nil;
}
- (NSArray<NSDictionary *> *)rows {
    if (!self.backup) return @[];
    __weak ImBackupPage *weakSelf = self;
    NSMutableArray *rows = [NSMutableArray new];
    if ([self.kind isEqual:@"backup-words"]) {
        NSArray *words = [self newWords];
        if (!words) return @[];
        [rows addObject:@{@"id":@"settings-backup-paper",
            @"title":[self state:@"write_down"] ?: @""}];
        NSUInteger half = WordCount / 2;
        for (NSUInteger n = 0; n < half; ++n)
            [rows addObject:@{@"id":[NSString stringWithFormat:
                @"settings-backup-word-%lu", (unsigned long)n],
                @"title":[NSString stringWithFormat:@"%lu  %@\t%lu  %@",
                    (unsigned long)n + 1, words[n],
                    (unsigned long)(n + half + 1), words[n + half]],
                @"words":@YES}];
        [rows addObject:@{@"id":@"settings-backup-qr", @"title":@"",
            @"words_qr":@YES}];
        [rows addObject:[self action:@"settings-backup-written"
            title:@"I wrote them down" run:^{ [weakSelf written]; }]];
        return rows;
    }
    if ([self.kind isEqual:@"backup-check"]) {
        NSArray *asked = [self state:@"asked"];
        if (asked.count != 3) return @[];
        [rows addObject:@{@"id":@"settings-backup-asked",
            @"title":[NSString stringWithFormat:
                @"Type the words %@, %@, and %@ from your paper",
                asked[0], asked[1], asked[2]]}];
        [rows addObject:@{@"id":@"settings-backup-field", @"title":@"",
            @"field":self.words}];
        [rows addObject:[self action:@"settings-backup-check"
            title:@"Continue" run:^{ [weakSelf submitWords]; }]];
        return rows;
    }
    if ([self.kind isEqual:@"backup-old"]) {
        NSString *wrong = [self state:@"roots_error"];
        [rows addObject:@{@"id":@"settings-backup-needed",
            @"title":[self state:@"words_text"] ?: @""}];
        [rows addObject:@{@"id":@"settings-backup-field", @"title":@"",
            @"field":self.words}];
        if (wrong) [rows addObject:@{@"id":@"settings-backup-wrong",
            @"title":wrong, @"wrong":@YES}];
        [rows addObject:[self action:@"settings-backup-send"
            title:@"Continue" run:^{ [weakSelf submitWords]; }]];
        [rows addObject:[self action:@"settings-backup-lost"
            title:[self state:@"words_lost"] ?: @""
            run:^{ [weakSelf lostWords]; }]];
        return rows;
    }
    if ([self.kind isEqual:@"backup-guide"]) {
        for (NSString *line in [self shown:@"guide"][@"lines"])
            [rows addObject:@{@"id":[NSString stringWithFormat:
                @"settings-guide-%lu", (unsigned long)rows.count],
                @"title":line}];
        return rows;
    }
    for (NSString *key in @[@"replaced_text", @"return_text"])
        if ([self shown:key]) [rows addObject:@{@"title":[self shown:key],
            @"id":[@"settings-backup-" stringByAppendingString:key]}];
    if ([self shown:@"guide"]) [rows addObject:@{
        @"id":@"settings-backup-guide", @"push":@"backup-guide",
        @"title":[self shown:@"guide"][@"title"]}];
    BOOL key = [[self state:@"key"] boolValue];
    [rows addObject:@{@"id":@"settings-backup-state",
        @"title":[self state:@"key_text"] ?: @"",
        @"detail":[self state:@"last_text"] ?: @""}];
    [rows addObject:@{@"id":@"settings-backup-about", @"title":@"",
        @"detail":@"A backup brings your messages back after you lose "
            @"your devices. A copy of the phone in iCloud holds no tnom "
            @"profile."}];
    for (NSString *note in [self state:@"notes"])
        [rows addObject:@{@"id":[NSString stringWithFormat:
            @"settings-backup-note-%lu", (unsigned long)rows.count],
            @"title":note}];
    if ([self state:@"words_text"])
        [rows addObject:[self action:@"settings-backup-old"
            title:[self state:@"words_action"] ?: @""
            run:^{ [weakSelf typeOldWords]; }]];
    if ([[self state:@"can_make"] boolValue])
        [rows addObject:[self action:@"settings-backup-key"
            title:key ? @"New recovery key" : @"Make a recovery key"
            run:^{ [weakSelf makeKey]; }]];
    if (key) {
        BOOL writing = [[self state:@"writing"] boolValue];
        [rows addObject:writing
            ? @{@"id":@"settings-backup-writing",
                @"title":@"Writing the backup…"}
            : [self action:@"settings-backup-now" title:@"Back up now"
                run:^{ [weakSelf share]; }]];
    }
    NSString *failed = [self state:@"failed"];
    if (failed) [rows addObject:@{@"id":@"settings-backup-failed",
        @"title":failed}];
    return rows;
}
- (void)configure:(UITableViewCell *)cell row:(NSDictionary *)row {
    [super configure:cell row:row];
    cell.textLabel.attributedText = nil;
    cell.textLabel.text = row[@"title"];
    if (row[@"words"]) {
        NSMutableParagraphStyle *style = [NSMutableParagraphStyle new];
        CGFloat half = MAX(120, (self.tableView.bounds.size.width - 72)
            / 2);
        style.tabStops = @[[[NSTextTab alloc]
            initWithTextAlignment:NSTextAlignmentLeft location:half
            options:@{}]];
        cell.textLabel.attributedText = [[NSAttributedString alloc]
            initWithString:row[@"title"] attributes:@{
                NSParagraphStyleAttributeName:style,
                NSFontAttributeName:cell.textLabel.font}];
    }
    if (row[@"words_qr"]) {
        self.wordsImage.frame = CGRectMake(0, 0, 160, 160);
        cell.accessoryView = self.wordsImage;
        cell.isAccessibilityElement = NO;
    }
    if (row[@"wrong"]) cell.textLabel.textColor = UIColor.systemRedColor;
    if (!row[@"button"] && !row[@"field"] && !row[@"push"])
        cell.selectionStyle = UITableViewCellSelectionStyleNone;
}
- (CGFloat)tableView:(UITableView *)tableView
    heightForRowAtIndexPath:(NSIndexPath *)path {
    NSArray *rows = [self sectionRows:path.section];
    if (path.row < (NSInteger)rows.count && rows[path.row][@"words_qr"])
        return 176;
    return [super tableView:tableView heightForRowAtIndexPath:path];
}
- (void)makeKey {
    if (![self.owner run:@{@"op":@"backup_key"}]) return;
    NSString *panel = [self state:@"panel"];
    if ([panel isEqual:@"words"]) [self.owner show:@"backup-old"];
    else if ([panel isEqual:@"loss"]) [self askLoss];
    else if ([self state:@"asked"]) [self.owner show:@"backup-words"];
}
- (void)lostWords {
    self.words.text = @"";
    [self.words.undoManager removeAllActions];
    if ([self.owner run:@{@"op":@"backup_lost"}] &&
        [[self state:@"panel"] isEqual:@"loss"]) [self askLoss];
}
// The core names the loss; only the yes to this question accepts it.
- (void)askLoss {
    UIAlertController *alert = [UIAlertController
        alertControllerWithTitle:[self state:@"words_title"]
        message:[self state:@"loss_text"]
        preferredStyle:UIAlertControllerStyleAlert];
    __weak ImBackupPage *weakSelf = self;
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel"
        style:UIAlertActionStyleCancel handler:^(UIAlertAction *action) {
            [weakSelf.owner run:@{@"op":@"backup_cancel"}];
        }]];
    [alert addAction:[UIAlertAction
        actionWithTitle:[self state:@"loss_action"]
        style:UIAlertActionStyleDestructive
        handler:^(UIAlertAction *action) { [weakSelf acceptLoss]; }]];
    [self presentViewController:alert animated:YES completion:nil];
}
- (void)acceptLoss {
    BOOL old = [self.kind isEqual:@"backup-old"];
    // the page goes, and the new key stays
    self.done = old;
    [self.owner run:@{@"op":@"backup_accept_loss"}];
    if (![self state:@"asked"]) {
        self.done = NO;
        [self refresh];
    } else if (old) [self.owner replaceDevicePage:@"backup-words"];
    else [self.owner show:@"backup-words"];
}
- (void)written {
    self.done = YES;
    [self.owner run:@{@"op":@"backup_written"}];
    [self clearSensitiveContent];
    [self.owner replaceDevicePage:@"backup-check"];
}
- (void)announce:(NSString *)text {
    UIAccessibilityPostNotification(
        UIAccessibilityAnnouncementNotification, text);
}
- (void)submitWords {
    if (self.done) return;
    BOOL old = [self.kind isEqual:@"backup-old"];
    if (old && [[self state:@"roots_pending"] boolValue]) return;
    NSMutableData *data = [[self.words.text ?: @"" dataUsingEncoding:
        NSUTF8StringEncoding] mutableCopy];
    BOOL taken = old
        ? im_ios_settings_old_words(self.owner.token, data.bytes,
            data.length)
        : im_ios_settings_recovery(self.owner.token, data.bytes,
            data.length);
    [data resetBytesInRange:NSMakeRange(0, data.length)];
    self.spoken = nil;
    // of 24 words one can be wrong: they stay for a change
    if (!old || taken) self.words.text = @"";
    self.done = taken && !old;
    [self.words.undoManager removeAllActions];
    [self.owner poll];
    // the same error again changes no data, so it brings no refresh
    [self speakError];
    if (!self.done) return;
    [self.view endEditing:YES];
    [self.navigationController popViewControllerAnimated:
        !UIAccessibilityIsReduceMotionEnabled()];
}
- (BOOL)textFieldShouldReturn:(UITextField *)field {
    if (field != self.words) return [super textFieldShouldReturn:field];
    [self submitWords];
    return NO;
}
- (void)share {
    if (self.sharing) return;
    self.presented = NO;
    self.sharing = [self.owner run:@{@"op":@"backup_share",
        @"directory":NSTemporaryDirectory()}];
}
// The core removes the file in each case; only a sent one counts.
- (void)finishShare:(BOOL)sent {
    self.sharing = NO;
    self.presented = NO;
    [self.owner run:@{@"op":@"backup_sent", @"sent":@(sent)}];
}
// The form of the old words closes when the core has their keys.
- (void)closeOldWords {
    if (self.done || ![self.kind isEqual:@"backup-old"] ||
        !self.owner.isShowing || [self state:@"panel"]) return;
    if (self.navigationController.topViewController != self) return;
    self.done = YES;
    [self clearSensitiveContent];
    [self.view endEditing:YES];
    [self.navigationController popViewControllerAnimated:
        !UIAccessibilityIsReduceMotionEnabled()];
}
- (void)speakError {
    if (![self.kind isEqual:@"backup-old"]) return;
    NSString *wrong = [self state:@"roots_error"];
    if (wrong && ![wrong isEqual:self.spoken]) [self announce:wrong];
    self.spoken = wrong;
}
- (void)refresh {
    [super refresh];
    [self closeOldWords];
    [self speakError];
    if (!self.sharing) return;
    if ([self state:@"failed"]) { self.sharing = NO; return; }
    NSString *file = [self state:@"file"];
    if (!file || self.presented || !self.view.window) return;
    self.presented = YES;
    UIActivityViewController *sheet = [[UIActivityViewController alloc]
        initWithActivityItems:@[[NSURL fileURLWithPath:file]]
        applicationActivities:nil];
    __weak ImBackupPage *weakSelf = self;
    sheet.completionWithItemsHandler = ^(UIActivityType type,
        BOOL completed, NSArray *items, NSError *error) {
        [weakSelf finishShare:completed && !error];
    };
    sheet.popoverPresentationController.sourceView = self.view;
    sheet.popoverPresentationController.sourceRect = CGRectMake(
        CGRectGetMidX(self.view.bounds), CGRectGetMidY(self.view.bounds),
        1, 1);
    [self presentViewController:sheet animated:YES completion:nil];
}
@end
