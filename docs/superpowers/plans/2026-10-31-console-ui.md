# console user interface implementation plan

> for agentic workers: use superpowers:subagent-driven-development or
> superpowers:executing-plans for these tasks. use checkbox steps to track
> implementation and verification.

**goal:** replace the ncurses client with a ratatui slash-command client
on a shared application layer, and give `im` and `imd` conventional Unix
options and safe debug modes.

**architecture:** the new `im-app` crate owns actions, commands, state, and
the worker, with no terminal types. `im-tui` only maps terminal events to
actions and draws state. the new `im-cli` crate holds what only executables
need: common options, log setup, exit codes, and password input.

**tech stack:** Rust, ratatui, crossterm, clap, clap_complete, clap_mangen,
tracing, tracing-subscriber, signal-hook, Python with pyte for PTY proofs.

**spec:** `docs/superpowers/specs/2026-10-31-console-ui-design.md`

## global constraints

- source and Markdown lines have at most 75 characters.
- a comment block has at most three lines. a comment directly before a
  function can have up to ten.
- user interface text and documents use English with simple wording.
- Markdown phrases start with small letters. the last section is
  "links and references". run `markdownlint` on changed documents.
- commit messages follow `AGENTS.md`: one summary line, a short text, and
  a bullet list with the reason for each change. lines have at most 75
  characters.
- all checks pass at the end of each task:
  `cargo fmt --all --check`,
  `cargo clippy --locked --workspace --all-targets -- -D warnings`, and
  `cargo test --locked --workspace`.
  use `TERM=xterm` until task 9 removes ncurses.
- no user data leaves the vault. no cache, history, or scratch file.
- user-visible product names and environment names come from
  `im_core::brand`. never write them as literals in new code.
- do not change `im1:`, `IMKEY001`, `IMINV001`, or
  `im-peer-verification-v1`.
- no secret or user data in logs: see the spec, "logs and debug".
- `State` in `client/state.rs` uses `deny_unknown_fields`. each new stored
  field needs `#[serde(default)]`, so that existing profiles open.

## review focus

each line has a test in the named task.

1. text in the composer that starts with `/` can be a secret, such as
   `/join im1:...`. it must never be stored as a draft (task 5).
2. a paste with line breaks that starts with `/` must not run as a
   command. Enter sends it as text (task 4).
3. SIGTERM, SIGHUP, or a panic must restore the terminal and keep the last
   draft: normal screen, no bracketed paste, no kitty mode (task 9).
4. a very large paste above 32768 bytes must stay responsive, stay
   editable, and be refused at send with a visible reason (task 7).
5. `/rename` input with control or direction characters, duplicate names,
   and a very long name must not break the top line or make `/open`
   select the wrong chat. an ambiguous name selects nothing (tasks 2, 4).

---

### task 1: product name and profile paths

**files:**

- create: `crates/im-core/src/brand.rs`, `crates/im-core/src/paths.rs`
- modify: `crates/im-core/src/lib.rs`
- test: `crates/im-core/tests/paths.rs`

**interfaces:**

- produces, in `im_core::brand`: `NAME = "im"`, `SERVER_NAME = "imd"`,
  `DISPLAY_NAME = "im"`, `PROFILE_ENV = "IM_PROFILE"`,
  `LOG_ENV = "IM_LOG"`, `SERVER_PROFILE_ENV = "IMD_PROFILE"`,
  `SERVER_LOG_ENV = "IMD_LOG"`, `LISTEN_ENV = "IMD_LISTEN"`,
  `DEFAULT_LISTEN = "127.0.0.1:7443"`.
- produces, in `im_core::paths`:
  `struct Env { xdg_data_home, home, state_directory: Option<OsString> }`,
  `Env::current() -> Env`,
  `client_profile(arg: Option<&OsStr>, env: &Env)
  -> Result<PathBuf, MissingHome>`,
  `server_profile(arg: Option<&OsStr>, env: &Env)
  -> Result<PathBuf, MissingHome>`,
  `ensure_parent(path: &Path) -> io::Result<()>`.

