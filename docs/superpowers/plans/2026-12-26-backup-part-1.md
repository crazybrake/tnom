# backup part 1: the archive and the history, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development or superpowers:executing-plans to
> implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** a person reads the old chats again on a new device from a file
and 24 words, with no server.

**Architecture:** a new directory `im-core/src/backup/` holds the words,
the keys, and the file format, with no knowledge of the client.
`im-core/src/client/backup.rs` joins it with the state, the self group, and
the vault. the worker of `im-app` writes in a thread of its own; the three
clients get their screens last.

**Tech Stack:** Rust, `sha2`, `chacha20poly1305`, serde JSON, SQLite vault,
GPUI, ratatui, UIKit. no new dependency.

**Spec:**
[`2026-12-26-backup-part-1-design.md`](../specs/2026-12-26-backup-part-1-design.md)

## Global Constraints

- branch `feat/backup-1` from `master`. the owner merges; no push without a
  request.
- source lines at most 75 characters; [coding style](../../rules/code.md).
- labels, sizes, and names exactly as in the spec: `TNOMBKUP`, version 1,
  records of at most 1 MiB, 24 words, 7 days, two files.
- `R` and the words never go into the vault, a log, an error text, or an
  event with `Debug`. they are in `Zeroizing`.
- the archive holds no token, key, or server address.
- no server change and no wire change outside the self group. an old own
  device ignores the new self events.
- the UI thread and the sync do not wait for an archive.
- each new stored field has `#[serde(default)]`.
- each task updates the documents of its part in the same commit, formatted
  with `rumdl`.

## Review Focus

1. a restore, then the first weekly archive of the new profile: the
   restored chats must be in it (task 3,
   `an_archive_keeps_the_restored_chats`).
2. a full disk or a removed drive in the middle of a write: the last good
   file must stay (task 4, `a_failed_write_keeps_the_last_file`).
3. words typed with capitals, extra spaces, or line breaks: they must work
   (task 1, `words_are_read_as_people_type_them`).
4. a cloud folder that cut the file: nothing may go into the profile (task
   5, `a_cut_file_changes_nothing`).
5. a profile that restored and then links to a device that lives: each chat
   must show once, with no double message (task 5,
   `a_linked_chat_takes_its_restored_history`).

---

### Task 1: the words and the keys

**Files:**

- Create: `crates/im-core/src/backup/mod.rs`, `words.rs`, `english.txt`
- Modify: `crates/im-core/src/lib.rs`, `docs/code-map.md`

**Interfaces:**

- Produces: `RecoveryKey::generate() -> Result<RecoveryKey>`,
  `RecoveryKey::words(&self) -> Zeroizing<String>`,
  `RecoveryKey::parse(&str) -> Result<RecoveryKey, WordsError>`,
  `RecoveryKey::keys(&self) -> BackupKeys`.
- Produces:
  `struct BackupKeys { archive: Secret32, roots: Option<Secret32>, id: [u8; 8] }`;
  `Secret32` is `Zeroizing<[u8; 32]>` with serde and with no `Debug`.
- Produces: `enum WordsError { Count(usize), Unknown(usize), Checksum }`;
  `Unknown` has the place of the word from 1, never the word.

- [ ] **Step 1:** add `english.txt` from the BIP 39 repository and the test
      `the_word_list_is_the_standard_one`: 2048 lines, sorted, SHA-256
      `2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda`.
      if the hash differs, stop and check the source.
- [ ] **Step 2:** write the failing tests:
  - `the_standard_vectors_pass`: 32 bytes of `0x00` give 23 times `abandon`
    and then `art`; 32 bytes of `0xff` give 23 times `zoo` and then `vote`;
    both parse back.
  - `words_are_read_as_people_type_them`: capitals, double spaces, and line
    breaks parse to the same key.
  - `a_wrong_word_names_its_place`: 23 words give `Count(23)`; an unknown
    fifth word gives `Unknown(5)`; two swapped words of the first vector
    set (`zoo` list with `vote` first) give `Checksum`.
  - `the_three_keys_differ`: archive, roots, and ID differ from each other
    and from `R`, and the same `R` gives the same values.
