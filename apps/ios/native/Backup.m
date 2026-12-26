#import "Backup.h"

static const NSUInteger WordCount = 24;

@interface ImBackupPage ()
@property(nonatomic, strong) UITextField *words;
@property(nonatomic, strong) UIImageView *wordsImage;
@property(nonatomic) BOOL done;
@property(nonatomic) BOOL sharing;
@property(nonatomic) BOOL presented;
@end

@implementation ImBackupPage
- (void)prepareControls {
    [super prepareControls];
    if ([self.kind isEqual:@"backup-check"])
        self.words = [self field:@"settings-backup-words"
            placeholder:@"Three words" secure:NO];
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
- (void)viewWillDisappear:(BOOL)animated {
    [super viewWillDisappear:animated];
    if (!self.isMovingFromParentViewController) return;
    if (!self.done && ![self.kind isEqual:@"backup"])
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
            @"title":@"Write these 24 words on paper, in this order. "
                @"They show only once.",
            @"detail":@"Who has them and a backup file can read all your "
                @"messages. Keep them apart from the file."}];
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
    BOOL key = [[self state:@"key"] boolValue];
    [rows addObject:@{@"id":@"settings-backup-state",
        @"title":[self state:@"key_text"] ?: @"",
        @"detail":[self state:@"last_text"] ?: @""}];
    [rows addObject:@{@"id":@"settings-backup-about", @"title":@"",
        @"detail":@"A backup brings your messages back after you lose "
            @"your devices. A copy of the phone in iCloud holds no tnom "
            @"profile."}];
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
    if (!row[@"button"] && !row[@"field"])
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
    if ([self.owner run:@{@"op":@"backup_key"}] && [self state:@"asked"])
        [self.owner show:@"backup-words"];
}
- (void)written {
    self.done = YES;
    [self.owner run:@{@"op":@"backup_written"}];
    [self clearSensitiveContent];
    [self.owner replaceDevicePage:@"backup-check"];
}
- (void)submitWords {
    if (self.done) return;
    NSMutableData *data = [[self.words.text ?: @"" dataUsingEncoding:
        NSUTF8StringEncoding] mutableCopy];
    self.done = im_ios_settings_recovery(self.owner.token, data.bytes,
        data.length);
    [data resetBytesInRange:NSMakeRange(0, data.length)];
    self.words.text = @"";
    [self.words.undoManager removeAllActions];
    [self.owner poll];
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
- (void)refresh {
    [super refresh];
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