- [ ] **step 1: write the failing tests in `tests/paths.rs`**

  use a table with `Env` values, so that tests do not change the process
  environment:

  | call | env | expected |
  | --- | --- | --- |
  | client, none | xdg `/x`, home `/h` | `/x/im/default` |
  | client, none | xdg `rel`, home `/h` | `/h/.local/share/im/default` |
  | client, none | home `/h` | `/h/.local/share/im/default` |
  | client, `work` | home `/h` | `/h/.local/share/im/work` |
  | client, `./a/b` | none | `./a/b` |
  | client, none | none | `MissingHome` |
  | server, none | state `/s`, home `/h` | `/s/profile` |
  | server, none | home `/h` | `/h/.local/share/imd/default` |

  add `ensure_parent_creates_private_directories`: new parents have mode
  0700, and an existing parent keeps its mode.

- [ ] **step 2: run and see the failure**

  run: `TERM=xterm cargo test --locked -p im-core --test paths`.
  expected: compile failure, because the modules do not exist.

- [ ] **step 3: implement `brand.rs` and `paths.rs`**

  a value with `/` is a path. an empty value is the same as no value.
  build directory names from `brand::NAME` and `brand::SERVER_NAME`.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

  `git commit -m "feat: add product name module and profile paths"`, with
  the body that `AGENTS.md` requires.

### task 2: time, chat names, and read markers in `im-core`

**files:**

- modify: `crates/im-core/src/client.rs:111-128,469-510`,
  `crates/im-core/src/client/state.rs:62-78`
- test: `crates/im-core/tests/foundation.rs` or a new
  `crates/im-core/tests/chat_view.rs`

**interfaces:**

- produces: `MessageView.timestamp: u64`, `ChatView.unread: usize`,
  `ChatView.first_unread: Option<usize>` (message index),
  `Client::rename(&mut self, id: ChatId, name: &str) -> Result<()>`,
  `Client::mark_read(&mut self, id: ChatId) -> Result<()>`,
  `pub const MAX_LABEL: usize = 64` (bytes).
- stored: `Chat.label: Option<String>` and `Chat.read_count: Option<u64>`,
  both with `#[serde(default)]`.

- [ ] **step 1: write the failing tests**

  - `snapshot_exposes_message_time`
  - `rename_changes_label_and_survives_reopen`
  - `rename_refuses_empty_too_long_and_control_text`: empty, 65 bytes,
    `"a\nb"`, `"a\u{202e}b"`, and `"\u{1b}[31m"` give an error, and the
    label does not change.
  - `incoming_messages_are_unread_until_marked`: `unread` is 2 and
    `first_unread` is the first index. after `mark_read`, `unread` is 0 and
    `first_unread` is `None`. the result survives a reopen.
  - `outgoing_messages_do_not_count_as_unread`
  - `old_profile_messages_count_as_read`: write state with no `read_count`
    and open it. `unread` is 0, and a later message gives 1.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

  `snapshot` uses `chat.label`, or the current `peer XXXXXXXX` value when
  it has none. refuse each character where `char::is_control` is true, and
  the Unicode direction and paragraph controls that `clean_text` removes.
  `Client::open` sets each `read_count` that is `None` to the current
  message count and saves in one transaction. new chats start with
  `Some(0)`. only incoming messages at or after index `read_count` count.
  rename and read state use `vault.transaction`, as `set_draft` does.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 3: create `im-app` and move the worker

**files:**

- create: `crates/im-app/Cargo.toml`, `crates/im-app/src/lib.rs`
- move: `crates/im-tui/src/worker.rs` to `crates/im-app/src/worker.rs`
- move: `clean_text` from `crates/im-tui/src/lib.rs` to
  `crates/im-app/src/text.rs`
- modify: `Cargo.toml`, `crates/im-tui/Cargo.toml`,
  `crates/im-tui/src/ui.rs`, `crates/im-tui/src/setup.rs`,
  `crates/im-tui/tests/view.rs`

**interfaces:**

- produces: `im_app::worker::{Command, Event, SetupInput, spawn}` with the
  current meaning, plus `Command::Rename(ChatId, String)`,
  `Command::MarkRead(ChatId)`, and `Event::Renamed(Snapshot)`.
  `MarkRead` sends no event when nothing changed.
- produces: `im_app::text::clean_text(&str) -> String`.

- [ ] **step 1: move the code with its unit tests**

  the old ncurses interface continues to use the moved worker. this proves
  the move before the interface changes. do not change behavior.

- [ ] **step 2: add worker tests for `Rename` and `MarkRead`**

  use the existing test helpers. `apply` with `Rename` returns
  `Event::Renamed` with the new label. `MarkRead` makes `unread` 0.