- [ ] **Step 3:** run `cargo test -q -p im-core --lib backup::`; expect a
      compile error for the missing types.
- [ ] **Step 4:** write the types. 256 bits and the first byte of their
      SHA-256 make 264 bits, 11 for each word.
- [ ] **Step 5:** run the tests again; expect PASS. commit.

### Task 2: the file format

**Files:**

- Create: `crates/im-core/src/backup/file.rs`
- Modify: `crates/im-core/src/client/history_move.rs` (`TOO_LARGE`, `fit`,
  and `moves` become usable from `client/backup.rs`), `docs/storage.md`

**Interfaces:**

- Consumes: `BackupKeys`, `Secret32`.
- Produces:
  `Writer::new(out: impl Write, keys: &BackupKeys) -> Result<Writer>`,
  `Writer::part(&mut self, plain: &[u8]) -> Result<()>`,
  `Writer::finish(self) -> Result<W>`; `finish` writes an empty part with
  the `last` mark.
- Produces: `read_key_id(&mut impl Read) -> Result<[u8; 8], FileError>` and
  `Reader::new(input: impl Read, keys: &BackupKeys) -> Result<Reader, FileError>`;
  `Reader` is an iterator of `Result<Zeroizing<Vec<u8>>, FileError>`.
- Produces: `enum FileError { NotABackup, Newer, OtherKey, Damaged, Io }`.

- [ ] **Step 1:** write the failing tests: `a_file_reads_back` (0, 1, and 3
      parts), `a_changed_byte_is_damage` (each byte of a small file in
      turn; a change of the ID gives `OtherKey`, of the magic `NotABackup`,
      of the version to 2 `Newer`, else `Damaged`), `a_cut_file_is_damage`
      (each length), `parts_cannot_change_places`,
      `a_part_of_another_file_does_not_open`,
      `a_huge_length_allocates_nothing` (`u32::MAX` gives `Damaged`), and
      `data_after_the_end_is_damage`.
- [ ] **Step 2:** run `cargo test -q -p im-core --lib backup::file`; expect
      FAIL.
- [ ] **Step 3:** write the module. the first byte of each plain part is 0,
      or 1 for the last. the reader gives `Damaged` when the input ends
      before the last part.
- [ ] **Step 4:** run the tests again; expect PASS. describe the format in
      `docs/storage.md`. commit.

### Task 3: the content of an archive

**Files:**

- Create: `crates/im-core/src/client/backup.rs`
- Modify: `crates/im-core/src/client.rs`, `client/state.rs`
  (`has_foreign_records`)
- Test: `crates/im-evidence/tests/backup.rs` (new)

**Interfaces:**

- Consumes: `Writer`, `Reader`, `BackupKeys`.
- Produces:
  `enum ArchivePart { Manifest { made_at: u64, device: String, chats: u32 }, Chat(ArchivedChat), History { gid: Blob, saved: bool, entries: Vec<History> } }`
  and
  `ArchivedChat { gid: Blob, saved: bool, kind: GroupKind, label: String, title: String, own: MemberId, peer: Option<MemberId>, names, own_names, aliases: Vec<(MemberId, String)>, verified: bool, checked: Vec<(MemberId, u64)> }`,
  with no `deny_unknown_fields`.
- Produces: `Client::archive_job(&self) -> Result<ArchiveJob>`, which holds
  the shared state and the restored chats, and
  `ArchiveJob::write(self, out: impl Write) -> Result<()>`; the job is
  `Send`.
- Produces: vault records `restored/list` (`Vec<ArchivedChat>`) and
  `restored/CHAT/CHUNK` (`Vec<History>`).