- [ ] **step 3: run the workspace tests and the terminal proof**

  run: `TERM=xterm cargo test --locked --workspace`.
  run: `TERM=xterm cargo build --locked --workspace`, then
  `.cache/pty-venv/bin/python scripts/prove_first_chat.py --probe-burst`.
  expected: all tests pass, and the proof ends with
  `PASS first_chat_complete`.

- [ ] **step 4: commit**

### task 4: actions and the command registry

**files:**

- create: `crates/im-app/src/action.rs`, `crates/im-app/src/commands.rs`
- test: `crates/im-app/tests/commands.rs`

**interfaces:**

- produces:

  ```rust
  pub enum Action {
      Help(Option<String>), ShowChats, Open(String), SelectChat(ChatId),
      Invite, Join(Zeroizing<String>), ShowVerify, ConfirmVerify,
      Rename(String), Search(String), SearchNext, SearchPrevious,
      ClosePanel, Status, Debug, Quit, Send(Zeroizing<String>),
      EditDraft(Zeroizing<String>), MarkRead,
      Unlock { password: Zeroizing<String>, setup: Option<SetupInput> },
      Setup(SetupInput),
  }
  pub enum Availability { Always, InChat, WithDebug }
  pub struct CommandSpec {
      pub name: &'static str, pub args: &'static str,
      pub summary: &'static str, pub availability: Availability,
  }
  pub const REGISTRY: &[CommandSpec];
  pub enum Parsed {
      Empty, Text(Zeroizing<String>), Run(Action),
      Unknown(String), Usage(&'static CommandSpec),
  }
  pub fn parse(input: &str) -> Parsed;
  pub fn suggestions(input: &str, in_chat: bool, debug: bool)
      -> Vec<&'static CommandSpec>;
  ```

  `/open` keeps the name as text. task 5 resolves it. the registry has the
  eleven commands of the spec table, in that order.

- [ ] **step 1: write the failing tests**

  - `text_is_sent_as_text`, and `empty_and_space_only_text_is_empty`
  - `double_slash_sends_one_slash`: `//x` gives `Text("/x")`.
  - `unknown_command_is_not_text`: `/foo bar` gives `Unknown("foo")`.
  - `multi_line_slash_text_is_text`: `"/quit\nnow"` gives `Text`.
    a trailing line break does not change this rule.
  - `join_keeps_the_code_in_a_secret_buffer`
  - `missing_argument_gives_usage`: `/rename`, `/open`, `/join`, `/search`.
  - `help_takes_an_optional_argument`
  - `every_registry_entry_parses_to_an_action`: each `name`, with `x` when
    `args` is not empty, gives `Run`.
  - `every_registry_entry_is_in_help_output` with `help_lines()`.
  - `suggestions_match_prefix_and_availability`: `/re` gives `rename`;
    `/verify` is absent with no open chat; `/debug` needs `debug`.
  - `rename_keeps_inner_spaces`: `/rename Bob Smith` gives `Bob Smith`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement `action.rs` and `commands.rs`**

  add `pub fn help_lines() -> Vec<String>` to build help from `REGISTRY`.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 5: application state and search

**files:**

- create: `crates/im-app/src/state.rs`, `crates/im-app/src/search.rs`
- test: `crates/im-app/tests/state.rs`

**interfaces:**

- produces:

  ```rust
  pub enum Phase { Locked { first: bool }, NeedsSetup, Open, Stopped }
  pub enum Panel {
      None, Help(Vec<String>), Chats { filter: String },
      Invitation(Zeroizing<String>), Verify, Status, Debug,
  }
  pub struct Notice { pub text: String, pub error: bool }
  pub struct Matches { pub query: String, pub hits: Vec<Hit>,
      pub current: usize }
  pub struct Hit { pub message: usize, pub start: usize }
  pub struct DebugStats { pub queue: usize, pub last_sync_ms: Option<u64>,
      pub errors: VecDeque<&'static str> }
  pub struct AppState { pub phase: Phase, pub panel: Panel,
      pub snapshot: Snapshot, pub active: Option<ChatId>,
      pub online: bool, pub profile: String, pub server: Option<String>,
      pub notice: Option<Notice>, pub search: Option<Matches>,
      pub debug: Option<DebugStats>, pub at_bottom: bool }
  impl AppState {
      pub fn new(first: bool, profile: String, debug: bool) -> Self;
      pub fn dispatch(&mut self, action: Action) -> Vec<Command>;
      pub fn apply(&mut self, event: Event);
      pub fn other_unread(&self) -> Unread;
      pub fn composer_seed(&self) -> Option<&str>;
  }
  pub enum Unread { None, One { label: String, count: usize },
      Many { count: usize } }
  pub fn find(messages: &[MessageView], query: &str) -> Vec<Hit>;
  ```

  `dispatch` returns worker commands and does no input or output, so that
  a test can check each transition. `composer_seed` gives the stored draft
  when the active chat changes.

- [ ] **step 1: write the failing tests**

  - `send_is_refused_for_a_changed_key_and_keeps_the_draft`
  - `send_over_32768_bytes_gives_an_error_notice_and_no_command`
  - `verify_uses_the_code_that_was_displayed`
  - `edit_draft_with_slash_text_is_not_stored`: `EditDraft("/join im1:x")`
    gives no `Command::Draft` with that text. a chat with stored draft
    `"a"` gets `Command::Draft("")`.
  - `edit_draft_with_plain_text_is_stored_with_coalescing`
  - `quit_flushes_the_last_draft_before_command_quit`
  - `open_selects_an_exact_name_then_a_unique_prefix`
  - `open_with_an_ambiguous_name_selects_nothing_and_gives_a_notice`
  - `other_unread_shows_one_chat_or_a_total`: the active chat does not
    count.
  - `mark_read_is_sent_only_when_active_at_bottom_with_unread`
  - `invitation_panel_keeps_the_code_until_closed`
  - `unknown_or_unavailable_action_gives_a_notice_and_keeps_state`
  - `search_is_case_insensitive_for_unicode`: `ПРИВЕТ` finds `привет`.
  - `search_next_and_previous_wrap_around`
  - `no_chat_action_needs_an_active_chat_error`: `Rename` with no chat
    gives a notice.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement `state.rs` and `search.rs`**

  move the draft coalescing, the pending queue limits, and the closing
  order from `ui.rs:133-290`. search compares `char::to_lowercase` output.
  search holds only offsets in memory.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 6: message view and screen frame

**files:**

- create: `crates/im-tui/src/view/mod.rs`, `view/frame.rs`, `view/feed.rs`
- modify: `crates/im-tui/Cargo.toml`, add `ratatui` and `crossterm`
- modify: `crates/im-tui/src/lib.rs`, keep `wrap_text`, `cell_width`,
  `verification_visible`
- test: `crates/im-tui/tests/screen.rs`

**interfaces:**

- consumes: `AppState`, `Unread`, `Matches` from task 5.
- produces:

  ```rust
  pub struct Style { pub color: bool }
  pub struct Feed { pub scroll: usize, pub at_bottom: bool }
  pub fn draw(frame: &mut Frame, state: &AppState, feed: &mut Feed,
      composer: &Composer, style: Style);
  pub fn feed_height(message: &MessageView, width: u16) -> u16;
  ```

  `Composer` comes from task 7. this task uses a one-line stand-in struct
  with the same name, which task 7 replaces.

- [ ] **step 1: write the failing tests with `TestBackend`**

  the helper `screen(width, height, &state) -> Vec<String>` returns lines
  as text. the tests run at widths 40, 80, and 120:

  - `top_line_shows_label_verification_and_other_unread`
  - `messages_show_time_sender_text_and_delivery`: queued `·`, accepted
    `✓`, received `✓✓`.
  - `new_line_marks_the_first_unread_message`
  - `delivery_problem_is_below_its_message`
  - `changed_key_shows_a_warning_line`
  - `bottom_line_shows_state_profile_and_hints`
  - `wide_text_never_crosses_the_width`: Cyrillic, CJK, and emoji.
  - `new_messages_do_not_move_a_scrolled_view`
  - `small_window_asks_for_more_space`: 39×10 and 40×9.
  - `every_size_from_1x1_to_130x50_does_not_panic`
  - `no_chats_names_invite_and_join`
  - `no_color_uses_no_color_styles`: `Style { color: false }`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement `view`**

  compute height per message with `feed_height`. render time with the
  local time zone, in `HH:MM`. show messages from another day with
  `YYYY-MM-DD HH:MM`. use `libc::localtime_r`, because `libc` is already a
  dependency. draw text after `clean_text`.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 7: multi-line composer

**files:**

- create: `crates/im-tui/src/composer.rs`
- modify: `crates/im-tui/src/view/mod.rs`
- test: unit tests in `composer.rs`

**interfaces:**