- [ ] **Step 1:** write the failing tests in `backup.rs`, with the `Fixture` of
  `tests/common`:
  - `an_archive_holds_each_chat_and_its_names`: a direct chat, a group with
    an alias and an own name, and saved messages.
  - `an_archive_holds_no_secret`: open all parts, and look for the bytes of
    each root, token, record token, and server address of the state in raw,
    base64url, and hex form; none is there. a control search for a message
    text finds it.
  - `a_deleted_message_and_a_draft_stay_out`.
  - `many_large_groups_fit`: 20 groups of 300 members with names of 128
    bytes; no record is above 1 MiB, and the file reads back.
  - `an_archive_keeps_the_restored_chats`.
  - `a_quiet_sync_decodes_no_restored_chat`: `record_io` of `restored/`
    stays 0 in a sync pass.
- [ ] **Step 2:** run `cargo test -q -p im-evidence --test backup`; expect
      FAIL.
- [ ] **Step 3:** write the module. entries go through `fit` and `moves`,
      with `record_token` set to `None`. `has_foreign_records` does not
      count keys of `restored/` and `backup`.
- [ ] **Step 4:** run the tests, then
      `cargo test -q -p im-core --lib client::state client::history_move`;
      expect PASS. commit.

### Task 4: the key in the profile and the weekly file

**Files:**

- Modify: `crates/im-core/src/client/backup.rs`, `client/transfer.rs`,
  `client/devices.rs`, `crates/im-app/src/worker.rs`, `docs/protocol.md`,
  `docs/architecture.md`
- Create: `crates/im-app/src/backup.rs`
- Test: `crates/im-evidence/tests/backup.rs`, unit tests in
  `im-app/src/backup.rs`

**Interfaces:**

- Produces: vault record `backup`:
  `struct BackupState { keys: Option<BackupKeys>, folder: Option<PathBuf>, last_own: Option<u64>, last_any: Option<u64>, later_at: Option<u64>, reminded: bool, files: Vec<String> }`.
- Produces:
  `Client::set_recovery_key(&mut self, &RecoveryKey) -> Result<()>` (error
  `DeviceProblem::NotPrimary` on another device),
  `Client::backup_view(&self) -> BackupView`,
  `Client::archive_written(&mut self, at: u64, file: Option<String>) -> Result<()>`.
- Produces: self events
  `SelfApp::BackupKey { version, archive: Secret, id: Blob }`, accepted
  from the primary only, and `SelfApp::BackupMade { version, at: u64 }`,
  accepted from each other own device.
- Produces: in `im-app`:
  `write_archive(job: ArchiveJob, folder: &Path, keys: &BackupKeys, own_files: &[String], today: Date) -> Result<Vec<String>, BackupProblem>`
  and `enum BackupProblem { NoFolder, NoSpace, Failed }`; commands
  `Command::RecoveryKey(RecoveryKey)`, `BackupFolder(PathBuf)`,
  `BackupNow`, `BackupLater`; `Event::Backup(BackupView)`.
- `BackupView { key: bool, primary: Option<String>, folder: Option<PathBuf>, last: Option<u64>, problem: Option<BackupProblem>, offer: bool, remind: bool }`.

- [ ] **Step 1:** write the failing tests:
  - `each_own_device_gets_the_archive_key` and
    `the_roots_key_stays_on_the_primary`, also for a device linked after
    the key was made.
  - `only_the_primary_makes_the_key`, and
    `a_backup_key_of_another_device_is_ignored`.
  - `a_device_goes_on_after_the_primary_is_lost`: it writes an archive with
    the old key, removes the primary, and then makes a new key.
  - `an_archive_of_one_device_stops_the_reminder_of_the_other`.
  - `the_offer_comes_after_the_first_chat`,
    `later_reminds_one_time_after_a_week` (with a given time).
  - `a_failed_write_keeps_the_last_file`: a writer that fails after some
    bytes; the old file is there and no temporary file stays.
  - `two_files_stay_and_foreign_files_too`: three writes, plus a file of
    another key ID and a file with a similar name.
  - `a_missing_folder_is_not_made`.
  - `a_new_key_writes_a_new_archive_at_once`.
  - `a_sync_goes_on_while_an_archive_is_written`: a writer that blocks; a
    message still goes out.
- [ ] **Step 2:** run `cargo test -q -p im-evidence --test backup` and
      `cargo test -q -p im-app --lib backup::`; expect FAIL.