- produces:

  ```rust
  pub struct Composer { /* zeroized text, byte cursor */ }
  impl Composer {
      pub fn text(&self) -> &str;
      pub fn set(&mut self, text: &str);
      pub fn clear(&mut self);
      pub fn insert_char(&mut self, c: char);
      pub fn insert_paste(&mut self, text: &str);
      pub fn newline(&mut self);
      pub fn backspace(&mut self);
      pub fn delete_word(&mut self);       // Ctrl-W
      pub fn delete_to_start(&mut self);   // Ctrl-U
      pub fn home(&mut self);              // Ctrl-A
      pub fn end(&mut self);               // Ctrl-E
      pub fn left(&mut self);
      pub fn right(&mut self);
      pub fn up(&mut self, width: u16);
      pub fn down(&mut self, width: u16);
      pub fn is_command_text(&self) -> bool;
      pub fn lines(&self, width: u16) -> Vec<String>;
      pub fn cursor(&self, width: u16) -> (u16, u16);
      pub fn height(&self, width: u16, max: u16) -> u16;
  }
  ```

  `insert_paste` is the one entry point for all pasted content.

- [ ] **step 1: write the failing tests**

  - `paste_keeps_line_breaks_and_normalizes_crlf`
  - `paste_removes_escape_and_control_characters`: `\u{1b}[31m` and
    `\u{7}` do not stay. tabs become spaces.
  - `backspace_and_word_delete_keep_utf8_valid`: Cyrillic, CJK, emoji.
  - `up_and_down_keep_the_column_on_wrapped_lines`
  - `cursor_is_inside_the_field_for_each_position`
  - `height_grows_to_one_third_of_the_screen`
  - `is_command_text_needs_one_line_and_a_slash`
  - `one_mebibyte_paste_stays_responsive`: paste, one key, and `lines`
    finish in under 100 ms in a release build. in a debug build, assert
    only that the text is complete.
  - `over_limit_text_is_kept_for_editing`

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement `composer.rs` and draw it in `view`**

  show `N/32768` when the text is above 30000 bytes. draw it as an error
  above 32768. keep the cursor as a byte offset on a char boundary, and
  keep the text in `Zeroizing<String>`.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 8: overlays, forms, and suggestions

**files:**

- create: `crates/im-tui/src/view/panels.rs`,
  `crates/im-tui/src/view/forms.rs`
- modify: `crates/im-tui/src/setup.rs`: keep validation, remove screen use
- test: `crates/im-tui/tests/screen.rs`

**interfaces:**

- consumes: `Panel`, `suggestions`, `help_lines`.
- produces: `pub struct Form { pub wizard: Wizard, pub input: Composer }`,
  `pub fn osc52(text: &str) -> String`, and
  `pub struct ChatPicker { pub selected: usize }`.

- [ ] **step 1: write the failing tests**

  - `form_masks_secret_fields`: the test password is not on the screen.
  - `suggestions_show_below_the_composer_for_slash_text`
  - `chat_picker_filters_by_name_and_shows_unread`
  - `help_panel_lists_each_registry_entry`
  - `invitation_panel_shows_the_complete_code_when_scrolled`
  - `small_terminal_cannot_confirm_a_hidden_verification_code`: this keeps
    the rule of `verification_visible`.
  - `status_panel_shows_profile_server_state_and_version`
  - `debug_panel_needs_debug_and_shows_stats`
  - `osc52_encodes_base64_and_has_no_raw_code`

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement `panels.rs` and `forms.rs`**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 9: event loop and removal of ncurses

**files:**

- create: `crates/im-tui/src/keys.rs`, `crates/im-tui/src/terminal.rs`,
  `crates/im-tui/src/app.rs`
- delete: `crates/im-tui/src/ui.rs`
- modify: `crates/im-tui/src/main.rs`, `crates/im-tui/Cargo.toml`,
  `tests/linux/Dockerfile`, `Cargo.lock`
- test: `crates/im-tui/tests/keys.rs`, `crates/im-tui/tests/terminal.rs`

**interfaces:**

- produces:

  ```rust
  pub enum UiEvent { Action(Action), Local(LocalEdit), None }
  pub fn map_key(key: KeyEvent, context: &KeyContext) -> UiEvent;
  pub fn run(profile: PathBuf, options: RunOptions) -> Result<()>;
  pub struct RunOptions { pub debug: bool, pub color: bool,
      pub password: Option<Zeroizing<String>> }
  pub struct TerminalGuard;
  pub fn restore_terminal();
  pub struct KeyContext { pub panel_open: bool, pub search_open: bool,
      pub composer_empty: bool, pub form_open: bool }
  pub enum LocalEdit { Composer(ComposerEdit), Scroll(i32),
      PickerMove(i32), PickerFilter(char), CopyInvitation, SubmitForm,
      SubmitComposer }
  ```

  `ComposerEdit` has one variant for each edit method of `Composer`.
  `SubmitComposer` makes `app.rs` call `commands::parse` on the text and
  dispatch the result. `LogGuard` in task 10 keeps the log writer open
  until the process exits.

- [ ] **step 1: write the failing tests**

  in `keys.rs`, use a table with the spec key table. it includes:
  Enter sends; Shift-Enter, Alt-Enter, and Ctrl-J add a line; Page keys
  scroll; Ctrl-K opens chats; Ctrl-F starts search; Esc closes a panel;
  Ctrl-C clears a composer with text and quits with an empty composer. in
  search, Enter and Down go to the next match and Up goes to the previous
  match. in the invitation panel, `y` copies, and no other key copies.

  in `terminal.rs`, run the real binary in a PTY through a small helper
  with `libc::forkpty`:

  - `sigterm_restores_the_terminal_and_keeps_the_draft`
  - `sighup_restores_the_terminal_and_keeps_the_draft`
  - `panic_restores_the_terminal`: a test-only environment value that is
    compiled only with `cfg(debug_assertions)` makes the client panic.

  each test checks that the output ends with the exits for alternate
  screen, bracketed paste, and the kitty keyboard mode.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement `keys.rs`, `terminal.rs`, and `app.rs`**

  `TerminalGuard` enables raw mode, the alternate screen, bracketed paste,
  and the kitty keyboard flags where
  `supports_keyboard_enhancement()` is true. it does not enable mouse
  capture. the loop polls crossterm for 40 ms, applies worker events, and
  calls `dispatch`. `Event::Paste` goes only to `insert_paste`. a pasted
  command never runs until Enter. use `signal-hook` to set a flag for
  SIGTERM and SIGHUP, then use the normal closing order.

- [ ] **step 4: remove ncurses**

  delete `ui.rs` and the `ncurses` dependency, and remove `libncurses-dev`
  from the Dockerfile. run `cargo tree -p im-tui | rg -c ncurses`.
  expected: no match. the old PTY proof stops working here. task 13
  replaces it.

- [ ] **step 5: run the workspace tests, without `TERM=xterm`**

- [ ] **step 6: run the client by hand against a local server**

  use the `run` skill or tmux, and check first start, invitation, send,
  and exit. report what you saw.

- [ ] **step 7: commit**

### task 10: `im-cli`, executable names, and client options

**files:**

- create: `crates/im-cli/Cargo.toml`, `crates/im-cli/src/lib.rs`,
  `src/args.rs`, `src/logging.rs`, `src/exit.rs`, `src/password.rs`
- modify: `crates/im-tui/Cargo.toml` (`[[bin]] name = "im"`),
  `crates/im-tui/src/main.rs`, `crates/im-tui/tests/cli.rs`
- create: `crates/im-core/src/logging.rs`
- test: `crates/im-cli/tests/*.rs`, `crates/im-tui/tests/cli.rs`

**interfaces:**

- produces, in `im_cli`:

  ```rust
  #[derive(clap::Args)]
  pub struct CommonArgs { pub verbose: u8, pub quiet: bool,
      pub log_file: Option<PathBuf>, pub log_format: LogFormat,
      pub color: ColorChoice, pub password_fd: Option<i32>,
      pub completions: Option<clap_complete::Shell>, pub man: bool }
  pub enum Exit { Ok = 0, Usage = 64, Unavailable = 69, Internal = 70,
      NoPermission = 77, Config = 78 }
  pub fn init_logs(common: &CommonArgs, filter_env: &str,
      stderr_allowed: bool) -> Result<LogGuard, Exit>;
  pub fn read_password_fd(fd: i32) -> Result<Zeroizing<String>, Exit>;
  pub fn color_enabled(choice: ColorChoice, is_tty: bool) -> bool;
  ```

- produces: `im_core::logging::id_hash(bytes: &[u8]) -> String`, with a
  random per-process key.