- [ ] **Step 3:** write the code. `give_backup_key` follows `give_tokens`
      in `client/devices.rs`, with a `backup_told` list. the worker checks
      the age at the start and one time each hour. a removal of an own
      device sets `offer` with the reason "a removed device knows the key".
- [ ] **Step 4:** run the tests, then
      `cargo test -q -p im-evidence --test devices --test devices_sync --test sync_cost`;
      expect PASS. commit.

### Task 5: the restore

**Files:**

- Modify: `crates/im-core/src/client/backup.rs`, `client/transfer.rs`,
  `client/saved.rs`, `client.rs`, `crates/im-app/src/worker.rs`, `state.rs`
- Test: `crates/im-evidence/tests/backup.rs`,
  `crates/im-app/tests/state.rs`

**Interfaces:**

- Produces:
  `restore(vault: &mut Vault, input: impl Read, key: &RecoveryKey) -> Result<usize, FileError>`
  in `client/backup.rs` (the number of chats), and
  `restored_views(vault: &Vault) -> Result<Vec<ChatView>>`.
- Produces: `ChatView.restored: bool`;
  `Client::remove_restored(&mut self, &ChatId) -> Result<()>`.
- Produces: `Command::Restore { file: PathBuf, key: RecoveryKey }`,
  `Event::Restored(Vec<ChatView>)`, `Event::RestoreFailed(&'static str)`,
  and `AppState.offline_chats: Vec<ChatView>` for `Phase::NeedsSetup`.
- Texts: `Not a tnom backup file`,
  `This backup is from a newer tnom. Update tnom first`,
  `These words are of another backup`,
  `The backup file is damaged or not complete`.

- [ ] **Step 1:** write the failing tests:
  - `a_restore_gives_the_history_with_no_server`: archive, new vault,
    restore, close, open again; texts, senders, names, and order are equal.
  - `a_cut_file_changes_nothing`: the vault has the same record keys after
    the failure.
  - `each_failure_has_its_text`: the four texts.
  - `the_setup_goes_on_after_a_restore`: a voucher and a chat code each
    open a client; the restored chats stay.
  - `a_restored_chat_sends_nothing`: send, delete, rename, and invite give
    an error and queue nothing.
  - `a_linked_chat_takes_its_restored_history`: a link to the living
    device; one chat, no double entry, the restored record is gone.
  - `restored_notes_move_into_the_saved_chat`.
  - `the_restored_history_shows_before_the_setup` in `state.rs`.
- [ ] **Step 2:** run `cargo test -q -p im-evidence --test backup` and
      `cargo test -q -p im-app --test state restored`; expect FAIL.
- [ ] **Step 3:** write the code. `restore` reads the file two times: first
      all parts as a check, then the write in one transaction; it refuses a
      file whose length or first header changed between them. the entries
      go into a ready chat through `merge` of `history_move.rs`.
- [ ] **Step 4:** run the tests, then
      `cargo test -q -p im-evidence --test history_move --test saved --test profile`;
      expect PASS. commit.

### Task 6: the terminal client

**Files:**

- Modify: `crates/im-app/src/commands.rs`, `onboard.rs`,
  `crates/im-tui/src/setup.rs`, `app.rs`, `view/`, `docs/usage.md`
- Test: `crates/im-tui/tests/screen.rs`, `crates/im-app/tests/commands.rs`

**Interfaces:**

- Consumes: the commands and events of tasks 4 and 5.
- Produces: `/backup` (the state), `/backup key`, `/backup folder PATH`,
  `/backup now`; at the first start the word `restore` at the server prompt
  opens the restore form.

- [ ] **Step 1:** write the failing tests:
      `the_words_show_one_time_and_need_a_check`,
      `a_wrong_check_word_does_not_set_the_key`,
      `backup_shows_the_age_and_the_folder`,
      `a_restored_chat_has_a_mark_and_no_composer`, and
      `the_words_are_secret_text` (`is_secret_text` is true for 24 valid
      words, so they do not go into a chat or the input history with no
      warning).
- [ ] **Step 2:** run `cargo test -q -p im-tui` and
      `cargo test -q -p im-app --test commands`; expect FAIL.