- [ ] **step 1: write the failing tests**

  - `help_shows_the_resolved_default_profile`
  - `version_shows_version_and_commit`
  - `bin_name_is_equal_to_brand`: `env!("CARGO_BIN_NAME")` is equal to
    `brand::NAME`.
  - `unknown_option_exits_64_and_does_not_echo_the_value`
  - `password_arguments_are_rejected`: keep the current test.
  - `verbose_without_log_file_on_a_terminal_exits_64`
  - `missing_home_exits_78_and_names_the_value`
  - `password_fd_reads_a_line_and_stops_at_end_of_file`
  - `password_fd_with_a_bad_descriptor_exits_64`
  - `log_file_has_mode_0600`
  - `im_log_cannot_enable_dependency_modules`
  - `no_color_env_disables_color`
  - `id_hash_differs_between_processes`
  - `completions_and_man_print_the_brand_name`

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement `im-cli` and the new `main.rs`**

  use `tracing_subscriber::fmt` with `EnvFilter`. drop each directive whose
  target does not start with `im_`. do not add `tracing-log`. take the
  commit value from a `build.rs` that reads `git rev-parse --short HEAD`
  and accepts a failure. use the `--long-version` of clap for the commit.
  call `ensure_parent` before the first vault creation. `main` still calls
  `harden_process` before any secret input.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 11: `imd` options and signals

**files:**

- modify: `crates/im-server/Cargo.toml` (`[[bin]] name = "imd"`),
  `crates/im-server/src/main.rs:24-130,171-250`,
  `crates/im-server/tests/server_process.rs`

**interfaces:**

- consumes: `CommonArgs`, `Exit`, `init_logs`, `read_password_fd`,
  `paths::server_profile`, `brand`.
- produces: options `-p`, `-l`, `--setup`, `--check`, and `--print-pin`.

- [ ] **step 1: write the failing tests**

  - `starts_with_defaults_and_listens_on_loopback`: run with `HOME` set to
    a temporary directory and `--setup`. stdout shows
    `Listening: 127.0.0.1:` with the default port, or the test uses `-l`
    when the default port is busy.
  - `imd_listen_env_is_used`
  - `check_validates_and_exits_0_without_a_listener`
  - `check_with_a_missing_profile_exits_78`
  - `print_pin_is_equal_to_the_listening_pin`
  - `sigterm_stops_with_exit_0`
  - `sighup_opens_the_log_file_again`: rename the log and send SIGHUP. new
    lines go to a new file at the old path.
  - `sigusr1_writes_counters_to_the_log`
  - `password_arguments_are_rejected`: keep the current test.
  - `wrong_password_exits_77`

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement options and signals**

  use `signal-hook` flags, checked in the accept loop with a non-blocking
  listener and a sleep of at most 100 ms. keep the `/dev/tty` output for
  the enrollment value. with `--password-fd`, do not prompt. `--setup` is
  the only path that creates a profile, as it is now.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 12: logs in the code and `--check-terminal`

**files:**

- modify: `crates/im-app/src/worker.rs`, `crates/im-net/src/mailbox.rs`,
  `crates/im-server/src/lib.rs`, `crates/im-tui/src/app.rs`,
  `crates/im-tui/src/main.rs`
- test: `crates/im-tui/tests/cli.rs`, `crates/im-app/tests/state.rs`

**interfaces:**

- produces: `Event::Stats(DebugStats)` from the worker, only when debug is
  active, and `--debug` and `--check-terminal` on `im`.

- [ ] **step 1: write the failing tests**

  - `check_terminal_reports_keyboard_color_and_size_and_exits_0`: the
    report contains the names `kitty-keyboard`, `color`, `size`, and
    `bracketed-paste`.
  - `check_terminal_without_a_terminal_exits_69`
  - `debug_command_is_refused_without_debug`
  - `stats_update_the_debug_panel`

- [ ] **step 2: run and see the failure**

- [ ] **step 3: add log events and options**

  log at `info` for start, unlock result, connection state, and stop. log
  at `debug` for operation type, frame size, duration, and error code. log
  at `trace` for key kind and draw duration. write identifiers only with
  `id_hash`. do not derive or use `Debug` on a type with user text in a log
  field.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 13: real terminal proof and scans

**files:**

- modify: `scripts/prove_first_chat.py`, `scripts/requirements-pty.txt`
  (only if a package must change), `tests/linux/Dockerfile`

**interfaces:**

- consumes: the executables `im` and `imd`, and the interface of the spec.
- keeps: the options `--bin-dir`, `--work-root`, `--scan-dir`,
  `--probe-burst`, and `--projection-self-test`, and the final line
  `PASS first_chat_complete`.