- [ ] **Step 3:** write the screens. `NO_BACKUP` becomes "Without a backup,
      a lost device is a lost profile. After your first chat you can make a
      recovery key." in all clients; change its tests with it.
- [ ] **Step 4:** run the tests again; expect PASS. commit.

### Task 7: the macOS client

**Files:**

- Create: `crates/im-gui/src/views/backup.rs`,
  `crates/im-gui/src/model/backup.rs`
- Modify: `views/devices.rs` (the Settings window), `views/onboarding.rs`,
  `views/sidebar.rs`, `views/feed.rs`, `docs/usage.md`

**Interfaces:**

- Consumes: the commands and events of tasks 4 and 5; `cx.prompt_for_paths`
  of GPUI for the folder and the file.
- Produces: a section "Backup" in Settings, a sheet with the words and the
  QR code, a check of three words, and "Restore from a backup" at the first
  start.

- [ ] **Step 1:** write the failing model and view tests:
      `the_backup_line_tells_the_state` (no key, no folder, age, problem),
      `the_word_sheet_is_empty_after_it_closes`,
      `the_offer_shows_one_time_after_the_first_chat`,
      `a_restored_chat_has_no_composer`,
      `a_restore_with_no_server_opens_the_chats`.
- [ ] **Step 2:** run `cargo test -q -p im-gui --lib backup`; expect FAIL.
- [ ] **Step 3:** write the views. the words have no copy button; the
      clipboard history of a Mac can sync to other devices.
- [ ] **Step 4:** run `cargo test -q -p im-gui --lib`; expect PASS. look at
      the screens with `tools/gui-stand`. build `tnom-gui`. commit.

### Task 8: the iPhone client

**Files:**

- Create: `apps/ios/native/Backup.h`, `Backup.m`
- Modify: `apps/ios/native/Settings.m`, `Bridge.h`, `apps/ios/project.yml`
  when the file list needs it,
  `crates/im-gui/src/views/root/participant.rs` or the settings bridge,
  `apps/ios/AGENTS.md`, `docs/ios.md`

**Interfaces:**

- Consumes: `BackupView` and the commands of tasks 4 and 5.
- Produces: the page "Backup" in Settings, the share sheet with a file in
  the temporary directory, and a document picker for the restore.

- [ ] **Step 1:** write the failing Rust tests of the bridge:
      `the_backup_page_has_no_words_after_the_check` and
      `a_cancelled_share_does_not_count_as_a_backup`.
- [ ] **Step 2:** run them; expect FAIL.
- [ ] **Step 3:** write the pages. `archive_written` is called only when
      the share sheet reports `completed`. the temporary file goes in each
      case. the page with the words hides in the app switcher through
      `ScreenMask`.
- [ ] **Step 4:** run the tests and `bash apps/ios/build.sh device`; expect
      PASS and `BUILD SUCCEEDED`. commit.

### Task 9: the documents and the final check

**Files:**

- Modify: `ABOUT.md`, `README.md`, `docs/threat-model.md`,
  `docs/features.md`, `docs/model.md`, `docs/release.md` (scenario 13 and a
  new scenario), `docs/backlog.md`, `AGENTS.md` (table),
  `docs/superpowers/README.md`
- Modify: `crates/im-evidence/tests/samples.rs`: a stored sample file of
  version 1 with test words, so that each later client reads it

- [ ] **Step 1:** write the failing test
      `the_sample_archive_of_version_1_reads`, then add the sample.
- [ ] **Step 2:** write the documents: that an iCloud or Finder backup of a
      phone holds no tnom profile, what a backup gives, what it does not
      give yet (the return into the chats), and each limit of the spec.
- [ ] **Step 3:** run the full workspace, Clippy, rustfmt, and
      `scripts/check-md.sh`.
- [ ] **Step 4:** owner check: make a key on the primary, an archive on the
      Mac, a restore into a new profile with the network off, and the same
      file on the iPhone.

## links and references

- [main design of the backup](../specs/2026-12-25-profile-backup-design.md)
- [testing](../../../TESTING.md)