- [ ] **step 1: replace the old key flow with slash commands**

  replace `i` with `/invite`, `n` with `/join`, Ctrl-V with `/verify`, and
  list selection with Ctrl-K. rename `ncurses_setup` and `ncurses_input`.
  keep each current scenario: complete 32768-byte raw and paced messages,
  verification, restart, and recovery.

- [ ] **step 2: add the new named checks**

  `default_profile_start` (`HOME` is a work directory and there is no
  `-p`), `paste_multi_line`, `slash_paste_not_run`,
  `unknown_command_not_sent`, `chat_picker`, `search_moves_between_hits`,
  `window_resize`, `rename_survives_restart`, `unread_survives_restart`,
  `no_scrollback_after_exit`, and `imd_default_listen`.

- [ ] **step 3: add the two scans**

  run the complete scenario with `-vvv --log-file` on both clients and on
  the server. use known values for messages, a draft, chat names, the
  address, the password, the invitation, and tokens.

  - `log_has_no_user_data`: the log files have none of these values.
    exception: `imd` can log its own listen address.
  - `disk_has_no_user_data`: the raw bytes of all files in both data
    directories have none of these values, during the run and after exit.
    the profile directory names are not file content, so they do not count.

- [ ] **step 4: run on macOS**

  run: `cargo build --locked --workspace`, then
  `.cache/pty-venv/bin/python scripts/prove_first_chat.py --probe-burst`.
  expected: the final line is `PASS first_chat_complete`.

- [ ] **step 5: run in the Linux container**

  use the build and run commands that `docs/evidence/03-first-chat.md`
  records, with the changed Dockerfile. expected: the same final line.

- [ ] **step 6: commit**

### task 14: documents and evidence

**files:**

- create: `docs/adr/0003-terminal-library.md`,
  `docs/evidence/04-console-ui.md`
- modify: `PROJECT.md` (items 9 and 10), `README.md`,
  `docs/threat-model.md`, `docs/storage.md`, `AGENTS.md` (the map),
  `docs/handoff.md` (one line that points to the README status)

- [ ] **step 1: write the documents**

  - the ADR records: the context, the change from ncurses to ratatui and
    crossterm, and the costs.
  - `PROJECT.md` item 9 names the terminal client with no library. item 10
    says that a chat list opens with Ctrl-K and `/chats`.
  - the README gets new build commands with no `TERM`, new executables,
    default profile paths, a warning about personal names in `-p`, the
    command and key tables, options, logs, and exit codes.
  - the threat model records: the visible profile directory name, the
    readable log file, and the OSC 52 copy.
  - the evidence file records the test counts and the final proof lines for
    both platforms, from real output.

- [ ] **step 2: check**

  run: `markdownlint` on each changed document, except that `AGENTS.md`
  uses `--disable MD025`. also run the 75-character check and the complete
  workspace checks. expected: no output from the linters, and all tests
  pass.

- [ ] **step 3: commit**

## next cycle: groups

the owner asked for this on 2026-11-01. it is not part of this plan. it
changes the protocol and an accepted decision, so it needs its own design
and approval before implementation.

### owner requirements

- a command creates a new group.
- other members join a group by invitation. this must not affect other
  private groups.
- a member can leave a group.
- a member with the right can give group management rights to others.
- the identity of a member changes from group to group, so that nobody can
  recognize a member outside a group, such as in another group.

### what the design must decide

- `PROJECT.md` items 13 and 14 have one stable identity and one incoming
  queue for each client. a separate identity for each group replaces item
  13. it needs an ADR, and existing direct chats need a rule.
- one incoming queue for each client links groups at the server.
  unlinkable identities need a separate queue and separate credentials for
  each group. a shared endpoint and timing can still link a client, so the
  design must state the limit that it accepts.
- identity verification and the compared code become values for each
  group. the invitation must not expose an identity from another group.
- rights need a model: who can invite, remove, and give rights, how MLS
  commits enforce it, and what happens when the last manager leaves.
- MLS commit order and removal need rules for members who are offline.
- the commands `/group`, `/leave`, and a rights command go in the registry,
  so that a later GUI gets the same actions.

## links and references

- [console interface design][spec]
- [first chat plan](2026-10-30-first-chat.md)
- [project overview](../../../PROJECT.md)
- [repository instructions](../../../AGENTS.md)

[spec]: ../specs/2026-10-31-console-ui-design.md
