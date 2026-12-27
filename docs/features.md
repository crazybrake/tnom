# feature map

## status

this map lists each feature, the code that makes it, its key rules, and the
tests that prove it. read it before you open code: it tells you which file
and which lines a task needs. update it in the same commit as a feature
change. the state is of 2026-11-21. the file of each module is in the
[code map](code-map.md).

## profiles and storage

- one encrypted SQLCipher vault per profile: `im-core/src/vault.rs`.
  `profile.lock` lets one client at a time open a profile. an empty
  directory is a place for a new profile, and one with other files is
  refused: `profile_exists` in `im-core/src/vault.rs`, used by `tnomd`, the
  worker, and the session (tests:
  `an_empty_directory_is_a_place_for_a_new_profile`,
  `a_directory_with_other_files_is_no_profile_and_stays`,
  `unlock_makes_a_profile_in_an_empty_directory`,
  `setup_makes_a_profile_in_an_empty_directory`,
  `setup_refuses_a_directory_with_other_files`).
- SQLCipher keeps its memory locked (`cipher_memory_security`) and writes
  no log of its own: the build flag `SQLCIPHER_OMIT_DEFAULT_LOGGING` in
  `.cargo/config.toml` and `quiet_sqlcipher_log` in `vault.rs`. without
  them, each failed mlock gives a line on stderr over the terminal client.
  test: `sqlcipher_writes_nothing_to_stderr` (`vault.rs`).
- the history of each chat is out of the state record (stage 3c, part 1):
  `client/history.rs` (`Messages`, `load`, `store`, `forget`). each chat
  keeps its entries in chunks of 256 under `history/<chat id>/<n>`; a save
  writes only the chunks that changed, a deleted chat loses its chunks, and
  a state of before holds its history inline and moves it out at its next
  save. a transaction copies only the history that it changes (`Arc`). the
  load fills the history on a cache miss (`State::fill_history`,
  `cached_get_with`, `get_shared_with`). tests: `history.rs` (unit),
  `im-evidence/tests/history_store.rs`, `sync_cost.rs`
  `a_new_message_writes_one_chunk`.
- backup of the history: the words and keys `im-core/src/backup/words.rs`,
  the file `backup/file.rs`, the content `client/backup.rs`, the state
  `client/backup_state.rs`, the sealed copy of the root keys and tokens
  `client/key_copy.rs`, the chats that only a copy has `client/kept.rs`
  (`State.kept`), the restore and the read-only chats `client/restore.rs`;
  the writer `im-app/src/backup.rs`, the check of the words
  `im-app/src/recovery.rs`; screens: `im-tui` (`/backup`, `--restore FILE`
  or `restore` at the first start, test
  `the_restore_option_asks_only_the_password_and_the_words`),
  `im-gui/src/model/backup.rs` and `views/backup.rs`,
  `apps/ios/native/Backup.m`. rules: the recovery key and its words never
  go to the vault, a log, or an error; the archive holds no key, token, or
  server address outside of the sealed copy; no device but the primary can
  open the copy; a primary with no roots keeps the copy (`words_needed`,
  `take_roots` with `Roots`, `DeviceProblem::NoCopy`,
  `set_recovery_key_with_loss`, `BackupView.without_root`); the call with a
  loss goes only after `Panel::KeyLoss` named the number. after a restore
  `BackupView.renew` asks for a new file (`recovery::RENEW`) from the first
  chat that is back (`came_back`) until a file is written after it; it goes
  before the offer of a key, and "later" hides it in this session only
  (`Client.renew_later`). tests: `comeback/renew.rs`,
  `a_restore_asks_for_a_new_file_and_then_for_a_key` (`im-tui`),
  `the_bar_asks_for_one_thing` (`im-gui`). in `im-app`:
  `Command::TakeRoots`, `Event::RootsTaken`,
  `Command::RecoveryKeyWithLoss`, `Panel::OldWords`; in `im-tui`:
  `/backup words`, the forms `Wizard::old_words` and `Wizard::key_loss`,
  and the line in `view/frame.rs` that stays. tests:
  `im-evidence/tests/backup.rs`, `the_sample_archive_of_version_1_reads`
  and `the_sample_archive_of_part_2_reads` (`samples.rs`),
  `no_secret_goes_into_a_log` (`logs.rs`: a restore and a return by the
  worker, with the log of `-vvv` in a file),
  `a_cancelled_share_does_not_count_as_a_backup`, the unit tests of these
  modules, and the native Settings contract tests. format:
  [storage.md](storage.md#archive-of-a-profile).
- the client state is one JSON record in the vault (`State` in
  `client/state.rs`). new fields use `#[serde(default)]`, so old profiles
  read; `deny_unknown_fields` is on the structs that only the vault stores.
  a payload that one client writes and another reads (`App`, `SelfApp`,
  `JoinRequest`, the group and self extensions) skips unknown fields, has a
  `version`, and refuses another version. the group and self extensions are
  written back by each member, so a new field there raises the version
  (protocol.md, "the rule of growth"). a chat record of an unknown kind or
  a higher version gives the line `GroupEvent::Newer` ("NAME sent a message
  from a newer version; update the app"); tests:
  `a_join_request_with_an_unknown_field_opens`,
  `a_join_request_of_another_version_is_refused`,
  `an_app_record_with_an_unknown_field_reads`,
  `events_a_record_of_an_unknown_kind_gives_a_newer_line`,
  `events_a_text_of_a_higher_version_gives_a_newer_line`,
  `each_app_kind_is_in_the_hand_list` (one sample of each `App` variant
  against `APP_KINDS`).
- a reject sends a sealed refusal through `Answer` (`seal_refusal`,
  `open_refusal` in `group/contact.rs`, with `RefusalReason`;
  `Problem::RequestRefused` and `Problem::NoAnswer` in `client.rs`).
- the check before an add commit (`start_commit` in `client/group.rs`): at
  most 300 members (`MAX_MEMBERS` in `group/rules.rs`; test:
  `a_group_cannot_grow_above_300`), a commit within `MAX_ENVELOPE`, a
  welcome with no tree within `MAX_ANSWER`; else `GroupProblem::Full` and
  nothing pending. the pass of one-time codes refuses each request left out
  with `RefusalReason::Full`, and the joiner and the group show
  `Problem::GroupFull`; a device add that does not fit shows it on the
  group of the maker (`commit_group_add` in `client/transfer.rs`). tests:
  `a_join_into_a_full_group_is_refused`,
  `a_commit_over_its_limit_is_refused_before_it_goes_out`,
  `two_joiners_and_one_place_admit_one`,
  `an_approval_into_a_full_group_says_full`,
  `a_device_add_into_a_full_group_leaves_it_unchanged`,
  `a_full_refusal_opens_as_full`,
  `a_refusal_with_no_reason_opens_as_refused`. a welcome that finds the
  slot answered on its first try marks its person in `Chat.refused_joiners`
  (`Outgoing.joiner`, `send_answer` in `client/sync.rs`), and
  `remove_refused` in `client/group.rs` commits the Remove; tests:
  `join_approve_after_reject_on_another_device_removes_the_leaf`,
  `join_reject_after_approve_on_another_device_is_quiet`. an attempt closed
  by the old-join migration (`close_old_joins`) gets no such line. the note
  and the request code (`identity::request_symbols`) are in `JoinRequest`,
  `PendingJoin`, and `StoredRequest`; `LinkRequest` and `GatewayGrant` have
  `version` 1.
- screens of a group join request: `/join CODE [NOTE]`
  (`join_takes_a_note_after_the_code`), `/requests` rows with note and code
  (`requests_list_shows_note_and_code`), the request code and the refusal
  line of a waiting join (`a_waiting_join_shows_its_request_code`,
  `a_refused_join_shows_its_line`), the own name after a name
  (`an_own_name_has_a_tilde_and_no_word`); `im_core::client::preview_code`
  names a code with no network
  (`a_preview_names_a_direct_chat_or_a_group`); the GUI "Enter a code"
  sheet shows the preview and a note field for a group. a current device
  link code there gives `DeviceLinkCode` (`group/contact.rs`) and
  `JoinProblem::LinkCode` ("This is a device link code. Use it on your new
  device.", the text of `LINK_CODE_REFUSED`); tests:
  `a_preview_line_names_the_code_or_its_problem`,
  `a_chat_code_is_read_by_its_magic_only` (contact.rs unit tests). the
  terminal `/join` sends `Action::JoinAsk`: the first Enter shows
  `preview_line` and the note (`ViewState.join_confirm`, "Enter joins; Esc
  cancels."), a second Enter of the same code and note joins, and an edit,
  Esc, or a chat change drops it; a code that does not read joins at once
  and gives its problem. tests: im-app state
  (`a_join_shows_the_code_first_and_joins_at_a_second_enter`,
  `an_edit_esc_or_a_chat_change_clears_the_join_confirm`), im-tui
  (`a_join_asks_first_and_a_second_enter_joins`,
  `a_join_line_shows_what_the_code_names`).
- a profile keeps a list of gateways (servers): `Gateway` in
  `im-core/src/client/gateway.rs`; `State::load` reads the old single
  connection as gateway 0. each chat holds its gateway ID. tests:
  `gateway.rs` (`a_v2_state_loads_into_one_gateway`).
- protocol version 4 (`im-wire`: `PROTOCOL_VERSION`, `MIN_VERSION`):
  `Operation::Hello` and `Reply::Hello` name the version range and the
  features (`im_wire::features`; `im-server` `FEATURES`: `answers`,
  `balance`, `make_right`). a version under `MIN_VERSION` gets
  `Code::Upgrade` (`QueueService::handle_frame`; `Problem::Upgrade`). the
  client asks once for each connection (`Mailboxes::features`,
  `Client::server_features`). `ListedKey.suite` is signed in the key list;
  a suite is 1 to 255 bytes (`SignedKeyList::verify`). `MAX_ANSWER` is
  184320 bytes (`im-wire`): the answer of a group join is a welcome; a
  welcome of a large group sends its tree apart in a transfer log
  (`client/tree_object.rs`; tests:
  `a_join_by_code_takes_the_tree_from_the_server`,
  `a_missing_tree_ends_the_join_with_a_problem`,
  `a_stop_before_the_tree_upload_goes_on`,
  `a_new_device_takes_the_group_tree_from_the_server`); a welcome over the
  bound with no transfer log gives `Problem::GroupTooLarge` ("This group is
  too large to add a person by a link"; test:
  `a_group_too_large_for_a_link_shows_its_line`) for the manager and no
  refusal for the joiner, who waits until the answer expires. tests:
  `im-wire/src/keylist.rs` (`a_key_with_an_empty_suite_is_refused`,
  `a_key_with_a_long_suite_is_refused`), `im-wire/src/lib.rs`
  (`an_answer_of_the_largest_size_fits_an_envelope`,
  `a_request_of_version_3_does_not_parse`), `im-server/tests/logs.rs`
  (`an_old_version_gets_upgrade`,
  `hello_names_the_range_and_the_features`), `tests/access.rs`
  (`a_listed_key_names_its_suite`), `im-evidence/tests/gateways.rs`
  (`a_client_learns_the_features_of_a_gateway`).
- key-bound server management uses `ServerKey`, the pinned TLS fingerprint.
  `set_server_alias`, `remove_server`, and `create_group_at` resolve the
  key at execution. aliases use encrypted `server-aliases-v1` with
  compatibility reads of earlier slot-based aliases. default alias: none;
  example: `Friends`; limit: 64 UTF-8 bytes. the encrypted local appearance
  record remembers the last chosen group server. removal checks current
  chats and own-device bindings and makes no network request.
  [gateway evidence](../crates/im-evidence/tests/gateways.rs) covers
  persistence, legacy migration, protected servers, and a stale fingerprint
  after a different server reuses a legacy storage slot. native creation
  model tests cover key-bound actions and acknowledgments during creation.
- the native server editor keeps the saved server name and complete
  endpoint outside the scrolling form, above the keyboard. portrait and
  landscape geometry checks are `testCreationServerIdentityWithKeyboard`
  and `testCreationServerIdentityLandscapeWithKeyboard` in the native
  suite.
- iOS group creation uses native UIKit pages for title, server choice,
  alias editing, and invitation output. creation remains on the page; Open
  chat enters the new group. the session binds results and invitation
  output to its view and token. display labels keep 12 payload characters
  at either end; QR, Copy, and Share retain the full code. tests:
  `participant::creation` and the native no-active-chat handoff in GUI
  units, `invitation_summary_tests` in app units, and `testCreation` cases
  in the native participant UI suite.
- a chat can live on any gateway of the profile: `Chat::new` takes the
  gateway of its log. `create_contact_on`, `create_invitation_on`, and
  `create_group_on` take an explicit gateway ID. implicit creation requires
  exactly one eligible gateway and never uses the self-group server as a
  default. a contact or invitation code carries the endpoint and pin of the
  gateway of its chat, and the enrollment secret that pays for a log or
  join box is the one of the gateway that gets the request
  (`State::enrollment` in `client/gateway.rs`; task 5 of stage B replaces
  it with tokens).
- `join` finds the gateway of a code by its pin (`Client::gateway_of` in
  `client.rs`). a new pin adds a gateway with no secret; with no way to pay
  there, the join needs no payment: a joiner makes no log. a server that
  does not name `answers` gives `Problem::Upgrade` before the post
  (`Client::need_answers`). the chat of a direct or group join is on the
  gateway of the code, and the creator writes the welcome with
  `Operation::Answer` (`finish_add` and `send_answer` in `client/sync.rs`);
  the joiner reads it with `FetchAnswer` (`await_welcome`). tests:
  `a_joiner_makes_no_log`, `a_group_joiner_makes_no_log`,
  `a_one_time_code_joiner_reads_its_welcome_after_the_close`,
  `an_old_contact_code_says_older_version`,
  `a_lost_post_reply_and_a_closed_box_still_give_the_welcome`; the server
  gives the first number back also from a closed box
  (`a_repeated_post_to_a_closed_box_gets_its_first_number`); a stored join
  of before the answer slots is closed at load
  (`an_old_join_loads_and_ends_closed`).
- a sent text goes at once: the worker calls `Client::push`
  (`client/sync.rs`, the flush of the outbox with no read of the logs)
  after `Client::send`, so the text reaches the server one round trip
  later, not at the next sync; a failure leaves it in the outbox. test:
  `im-app` worker `a_sent_text_goes_to_the_server_before_the_next_sync`.
- the fetches of a pass go together: at the start of the chat loop,
  `fetch_ready_logs` (`client/sync.rs`) sends the first `fetch` of each
  ready chat of a gateway with `Mailboxes::fetch_together`
  (`client/gateways.rs`, at most 64 in a batch), and `read_log` takes a
  kept reply by log and cursor once, or asks again. `Mailbox::request_many`
  gives the replies in order; `RemoteMailbox` (`im-net/src/mailbox.rs`)
  writes each request before it reads a reply, so a pass waits one round
  trip for each gateway, not one for each chat; the worker `LazyMailbox`
  forwards a batch and sends it again once on a new connection. tests:
  `im-evidence/tests/sync_cost.rs`
  (`a_pass_sends_the_fetches_of_its_chats_together`), `im-net/tests/tls.rs`
  (`a_batch_writes_each_request_before_it_reads_a_reply`,
  `a_reply_out_of_step_fails_the_rest_of_the_batch`), `im-app` worker
  (`a_batch_goes_to_the_connection_as_one_batch`,
  `a_batch_on_a_closed_idle_connection_is_sent_again_once`).
- one dead gateway does not stop the others: in a `sync()` pass, a gateway
  whose connect or request fails with a network error or `Unavailable` gets
  no more requests (`Mailboxes::start_pass`, `end_pass`), and `flush` sends
  the records of the other gateways. `sync()` returns the first error.
  `Client.status` keeps the problem of each gateway of the last pass;
  `Snapshot.gateways` (`GatewayView`: name, endpoint, registration, chat
  token count, problem, halt) shows each gateway, and `ChatView.gateway` is
  the shown name of the gateway of a chat. tests:
  `im-evidence/tests/gateways.rs` (`a_chat_on_the_second_gateway_works`,
  `one_gateway_down_leaves_the_others_working`,
  `a_code_of_an_unknown_gateway_joins_with_no_access`,
  `a_group_code_of_another_gateway_joins_there`,
  `a_reopened_profile_keeps_each_chat_on_its_gateway`), `chat_view.rs`
  (`a_code_with_a_known_pin_uses_that_gateway`). the test harness
  `Fixture::second` gives one more in-process service with its own pin, and
  `Fixture::connector` maps each pin to its service.
- a chat on a gateway other than the first moves to a linked device too:
  `ChatOffer.gateway` (the pin and endpoint, none for the first gateway) in
  `client/transfer.rs`; the new device finds the gateway by pin or adds it
  (`find_or_add`). tests: `gateways.rs`
  (`a_chat_on_another_gateway_goes_to_a_linked_device`), `devices_sync.rs`
  (`a_chat_on_the_second_gateway_moves_to_a_new_device`).
- the gateways of a profile reach its other devices (`IMLNK005`):
  `LinkReply.gateways` (a list of `GatewayGrant`, the first entry is the
  first gateway) in `group/link_code.rs`, built in `confirm_link` and read
  in `await_link_welcome` (`client/devices.rs`); `SelfApp::Gateway` after
  `Client::redeem` (`queue_gateway`, `take_grant` in `client/transfer.rs`).
  a device takes a secret only when it has none. no token goes in a grant:
  a linked device issues its own stock. tests: `link_code.rs` unit tests
  (`a_link_reply_carries_the_gateways`,
  `an_imlnk002_code_is_refused_as_unsupported`), `devices.rs`
  (`a_linked_device_pays_with_its_own_tokens`,
  `a_linked_device_holds_both_secrets_of_a_gateway`), `devices_sync.rs`
  (`a_redeem_on_one_device_reaches_the_other`).
- the client opens one mailbox for each gateway, at the first request to
  that gateway, and keeps it: `Mailboxes` in
  `im-core/src/client/gateways.rs`. `Client::open`, `Client::initialize`,
  and `Client::initialize_from_link` take a `Connector` that makes the
  mailbox of a `ConnectionInfo`; the worker gives one `LazyMailbox` for
  each gateway, and a test with one mailbox uses `single`. a request of a
  chat goes to the gateway of the chat; the self group and a device link
  use the first gateway (the lowest ID). a deadline reaches each open
  mailbox and each later one. a mailbox whose endpoint or pin differs from
  the gateway that asks is dropped and connected again; `redeem` forgets
  the mailbox of a new gateway on each error, also on a refused save.
  tests: `gateways.rs` (`each_gateway_gets_its_own_mailbox`,
  `a_deadline_reaches_open_and_later_mailboxes`,
  `a_mailbox_of_another_pin_is_not_used_for_the_same_id` (unit),
  `a_refused_save_leaves_no_mailbox_for_the_next_gateway`).
- the client state record goes through a cache of its decoded value
  (`cached_get`, `cached_put` in `vault.rs`): a read takes a copy, a write
  of the same bytes is skipped, the cache changes only at a commit and goes
  when the vault closes. a sync pass with no new records decodes and writes
  no state. tests: `vault.rs`
  (`a_cached_write_shows_in_its_transaction_and_after_the_commit`,
  `a_rolled_back_write_leaves_the_cache_as_it_was`,
  `a_closed_vault_keeps_no_decoded_record`),
  `im-evidence/tests/sync_cost.rs`
  (`a_quiet_pass_decodes_and_writes_no_state`; `the_time_of_a_quiet_pass`
  is an ignored measurement).
- MLS state lives in the openmls SQLite tables of the same vault. a deleted
  chat deletes its MLS group (`chat_crypto::forget`), unless a rejoined
  chat uses the same group ID.
- tests: `im-core/tests/foundation.rs`, `profile_lock.rs`,
  `im-evidence/tests/profile.rs`, `shared_profile.rs`.

## direct chats

- an Info column closes when the window gets too narrow for it (`Shell`
  render in `views/shell.rs`), so that it does not cover the chat. test:
  `an_info_column_does_not_cover_the_chat_of_a_narrower_window`.
- the GUI chat list shows no count for a chat that the person reads now:
  its end is on screen in an active window (`ViewState.reading`,
  `shown_unread` in `state.rs`). tests:
  `a_message_in_the_chat_on_screen_shows_no_unread_count`,
  `a_message_for_an_inactive_window_shows_its_unread_count`.
- unread counts and first-unread positions exclude deleted texts in direct
  chats and groups. deletion does not advance the read marker. tests: state
  units `deleted_texts_do_not_count_as_unread` and
  `deleting_read_text_keeps_newer_text_unread`; evidence in
  [chat views](../crates/im-evidence/tests/chat_view.rs),
  [groups](../crates/im-evidence/tests/groups.rs), and
  [own-device sync](../crates/im-evidence/tests/devices_sync.rs):
  `deleting_unread_direct_text_updates_the_count`,
  `deleting_unread_group_texts_updates_the_count`, and
  `deleted_unread_text_updates_each_own_device`.
- codes with an unknown magic: `codes::check_magic` (`codes.rs`) tells
  older, newer, or unknown; the join shows `JoinProblem::Newer` ("This code
  is from a newer version; update the app") or `JoinProblem::Unsupported`
  ("This code is from an older version; ask for a new code"). tests:
  `a_higher_magic_of_a_known_stem_is_newer`,
  `a_contact_reader_calls_a_higher_link_magic_newer`,
  `a_newer_link_code_says_newer_version` (`DeviceProblem::Newer`).
- a contact code (`group/contact.rs`, magic `IMINV008`) holds the endpoint,
  pin, join box, write token, and secret; it lives 24 hours.
- the code envelope (`im-wire/src/envelope.rs`): each `tnom:` code is
  `tnom:` + base64url(salt 16 || XChaCha20-Poly1305 of (u16 length ||
  body || zero padding)). the key is SHA-256("im-code-envelope-v1\0" ||
  salt) and the nonce is fixed (the salt is random for each code). the
  inner size is 384, 768, 1536, or 2944 bytes. it gives no secrecy; the
  text shows no kind and the size shows no kind. `open` needs the exact
  prefix `tnom:` and removes spaces and line breaks after it
  (`spaces_inside_the_prefix_are_not_removed`), refuses a text over 4096
  characters, and accepts the canonical form only. new magics: `IMINV008`
  (direct), `IMINV009` (group), `IMINV010` (direct with a right),
  `IMLNK005`, `IMVCH002` (`CHAT_MAGICS`, `LINK_MAGICS`, `code_family` in
  `im-core/src/codes.rs`). a plain code of the older forms (`IMINV005` to
  `IMINV007`, `IMLNK004`, `IMVCH001`) reads as "older version" and is never
  decoded; `imv1:` and `ims1:` keep their forms. an open link offer keeps
  only its salt (`LinkOffer.salt`), so its text does not change between
  views. tests: `im-wire/src/envelope.rs` (`a_body_round_trips`,
  `each_sealed_text_has_a_sealed_length`,
  `spaces_and_line_breaks_around_a_code_are_read`,
  `a_plain_old_code_gives_its_magic`), `im-wire/src/voucher.rs`
  (`a_voucher_round_trips_in_the_envelope`). an older voucher (plain
  `IMVCH001`, or a lower number in the envelope) gives
  `VoucherError::Older` and `RedeemProblem::Older` ("This code is from an
  older version; ask for a new code"); test: `im-app/src/onboard.rs`
  (`an_older_voucher_gets_the_older_text`).
- a personal invitation code (magic `IMINV010`, `ContactCode.right`) is a
  direct code that also holds an invitation right of 24 hours.
  `Client::create_invitation_on` checks the budget (`need_invitation`),
  makes the chat, then the right (`make_right`); the expiry of the code is
  the expiry of the right. `Client::initialize_from_code` and
  `Client::join` redeem the right first when the profile has no
  registration on the gateway (the self group follows), then join; with a
  registration they join and do not redeem. a `Used` right still joins the
  chat with no access. when the redeem worked and the join then failed,
  `Client::start_from_code` gives the opened client (registered, with a
  self group, no chat) and the join error; the worker shows "The chat could
  not open; ask for a new code"; `initialize_from_code` gives the error
  only. tests: `a_refused_redeem_stops_the_join_and_a_retry_works`,
  `a_registered_profile_stays_open_when_the_join_is_refused`,
  `a_registered_profile_stays_open_when_the_join_gets_no_reply`.
  `is_chat_code` and `read` share one table of magics. tests:
  `im-evidence/tests/access.rs`
  `a_new_person_starts_from_a_personal_invitation`,
  `a_registered_person_joins_and_does_not_redeem`,
  `a_used_right_still_gives_the_chat_with_a_text`,
  `a_personal_invitation_with_no_budget_is_refused_before_a_log`,
  `a_kept_right_with_little_life_is_not_given_out_again`;
  `im-core/tests/contact.rs` `a_personal_code_round_trips_with_its_right`.
- the name and the note of a new direct chat: `NewDirect { name, note }`
  (`im-core/src/client.rs`) goes to `create_contact(_on)` and
  `create_invitation(_on)`; the name (`valid_title`, not empty) is the
  `label` of the chat of the creator, checked before anything is made on
  the server. `ContactCode.note` (`group/contact.rs`) ends the body of
  `IMINV008` and `IMINV010` (u8 length, UTF-8; `valid_note`, at most 64
  bytes; an invalid note reads as none). `preview_code` gives it in
  `CodePreview::Direct.note`; `Client::join` makes the label of the
  receiver chat from it, else no label. the "new chat" fallback is for old
  profiles only. terminal: `/contact [access] NAME [| NOTE]`
  (`im-app/src/commands.rs` `contact_action`); GUI: the "New chat" sheet in
  `im-gui/src/views/new_chat.rs`. tests: `im-evidence/tests/direct_chat.rs`
  `a_new_direct_chat_has_the_name_of_its_creator`,
  `the_receiver_sees_the_note_before_it_joins`,
  `the_receiver_chat_is_named_by_the_note`,
  `a_code_with_no_note_gives_a_random_name`; `im-core/tests/contact.rs`
  `a_note_round_trips_in_a_direct_code`,
  `a_note_round_trips_in_a_personal_code`; `im-app/tests/commands.rs`
  `contact_takes_a_name_and_a_note`; `im-gui`
  `new_chat_asks_for_a_name_first`. a field takes no text above its limit:
  `limited` stops keys and `cut_paste` cuts a paste at a whole character
  (`im-gui/src/views/limited.rs`, used through `name_input`); a field with
  no smaller limit has 64 KiB. native iOS fields use `ImLimitEdit`
  (`apps/ios/native/LimitedField.h`). a paste that makes a message above
  32768 bytes is refused with a reason (`Composer::too_long`, not in the
  native iOS composer). `typed_problem` (`im-app/src/text.rs`) gives the
  reason for a character that is not allowed, and in the terminal also for
  the length. tests: `a_field_takes_no_more_than_its_limit`,
  `a_bad_join_note_keeps_the_sheet_and_the_text`,
  `a_paste_above_the_limit_of_a_message_is_refused`,
  `a_long_note_is_refused_with_its_length` (`im-app/tests/state.rs`),
  `testLimitedFieldCutsAPasteAtAWholeCharacter`, and
  `testInvitationNoteStopsAtItsLimit`.
- screens of a personal invitation: `/contact access`
  (`Action::ContactAccess`, `Command::CreateInvitation`,
  `Client::create_invitation_on` on the selected server,
  `GatewayView.can_create`) in `im-app/src/{commands,state,worker}.rs`; the
  GUI "+ New" menu has "Contact code (the chat only)" and "Invitation with
  access (uses 1 of N)" (`im-gui/src/views/new_chat.rs`, `model/members.rs`
  `access_invitation`, off with the reason at no registration, at 0, and in
  the delay). a state with no registration or no invitation answers locally
  (`AppState::no_invitation`). `Start::begin` shows "This invitation was
  already used; you have the chat only" when `Client::right_used`;
  `failure_of` maps `RedeemProblem` to the first-start form. shared texts
  hold no terminal command: a command goes in `Notice.hint` (the terminal
  view only): `GROUP_HINT`, `ENROLL_HINT`, `STATUS_HINT`. `offer_access`
  needs a registration. tests: `im-app` `tests/commands.rs`
  `contact_access_makes_a_command`; `tests/state.rs` `contact_access_*`,
  `shared_texts_hold_no_terminal_command`; `worker.rs`
  `a_refused_redeem_reports_its_own_text_at_the_first_start`; `im-gui`
  `model/members.rs` `the_access_choice_is_off_*`.
- setup: `Client::create_contact` and `Client::join` (`client.rs`),
  `accept_join` and `await_welcome` (`client/sync.rs`).
- texts, receipts, and deletion: `client.rs` (`send`), `client/sync.rs`
  (`receive`), `client/delete.rs`.
- delete a chat: `/leave` (asks twice in the TUI) or "Delete the chat" in
  the GUI Info. `leave_direct` (`client/group.rs`) appends an encrypted
  `App::Left`; the peer closes the chat with `Problem::PeerLeft` and a
  system line. when the server of the chat does not answer, `leave` fails
  with `ChatServerDown` and keeps the chat; the worker sends
  `Event::ServerDown`, and the person can delete the chat on this device
  only (`Client::delete_here`, `/leave here`, the GUI sheet "Delete on this
  device?"); it sends no request (no refund; the `left` event for the own
  devices waits for the next sync), and the question names its chat and
  ends when another chat opens. the peer then sees no "left" line, and a
  group keeps the own entry until a manager removes it; the owner rule of
  `leave` holds. tests: `chat_view.rs`
  `a_direct_chat_on_a_server_that_is_off_is_deleted_here`, `access.rs`
  `a_delete_here_sends_nothing_to_the_server`, `state.rs`
  `a_typed_leave_here_acts_on_the_active_chat`, `groups.rs`
  `a_group_on_a_server_that_is_off_is_deleted_here`,
  `an_owner_with_others_cannot_delete_here`, `im-app/tests/state.rs`
  `a_failed_leave_on_a_down_server_offers_the_delete_here`, `commands.rs`
  `leave_here_is_the_delete_here_action`, `im-gui`
  `a_leave_on_a_down_server_asks_to_delete_here`.
- closed direct chats: `model/banners.rs` adds ReadOnly for Expired, while
  Pending keeps its setup banner. the composer shows an existing draft in a
  read-only text area for selection and copy, with no Send. the native
  editor stops publishing a writable snapshot; final native cleanup
  preserves the draft projection. app send rejects Expired with "This chat
  is closed; draft kept". tests: `a_closed_direct_chat_is_read_only`,
  `a_pending_direct_chat_is_not_read_only`,
  `closed_direct_draft_is_copyable_but_cannot_send`,
  `closed_direct_native_editor_keeps_the_copyable_draft`, and
  `send_in_a_closed_chat_explains_closure_and_keeps_the_draft`.
  `deleting_a_direct_chat_tells_the_peer` also checks draft persistence
  after the peer leaves and the profile reopens.
- tests: `im-evidence/tests/direct_chat.rs`, `chat_view.rs`.

## groups

- explicit server selection: `im-app/src/servers.rs`,
  `Action::CreateGroupOn`, `ContactOn`, `ContactAccessOn` and matching
  worker commands; `im-gui/src/views/new_chat/servers.rs`. no preselection
  with multiple eligible servers. the group form keeps input until its own
  view receives success; errors permit retry on the same server. tests:
  `im-evidence/tests/gateways.rs`
  `received_server_access_allows_a_group_without_a_chat`,
  `a_group_uses_the_explicit_second_server`,
  `implicit_creation_with_two_servers_requires_a_choice`,
  `an_explicit_ineligible_server_never_falls_back`; app `servers` units,
  `state.rs` explicit/cross-view creation tests, `commands.rs`
  `creation_commands_accept_an_explicit_server` and invalid options; GUI
  `phone_new_group_`, `phone_group_`,
  `desktop_new_chat_requires_a_target_and_uses_its_invitation_budget`.

- state: `GroupState` (`group/extension.rs`) in the MLS group context:
  title, admin rights, members-invite flag, roles, invitations.
- roles and rights: owner, admin, member, reader; `Rights` bits SEND,
  INVITE, REMOVE, DELETE, GRANT, EDIT. `rights_of` gives the rights of a
  member; admins share one set (`admin_rights`).
- rules: `group/rules.rs` `check` runs on each member for each commit; a
  commit that breaks a rule is not merged. `may_approve`: an owner, or an
  admin with INVITE.
- commits: `client/group.rs` `start_commit`, `append_commit`, `merged`;
  `chat_crypto/group.rs` `commit`, `open`. the first valid commit of an
  epoch in the log wins. a commit with a lost append reply merges by its
  bytes (`Chat::is_pending_commit`, `merge_own` in `client/group.rs` and
  `client/sync.rs`): `a_commit_with_a_lost_reply_merges_after_a_rotation`
  (groups), `a_device_add_with_a_lost_reply_merges_after_a_rotation`
  (devices), `an_own_commit_with_a_lost_reply_merges_one_time`
  (`own_device.rs`).
- token rotation on removal or demotion: `Client::change`, `rotate`.
- first text after a join: `Client::send` accepts a text when the MLS group
  is ready and its current rights allow SEND. before the write token
  arrives, `flush` skips the queued text and proceeds with other records
  and chats. the access record releases it; the encrypted outbox survives a
  restart. tests in `im-evidence/tests/groups.rs`:
  `the_first_text_after_approval_waits_for_access`,
  `the_first_text_after_a_one_time_join_waits_for_access`, and
  `a_text_waiting_for_group_access_survives_reopen` check no unauthorized
  append, delivery once, and progress of another chat.
- leave: the app blocks new sends to the group until the worker answers. a
  successful deletion sends `Event::ChatLeft`; iOS closes Info and returns
  to Chats if the deleted chat was open. iOS explains the owner transfer
  rule next to the leave button. tests: `im-app/tests/state.rs`
  `a_group_leave_blocks_previews_until_the_worker_answers` and `im-gui`
  `phone_leaving_a_group_closes_info_and_returns_to_the_list`,
  `phone_explains_when_the_owner_cannot_leave`. the server-backed test
  `an_admin_can_leave_while_the_owner_stays` is in
  `im-evidence/tests/groups.rs`.
- leave after removal: native iOS Info enables Leave for a closed group and
  routes the confirmed action through the existing app state. busy,
  duplicate, and owner guards remain. tests:
  `group_info_removed_member_can_leave_and_waits_for_completion`,
  `group_info_closed_chat_still_blocks_member_changes`,
  `phone_removed_group_leave_keeps_confirmation`, and evidence
  `a_removed_member_can_leave_while_the_server_is_down`.
- tests: `im-core/tests/group_rules.rs`, `group_state.rs`,
  `im-evidence/tests/groups.rs`.

## screens to ask for access and to give it

- access answers preserve known core and server problem texts. unknown
  failures use typed `AccessFailure` context: reading the request, checking
  invitation credit, preparing the grant, or creating access on the server.
  a closed request asks for a new request instead of blaming the
  connection. only fixed safe text reaches the UI; error causes remain
  available internally. the TLS adapter accepts `InviteState` only for
  `InviteState` requests; mismatched Balance replies stay rejected. tests:
  `im-net/tests/tls.rs` `invite_state_roundtrips_over_pinned_tls` and
  `invite_state_and_balance_replies_are_not_interchangeable`. a transport
  failure after a grant is saved names the automatic retry; the grant
  completes on sync without a second Accept. a profile refresh failure
  after a successful answer says that the answer was saved. regression
  coverage:
  `worker::tests::a_closed_access_request_does_not_blame_the_connection`,
  `worker::tests::access_context_keeps_known_problems_and_hides_private_errors`,
  `im-evidence/tests/access.rs`
  `access_grant_failures_name_the_failed_step`.
- pending incoming server-access asks replace the chat-list message preview
  with "N access request(s)". this does not depend on message unread
  counts; an answered, expired, cancelled, or refused ask no longer
  contributes. access-answer failures carry their originating chat through
  the worker. GUI and terminal projections hide the latest result in other
  chats. the GUI has Dismiss, and retry clears the old error before the
  worker reply. this remains the latest action notice, not a per-chat error
  history. tests: `pending_access_requests_stay_visible_until_answered`,
  `an_access_error_is_hidden_in_another_chat`,
  `a_phone_access_error_can_be_dismissed` (GUI);
  `an_access_failure_keeps_its_chat_after_navigation_and_can_be_dismissed`,
  `an_access_retry_clears_the_previous_error_before_its_result` (app
  state); `an_access_failure_returns_its_originating_chat` (worker);
  `an_access_error_is_hidden_after_switching_to_another_chat` (terminal).
- commands: `/access ask|offer NAME`, `/access accept|refuse [NAME]`,
  `/access cancel` (`im-app/src/commands.rs`, `state.rs`, `worker.rs`).
  `/status` lists the invitation balance of each registered gateway
  (`im-app/src/text.rs` `gateway_lines`); the worker reads it at most once
  an hour. the GUI Info of a chat shows only the server of that chat and
  its balance (`chat_gateway_line`, heading "Server of this chat").
- online state: the profile is online when at least one gateway answered in
  the last sync (`sync_online` in `im-app/src/worker.rs`,
  `Client::last_pass_answered`; a gateway with no request in the pass is no
  answer). the header of a GUI chat and the bottom line of the terminal say
  "offline" only when the gateway of that chat is down
  (`AppState::chat_online`), and a gateway line of `/status` and of the
  desktop Status sheet ends with ", offline". on iOS, the Chats header
  shows the connection state as an indicator. tests: `worker.rs`
  `one_gateway_down_is_still_online`, `the_only_gateway_down_is_offline`;
  `im-app/tests/state.rs`
  `a_chat_is_offline_only_when_its_gateway_is_down`; `views.rs`
  `a_gateway_line_says_offline`; `gateways.rs`
  `a_pass_with_each_gateway_down_has_no_answer`; `im-tui`
  `bottom_line_shows_offline_when_the_server_of_the_chat_is_down`.
- GUI: `Banner::Ask` bars (`model/banners.rs`, `views/feed.rs`), member
  menu items `AskAccess`, `OfferAccess` with `access_block` for the reason
  (`model/members.rs`), servers list in Info.
- `Problem::OldPeer`, `Problem::NoBudget` map `AccessProblem`; an empty
  invitation budget on `Issue` gives `NoBudget`. a grant that cannot be
  used ends the ask as `AskEnd::Unusable`.
- the direct-chat Info shows an access action that is off as a disabled
  button with its reason under it. test:
  `an_access_action_that_is_off_is_a_button_with_its_reason`.
- the bar of an ask (`ask_row` in `im-gui/src/views/feed.rs`) wraps in a
  narrow window: the reason and the buttons go under the text. test:
  `an_ask_bar_keeps_its_text_readable_in_a_narrow_window`.
- the notice of a new ask or offer has a neutral text that names its chat
  ("NAME asks for access to the server in CHAT", "NAME offers you access in
  CHAT"); an answer in another chat names the chat of the ask, and an
  accept with a balance of 0 fails before the worker. with a balance of 0
  the notice and the GUI bar say so, name the day of the next invitation,
  and offer only the refusal (`accept_problem`, `budget_problem` in
  `im-app/src/text.rs`, `REFUSE_HINT`)
  (`an_ask_in_another_chat_is_named_by_the_notice`,
  `accept_with_no_invitation_left_fails_at_once`). the command hint
  (`Notice.hint`, `ACCESS_HINT`) is shown only by the terminal view
  (`im-tui/src/view/frame.rs`); the GUI has buttons. tests:
  `the_notice_of_an_ask_has_no_command_and_the_hint_has_it`,
  `im-tui/tests/screen.rs` `a_notice_with_a_hint_shows_the_command`.
- a profile that started by enrollment has access but no registration, so
  no invitation budget. `AccessProblem::NoRegistration` ("Invitations need
  a registration on this server; redeem a voucher",
  `Problem::NoRegistration`) comes from `make_right`, `begin_grant`,
  `need_invitation`, and so from `create_invitation_on` and
  `answer_ask(accept)`, before anything is saved. the GUI turns off "Invite
  to my server", the direct-chat Info item, and the Accept button of an ask
  (`model/members.rs` `chat_registered`, `ask_block`); the terminal
  commands `/access offer` and `/access accept` answer it locally
  (`state.rs` `no_registration`). tests:
  `an_enrolled_profile_cannot_invite_and_saves_nothing`
  (`im-evidence/tests/access.rs`),
  `an_enrolled_profile_cannot_offer_or_accept_and_gets_the_reason`
  (`im-app/tests/state.rs`),
  `an_unregistered_profile_cannot_invite_or_accept_an_ask` (`im-gui`).
- `Snapshot.has_access` means access on any server. authorization to create
  uses the selected `GatewayView.can_create`, not a profile default or
  `has_self`: an enrolled profile has access before its self group.
  `has_self` stays for a device link and the devices view.
- tests: `im-app/tests/commands.rs` `access_ask_parses_a_member_name`,
  `views.rs` `status_shows_the_invitation_balance`,
  `the_info_line_is_only_the_gateway_of_the_chat`,
  `the_balance_text_says_how_many_are_left` ("N left", "0 left, next on
  DATE"), `state.rs` `an_ask_*`; `im-gui`
  `the_info_shows_only_the_server_of_the_chat`; `im-gui`
  `an_open_ask_shows_a_bar_for_the_asked`,
  `the_member_menu_offers_access_with_a_budget`;
  `im-evidence/tests/access.rs`
  `a_grant_that_cannot_be_used_shows_its_end_to_the_asker`.

## invitations and admission

- a group code (`IMINV009`) seals the MLS group ID, the invitation kind,
  and the title. an old `IMINV003` to `IMINV007` code is refused
  (`UnsupportedCode`, `JoinProblem::Unsupported`).
- a one-time code admits once with no approval (its creator adds the
  request). each link request waits for `may_approve`; `create_invite`
  refuses other options. `auto_admits` in `client/group.rs`.
- one attempt per group: `client/join.rs`. `existing` finds an open chat or
  attempt by the MLS ID of the code; `PendingJoin` keeps the key package,
  the secret, the read token of the answer, and the exact sealed request; a
  retry posts the same bytes and the same `answer_hash`. the server returns
  the first number for a repeated post (`im-server/src/lib.rs`,
  `PostJoin`).
- answer slots (stage C, part 1): `PostJoin.answer_hash`,
  `Operation::Answer`, `Operation::FetchAnswer`, `Reply::Answer`
  (`im-wire`); table `join_requests` with `answer_hash`, `answer`,
  `answered_at`; `purge_requests` (`im-server/src/lib.rs`). the client uses
  them from task 4; until then it posts a placeholder hash of the request.
  tests in `im-server/tests/logs.rs`: `a_manager_answers_a_request_once`,
  `the_joiner_reads_its_answer_with_its_token`,
  `a_closed_box_keeps_its_answer`, `a_repeated_post_gets_its_first_number`,
  `an_answer_counts_in_the_log_limit`,
  `an_answer_goes_after_fourteen_days`.
- a joiner accepts only a welcome with the expected group ID
  (`chat_crypto::join_group`).
- tests: `join_attempt_*`, `admission_policy_*` in
  `im-evidence/tests/groups.rs`; `im-core/tests/contact.rs`.

## group events

- `merged` compares the old and new state and stores system lines as
  `History.event` (`GroupEvent` in `client/state.rs`). the text comes from
  `names::event_line`: alias or local name, `You` for the own member.
  events are never sent, never unread, and have no menu, search hit,
  selection, or delete.
- the committer knows the leaving members from `PendingCommit.leaving`.
- clients: `MessageView.event`; TUI `view/feed.rs`, GUI `FeedRow::Event` in
  `model/feed.rs`.
- tests: `events_*`, `an_event_*` in `groups.rs`; feed model tests.

## names

- local names (two random words), own names in the MLS leaf, aliases, and
  chat labels: `client/names.rs`. a label resets with an empty `/rename` or
  an empty field in the GUI (`Client::clear_label`).
- name records keep version one and optional revision metadata on edit. old
  peers still read nonempty names; experimental version two still reads.
  explicit removal wins over a stale device leaf. transfer, adopt and later
  own commits keep the revision, including after device removal. tests:
  `name_records_keep_legacy_names_and_explicit_removal`,
  `a_legacy_peer_reads_the_new_nonempty_name`,
  `experimental_name_records_request_a_legacy_readable_rewrite`, and
  `removing_the_name_editing_device_keeps_the_removal` in the core group
  tests, and `clearing_an_own_name_does_not_restore_a_linked_leaf_name` in
  [device synchronization checks](../crates/im-evidence/tests/devices_sync.rs).
- writable profile open refreshes derived name hints from available MLS
  state. `an_updated_reader_refreshes_cached_names_on_open` in the device
  synchronization checks covers stale cached names and removal without a
  new sync pass.
- native iOS group-name diagnosis: `testActualHostGroupNameResetPersists`
  in [the actual-host checks][ios-name-host] uses the optional `ios group`
  [disposable peer fixture][ios-name-peer]. it checks clearing, setting a
  new name and restart through the real application. this diagnostic does
  not close the owner's live reset defect.

[ios-name-host]: ../apps/ios/tests/settings/SettingsActualHostTests.m
[ios-name-peer]: ../tools/gui-stand/README.md#ios-peer-mode

## hash chain and history checks

- `client/chain.rs`: members keep a hash chain over the group log and see
  when the server shows a different or incomplete history.

## clients

- iPhone development installation: the root Make targets build/sign and
  install separately. [install.sh](../apps/ios/install.sh) reads an ignored
  local device default, supports an explicit override, verifies a signed
  build, and never launches it. install-only rejects missing, unsigned, or
  older signed output. tests:
  [test_install.py](../apps/ios/tests/test_install.py) checks target
  selection, no build/launch in install-only mode, invalid prerequisites,
  and preparation without installation.

- native Settings session adapter: `im-app/src/native_settings.rs` provides
  flow/generation-bound presentation and authorization over the existing
  session. worker replies are request-bound; secrets stay out of ordinary
  snapshots. native navigation, Appearance, Connection, and Devices are
  connected; final integration checks remain. the bounded JSON codec pages
  server/transfer rows and rejects foreign or changed cursors. tests:
  `native_settings::tests` in `im-app`, including late completion, lock,
  replaced confirmation, unrelated failure, and link-code retention across
  a preference result. codec tests cover malformed input, partial buffers,
  pagination, changed sources, and overflow. GUI
  `native_settings_source_is_consumed_without_opening_a_gpui_panel` checks
  entry. native Settings tests check grouped navigation, stable
  controllers, lock during a push, unchanged notification consent, password
  retry, biometric refusal, leaf-bound removal, expiry, and replaced SAS
  buttons. `settings_same_name_removal_keeps_the_exact_leaf` and
  `transfer_views_keep_equal_name_devices_distinct` cover destination
  identity. `native_device_request_has_a_source_without_an_active_chat`
  covers the system-requested Devices entry in the transitional host.

- native iOS Servers: Connection contains only server names with subtitle
  statuses and tail truncation. each detail page uses grouped UIKit value
  rows for name, address, and status, a blue Reconnect action row, and
  pencil-driven Name editing with Done/Cancel. native window style follows
  the saved theme; pending actions render no overlapping button text. onion
  details contain a Snowflake switch, one Tor progress value, and custom
  bridge input directly. bridge choices remain shared across onion servers;
  there is no child bridge page. internal token counts and protocol
  metadata are absent. local aliases use the existing encrypted
  device-local record. `native_settings::codec::tests` covers selection
  across pages and stale keys; `gateways.rs` covers reconnect isolation and
  retained access. native
  [server contract tests](../apps/ios/tests/settings/ServersContractTests.m)
  check list layout, key-bound actions, removal, retained edits, and full
  long-onion label containment (`testLongOnionAddressFitsItsValueRow`),
  status updates at normal/accessibility size (`testStatusChanges*`), and
  separate appearance groups, inline bridge controls, and request-owned
  reconnect progress/outcomes;
  [server UI tests](../apps/ios/tests/settings/ServersUITests.m) check
  list/detail/Back navigation. the worker resets only the selected mailbox
  and watcher and requests sync; it does not reset Tor. the request ends on
  confirmed connection or failure, not on cache reset. the actual-app
  `SettingsActualHostTests/testActualHostReconnectKeepsItsConfirmedResult`
  checks the real Rust bridge, local server connection, retained visible
  outcome, and return to the chat list in a disposable encrypted profile.

- native iOS Invite someone:
  `im-gui/src/views/root/participant/invitation.rs` and
  `apps/ios/native/InviteSomeone.m` provide a chat-independent form,
  explicit pinned server choice, invitation kinds, validation, progress,
  retained fields on retry, and QR/Copy/Share output. creation errors stay
  visible above the keyboard. the personal result is a plain page with a
  square QR that fits the available width and height, without a form cell.
  tests: `native_invitation_*` in GUI participant/root modules and
  `testInvitation*` in the native participant suite. hardware Escape keeps
  the existing software-keyboard-session skip and needs a live check.

- view-bound personal invitation output: `im-app/src/action.rs`, `view.rs`,
  `worker.rs`, and `state/personal_invitation.rs` bind requests and results
  to a view, form token, and pinned server. app view tests
  `personal_invitation_*`, `dismissed_personal_invitation_*`, and
  `locking_discards_personal_invitation_output_and_ownership` check late
  output and retry. worker tests `personal_invitation_*` check both kinds
  on the chosen service and reject removed servers or missing budget.

- message wrapping: shared GUI `views/feed.rs` wraps time/status metadata
  onto its own row when it would narrow the text. short messages keep the
  time inline, and incoming text stays aligned below the sender. tests:
  `a_fitting_word_does_not_wrap_to_make_room_for_the_time` and
  `a_sender_name_keeps_short_message_text_at_the_left`.

- connection and history visibility on all clients:
  `im-core/src/client/history_move.rs` exposes `HistoryPhase`, its gateway,
  known blocking chats, and verified part counts;
  `im-app/src/sync_status.rs` supplies common text. GUI
  `views/sync_status.rs` shows the summary and opens Status; terminal
  `view/frame.rs` keeps history visible and `view/panels.rs` lists each
  server. confirmed completion is session-local. tests:
  `history_progress_distinguishes_waiting_and_completion` and the
  history-move evidence suite,
  `queued_history_stays_visible_when_log_creation_is_unavailable`,
  `one_gateway_down_leaves_the_others_working`,
  `a_peer_with_an_old_client_keeps_the_chat_waiting`, GUI
  `sync_visibility_tests`, `phone_sync_details_open_and_escape_closes`,
  `desktop_sync_details_scroll_inside_a_short_window`, and terminal
  `history_progress_is_visible_without_opening_settings`.

- the shared
  [first-start and password screens](../crates/im-gui/src/views/onboarding.rs)
  embed the existing app icon instead of a separate text mark.

- independent app transport setup:
  [connections](../crates/im-app/src/connections.rs) prepares endpoint/pin
  bound transports on separate threads. background passes defer pending
  dials; RPC handling stays on the profile worker. private streams are
  separate and consumed once. completed dials wake the worker without the
  polling delay. pause clears pending attempts and prior confirmation;
  explicit Send bypasses its own gateway's dial backoff. worker tests
  `direct_connects_while_primary_tor_dial_is_stuck`, reconnect,
  pause/resume, Send, and idle-watch cases cover the boundary; gateway unit
  tests cover pass status, and net cancellation tests cover permanent child
  cancel.

- iOS service connection progress: the
  [header model](../crates/im-gui/src/model/header.rs) combines worker
  attempt events, pending foreground refresh, and the last health of each
  server. [session](../crates/im-app/src/session.rs) marks a newly opened
  or resumed profile as awaiting fresh health.
  [chat header](../crates/im-gui/src/views/header.rs) and
  [chat list](../crates/im-gui/src/views/sidebar.rs) show Connecting in
  existing header space for initial connection, Tor, and retries. tapping
  in the native iOS host, the label opens Settings > Connection without
  rendering the old Status sheet; Back returns to the source chat or list.
  menu entry keeps the Settings hierarchy. Root tests
  `native_connection_header_opens_from_list` and
  `native_connection_header_opens_from_chat` cover both touch entries.
  native Settings tests cover the back stack and bridge page. standalone
  GPUI and desktop retain Status. the phone omits the server-count strip
  and retains history progress. stable header height and fixed indicator
  slots prevent movement across attempts and recovery. healthy chats remain
  independent of another server's failure. online stays beside Chats and
  before the new-chat button. tests:
  `connection_attempt_events_cover_failure_and_recovery`,
  `connection_attempts_clear_on_pause_lock_and_worker_loss`,
  `resume_marks_old_online_state_unconfirmed_before_worker_reply`,
  `resume_does_not_confirm_health_from_before_the_pause`,
  `late_pre_pause_health_cannot_confirm_the_resumed_connection`,
  `phone_connection_tracks_attempt_wait_retry_and_recovery`,
  `phone_connection_does_not_reuse_online_after_a_pause`,
  `phone_connection_keeps_healthy_servers_independent`,
  `phone_connection_shows_tor_only_during_an_affected_attempt`, and
  `phone_service_connection_fits_narrow_headers_and_recovers`,
  `phone_connection_opens_status_details`,
  `phone_status_controls_support_tab_enter_and_focus_return`,
  `phone_sync_details_open_and_escape_closes`, and
  `status_includes_tor_bootstrap_progress`.

- [iOS simulator launcher](../apps/ios/run.sh) uses the built bundle ID and
  replaces an older running process. local signing overrides cannot make it
  launch a different installed copy. regression:
  [test_run.py](../apps/ios/tests/test_run.py).


- [phone themes](../crates/im-gui/src/views/phone_theme.rs) provide System
  (default), Light, and Dark.
  [GUI settings](../crates/im-gui/src/model/settings.rs) persists the
  device-local choice and reads older files as System. the phone host
  detects device appearance changes without reloading settings on each
  poll. theme updates keep GPUI component colors and semantic tokens in
  step; UIKit follows explicit choices for the keyboard. tests:
  `theme_preference_survives_other_settings_updates`,
  `phone_theme_controls_apply_and_persist_the_choice`, and
  `phone_palettes_keep_small_text_readable` (4.5:1 text contrast).


- iOS link authorization: [Devices](../crates/im-gui/src/views/devices.rs)
  keeps the form visible while the worker checks a password, blocks repeat
  submission, and shows each error inline. the root enables native password
  input for this panel. the existing opted-in Keychain can authorize a
  link; a cancelled or stale read never starts it. tests:
  `link_password_errors_stay_in_the_form_and_allow_retry`,
  `link_biometrics_authorize_once_and_cancel_to_password`, and
  `dismissed_link_biometrics_cannot_start_a_link`, and
  `an_unrelated_failure_does_not_release_link_authorization`. the worker
  tags link outcomes with their requesting view; a link can have only one
  pending authorization across windows. app tests:
  `link_authorization_is_scoped_and_only_one_can_run` and
  `wrong_link_password_returns_to_its_requesting_view`.
- [message feed](../crates/im-gui/src/views/feed.rs) always displays the
  existing local-time label.
  [invitation form](../crates/im-gui/src/views/new_chat.rs) permits
  selecting Server access to inspect a block reason; creation still
  requires invitation credit and registration. test:
  `phone_server_access_explains_a_blocked_invitation`.
- native iOS text replacement:
  [shadow document](../apps/ios/native_document.rs) keeps UIKit context in
  step with the focused GPUI document and forwards minimal replacement
  ranges in UTF-16 units. the bridge projects GPUI state only when the
  focused field, text fingerprint, or selection differs from the last
  committed native state. it preserves UIKit replacement selection when
  GPUI is unchanged and applies GPUI caret changes before immediate native
  input. hiding or replacing native input invalidates the saved state.
  [range tests](../apps/ios/text_edit.rs) cover edit/IME reconciliation;
  [native keyboard tests](../apps/ios/tests/keyboard/KeyboardTests.swift)
  exercise the actual prepared backend: software-key smart dashes, explicit
  replacement selection, deferred and immediate GPUI caret changes, and
  native composition. [runner](../apps/ios/test-keyboard.sh) uses an
  isolated app without a profile, network service, or saved messages.


- iOS list separation: [sidebar](../crates/im-gui/src/views/sidebar.rs)
  keeps compact title and preview line boxes, omits empty previews, and
  draws half-point inset separators.
  `phone_chat_rows_separate_compact_titles_and_previews` checks sizes 17,
  34 and 40; existing virtual-row and touch tests retain scrolling and hold
  behavior.
- iOS rounded swipe surfaces: [shell](../crates/im-gui/src/views/shell.rs)
  moves full-window chat and Info surfaces while preserving content safe
  areas. the [scene mask](../crates/im-gui/src/phone_mask.rs) clips
  backgrounds and descendants to a cached public UIKit contour from
  [ScreenMask](../apps/ios/native/ScreenMask.m). tests: the six
  `phone_mask::tests`, shell `phone_swipe_mask_` tests for portrait,
  landscape, and keyboard geometry, the three
  [native mask tests](../apps/ios/tests/mask/MaskTests.m), and the
  simulator [corner pixel check](../apps/ios/tests/MaskPixels.swift). the
  mask affects moving phone surfaces only; existing desktop navigation
  stays unchanged. the list underlay uses the sidebar palette through the
  home indicator area; the pixel check rejects a bottom stripe. solid mask
  bands restrict their raster geometry; borders, rounded shapes, gradients,
  and opacity keep their source geometry. the aligned last frame uses the
  physical window clip. mask tests cover both guards.
- centered iOS overlays:
  [shared presentation](../crates/im-gui/src/views/mod.rs) centers
  app-owned dialogs and GPUI context menus, caps their height, and lets the
  menu own keyboard scrolling.
  `phone_sheets_center_in_portrait_landscape_and_keyboard_space` checks
  phone and short-window geometry;
  `phone_context_menu_arrows_reveal_the_last_item` checks keyboard
  visibility. [shell](../crates/im-gui/src/views/shell.rs) checks that
  message deletion remains globally centered above a tall composer.
  Reachability remains a live-device follow-up in
  [BUGS.md](https://github.com/crazybrake/tnom/issues).

- native iOS message input: [UIKit composer](../apps/ios/native/Composer.m)
  owns editing, selection, system edit actions, undo, and autocorrection.
  [document ordering](../crates/im-gui/src/model/native_input.rs) rejects
  stale chats/revisions and protects newer typing from send clears.
  [composer](../crates/im-gui/src/views/composer.rs) retains drafts, code
  paste checks, history, and preview-send behavior. tests: `native_input_`
  in document, composer, and shell modules; [native tests][composer-tests]
  and [UI tests][composer-ui-tests]. Send is a system UIButton over its
  layout anchor, with standard press feedback and source-document binding.
  `native_input_send_bounds_follow_nonempty_draft` checks its geometry.
  [actual-app checks](../apps/ios/tests/settings/SettingsActualHostTests.m)
  cover native hit testing, keyboard retention, and portrait layout in a
  separate encrypted fixture; a local peer confirms exact delivered bytes
  once.

- iOS chat focus indicators: [mobile](../crates/im-gui/src/mobile.rs) uses
  the last input modality to show rings during keyboard navigation and hide
  them after touch. logical focus, drafts, normal field borders, message
  menu anchors, and search highlights remain available. tests:
  `phone_message_ring_follows_keyboard_and_touch` checks message geometry
  and the menu anchor; `phone_input_ring_follows_keyboard_and_touch` checks
  input modality, retained focus, and draft contents. the input test does
  not inspect rendered ring pixels.

- native iOS message menu:
  [UIKit presentation](../apps/ios/native/MessageMenu.m) owns long press,
  targeted source-bubble preview, Copy, and destructive Delete for all. an
  already open keyboard and draft remain available after Copy or
  cancellation, checked by `testMessageMenuKeepsOpenKeyboardAndDraft` in
  the native touch UI suite. the original bubble appearance and source
  position are retained; UIKit adjusts placement at screen edges without a
  separate centered card. [feed](../crates/im-gui/src/views/feed.rs) uses
  current-frame hitboxes and opaque tokens; actions recheck chat, text, and
  permission. delete still enters the existing confirmation. shell/root
  guards block covered chats, sheets, and navigation transitions. the
  existing host poll and inactive callbacks dismiss native previews. tests:
  `native_message_menu_` in feed, the
  [native contract tests](../apps/ios/tests/message-menu/MessageMenuTests.m),
  and
  [touch UI tests](../apps/ios/tests/message-menu/MessageMenuUITests.swift).
  run them with the [runner](../apps/ios/test-message-menu.sh).

- native iOS participant screen:
  [session](../crates/im-gui/src/views/root/participant.rs) binds the chat,
  member, current permissions, and verification code. sender-name taps and
  Info participant rows open a full-screen
  [UIKit flow](../apps/ios/native/Participant.m) through the
  [Rust ABI](../apps/ios/rust/src/participant.rs). native navigation
  provides push, Back, and interactive swipe return. grouped lists show
  identity, alias, role, verification, access actions, and permitted
  removal. native alias editing focuses its field, supports Return/Save and
  system editing. verification provides Emoji/Words/Code and They match.
  removal and owner transfer ask for confirmation. disabled access actions
  retain reasons. snapshots refresh current state; stale chats, departed
  members, lock, and logout close the flow. actions recheck permissions and
  verification code. return preserves the source view, draft, and prior
  keyboard state. desktop menus remain unchanged. Rust tests:
  `participant_screen_` in Root and its participant module. native tests:
  `ParticipantUITests` in
  [the fixture](../apps/ios/tests/participant/ParticipantUITests.m).
  source-bound menu targets remain the validated entry to this flow.
  direct-chat headers and Info menu actions use the same native flow via
  [the direct subject](../crates/im-gui/src/views/root/participant/direct.rs).
  it preserves local rename, verification, server/access details, local
  colors, and confirmed chat deletion. group participant pages have no
  appearance item. pending setup disables verification; identity-change
  warnings and current-code confirmation remain. tests: `direct_info_` in
  Root and its direct subject, plus `testDirect` native fixture cases.

- native group Info:
  [group subject](../crates/im-gui/src/views/root/participant/group.rs) and
  [UIKit pages](../apps/ios/native/GroupInfo.m) reuse the native session
  for group headers and Info actions. name forms, member profile children,
  invitations and bounded link options, selectable invitation code/QR,
  requests, admin rights, and confirmed leave preserve existing app
  operations. no group appearance item is offered. lists use 25-row pages;
  member IDs and numbered-row snapshot generations prevent retargeting.
  cached member ordering avoids a sort on each host poll. all writes
  recheck readiness, permissions, and pending operations. non-owners see
  the group title as metadata, with no forbidden edit row or reason.
  regression:
  `group_info_non_owner_has_read_only_title_without_permission_reason`.
  tests: `group_info_` in Root and its group subject, existing GUI group
  tests, and `testGroup` cases in the native participant fixture. opt-in
  app-state output binding drops a dismissed or misrouted late invitation
  code; unbound terminal/desktop code behavior remains. tests:
  `bound_invitation_output_` in
  [app state tests](../crates/im-app/tests/state.rs). cancelled native Back
  swipes keep the invitation code until the transition completes.

- iOS feed omits deleted-message placeholders through `phone_feed_rows_at`
  in [the feed model](../crates/im-gui/src/model/feed.rs). filtering
  happens before date and unread rows are built, retains stored tombstones
  and failed-send anchors, and leaves desktop projection unchanged. tests:
  `phone_rows_hide_deleted_messages_and_empty_days`,
  `phone_rows_move_a_deleted_unread_target_to_the_next_visible_message`,
  `phone_deleted_update_removes_bubble_without_dropping_tombstone`.
- native invitation result cards place the compact summary above the QR.
  full-value Copy and Share are unchanged. regression:
  `testInvitationReturnCreatesTheInvitation`; copy/share checks:
  `testInvitationShareUsesSystemSheet`,
  `testCreationCopiesTheFullInvitation`.

- phone message controls: dialogs hide the chat composer until they close,
  preserving its draft; the composer keeps its own send-code confirmation.
  normal entry shows Send only for nonblank text. tests:
  `phone_send_appears_only_for_nonblank_text` and
  `phone_member_forms_hide_chat_send_and_keep_the_draft` in Shell.

- iOS chat list actions: [sidebar](../crates/im-gui/src/views/sidebar.rs)
  provides current-frame row hitboxes to the shared
  [UIKit menu](../apps/ios/native/MessageMenu.m). row and message holds use
  the same targeted snapshot presentation. wide row snapshots are cropped
  to retain the original content scale; the landscape UI pixel test
  `testLandscapeChatPreviewKeepsOriginalContentScale` checks avatar size
  before and after menu opening. native row actions route to
  [Chat actions](../crates/im-gui/src/views/chat_menu.rs). the
  [menu model](../crates/im-gui/src/model/chat_menu.rs) includes local
  Rename and Delete or Leave without server invitation rights. the menu
  heading names its chat. a held row lifts at its source position with
  native actions nearby. GPUI hold feedback remains for the desktop test
  fallback. a horizontal left swipe progressively reveals a red trash
  button; trash uses the same confirmation and owner/pending guards.
  vertical scroll-start closes an open row action during capture, before
  the virtual list consumes the event. scrolling outside the list leaves
  the row unchanged. `phone_swipe_keeps_its_owner_when_release_is_outside`
  covers outside release, outside scroll, and inside vertical dismissal.
  real-touch swipe regressions cover direct deletion, member leave and
  owner blocking. action forms use non-exclusive app view contexts,
  preserving selection and unread state. Info alone navigates. owners have
  one shared Rename; other members rename locally and see the shared title
  read-only. `native_chat_menu_`, native row contract and touch tests,
  `phone_names_tests`, menu view tests, `mobile::tests`, and
  [app view tests](../crates/im-app/tests/views.rs) cover names, role
  guards, feedback callbacks and action targeting. the menu preserves
  deletion confirmation and supports Shift-F10 and Esc. real-touch
  regressions in the menu view cover hold/release, drag cancellation, the
  target of Rename, Delete and Info, keyboard access, and occlusion by an
  open sheet.
- phone group subtitles keep the member count without the own-name suffix;
  connection/verification warnings retain priority. member cards close
  outside or with Esc, without X, while child confirmations remain. tests:
  `phone_subtitle_tests` and `phone_member_card_` in the header model and
  group Info view. GUI setting-success toasts are suppressed for the
  code-warning switch only; `gui_settings_confirmation_is_silent` checks
  that terminal notices and other GUI notices remain.

- new-chat notices keep keyboard instructions in `Notice::hint`, which only
  the terminal displays. test:
  `a_new_chat_gives_a_notice_and_a_lasting_mark` in
  [state tests](../crates/im-app/tests/state.rs).
- iOS verification replaces the participant card and uses the full-window
  sheet layer above Info and Settings. Esc and Not now return to the
  underlying page. tests:
  `phone_member_verification_replaces_the_member_sheet` and
  `phone_verification_stays_above_chat_settings` in
  [shell tests](../crates/im-gui/src/views/shell.rs).

- shared application state: `im-app/src/state.rs` (actions to commands,
  events to state), `action.rs`, `commands.rs` (slash commands, `Place` for
  suggestions), `worker.rs` (calls `Client`).
- completion of commands (terminal): `im-app/src/completion.rs`
  (`completion`, `Completion`) gives the choices for the end of the line
  from the registry and the state; a secret line gets none. Tab and
  Shift-Tab (`App::complete`, `Cycle` in `im-tui/src/view/mod.rs`) go
  through the matches of the argument; `suggestion_lines` in
  `view/frame.rs` shows the usage and the matches. a new command or a new
  fixed word needs its choices in `arguments`. tests:
  `im-app/tests/completion.rs`, `im-tui/tests/screen.rs`
  (`the_usage_of_a_command_stays_while_its_arguments_are_typed`,
  `the_match_of_the_line_stays_in_the_list`), `im-tui/tests/keys.rs`
  (`tab_and_shift_tab_complete`), and `im-tui/src/app.rs`
  (`tab_goes_through_the_matches_of_each_argument`).
- the look of an own name: `name_hint` in `im-gui/src/views/mod.rs` draws
  `NameHint` (`model/members.rs`) smaller and grey, with `⚠` first when
  another member uses the same name; "(you)" has the color of a link. the
  line of the names in a bubble is cut with an ellipsis, the own name
  first; the member list shows both whole. the limits are `MAX_OWN_NAME`
  (128 bytes, also an alias) and `MAX_DEVICE_NAME` (32) in
  `im-core/src/group/extension.rs`; the native iOS pages use
  `ImOwnNameBytes` (`LimitedField.h`), and
  `the_ios_pages_have_the_name_limit_of_the_core` compares the two. an own
  name that is the same as the shown name is left out when no other member
  uses it (`own_name_beside`,
  `an_own_name_equal_to_the_shown_name_is_left_out`). the terminal writes
  `~Ann` or `~Ann!` (`member_hint` in `im-app/src/text.rs`). tests:
  `long_names_take_one_line_of_the_bubble`,
  `a_full_own_name_reaches_the_others`,
  `a_full_cyrillic_name_fits_and_a_device_name_is_shorter`,
  `a_long_alias_leaves_the_role_in_the_member_panel`,
  `an_own_name_is_smaller_than_the_shown_name`,
  `member_hint_marks_a_clash`, and
  `an_own_name_is_a_grey_hint_after_the_local_name`.
- a sent text shows at once: `AppState::send` clears the composer and adds
  the text to its chat as a queued own message (`WaitingSend`, ID
  `waiting-N`); each new snapshot keeps it until `Event::Sent` comes, and
  `Event::SendFailed` (the worker maps a failed `Command::Send` to it)
  takes the text back to the composer. a snapshot that fails after the text
  is in the outbox gives `Event::SendStored` (`Event::PreviewStored` on
  iOS), not a failed send: the row stays queued until the next snapshot, so
  that the person does not send the text twice. a send does not wait for
  another action or a sync of the worker. tests: `im-app/tests/state.rs`
  (`a_sent_text_shows_at_once_and_clears_the_composer`,
  `a_sync_update_keeps_the_waiting_text`,
  `the_confirmed_text_takes_the_place_of_the_waiting_one`,
  `a_failed_send_takes_the_text_back_to_the_composer`,
  `a_second_send_goes_at_once`,
  `a_stored_send_stays_queued_and_goes_with_the_next_snapshot`,
  `a_stored_phone_send_is_not_failed`) and `im-app/src/worker.rs`
  (`a_failed_snapshot_after_a_send_is_not_a_failed_send`).
- a message goes without the spaces and empty lines at its ends (`send` in
  `state.rs`; the terminal, the GUI, and iOS use it). tests:
  `a_send_drops_spaces_and_empty_lines_at_both_ends`,
  `a_code_with_outer_spaces_goes_after_one_confirm`.
- ordered profile lock: [session.rs](../crates/im-app/src/session.rs) hides
  state and cancels network waits. the worker saves pending writes before
  closing the vault. the session discards late events until
  acknowledgement. tests cover stale events, encrypted draft recovery, and
  vault closure during a stalled TLS handshake.
- mailbox errors: [worker.rs](../crates/im-app/src/worker.rs) maps
  transport failures to a fixed connection message during setup. debug
  diagnostics for a request use its kind and the underlying transport
  error.
- code warning of the composer: `commands.rs` (`secret_kind`,
  `code_warning`, `find_code`) reads each word that starts with `tnom:`,
  `imv1:`, or `ims1:`, also inside a sentence, by its magic (`code_magic`,
  `family_of` in `im-core/src/codes.rs`). `SecretKind::ChatCode` (a contact
  or group code with no right, or a damaged `tnom:` word of 64 or more
  characters) and `SecretKind::RightCode` (a personal invitation, a
  voucher, a server code) go into a chat after a confirm;
  `SecretKind::LinkCode` is refused (`LINK_CODE_REFUSED`). the confirm is
  `ViewState.code_confirm` in `state.rs` (`waits_for_confirm`): a second
  send of the same text sends it; an edit, Esc (`ClosePanel`),
  `CancelCodeSend`, or a chat change drops it; it holds the chat ID and the
  exact text. a word starts a code after any character that is not
  base64url (a quote, a bracket, a backtick, a colon). a one-line command
  with a code is refused (`COMMAND_CODE_REFUSED`). a text with a code is
  never stored as a draft or kept for Up. terminal: the warning lines above
  the composer (`view/frame.rs`, `confirm_lines`). GUI: the sheet "Send a
  code?" with Send, "Join this code" (opens "Enter a code" with the code),
  and Cancel (`views/composer.rs`); the sheet is a `Layer::Dialog`
  (`views/shell_keys.rs`), so Esc closes it, and Enter in the field under
  it does nothing.
- the texts of the warning (`code_warning` in `commands.rs`): a chat code
  (direct or group code with no right): "This is an invitation code. Send
  it to CHAT?" (for a group: "to the N members of CHAT"); a right code (a
  personal invitation, a voucher, a server code): "This code gives access
  to your server. Anyone in CHAT can use it first. Send it?" (for a group:
  "the N members of CHAT"); a device link code is always refused: "This is
  a device link code. Use it on your new device."; a slash command with a
  code is refused: "A command cannot carry a code; use /join CODE".
  confirm: in the terminal a second Enter sends the same text; in the GUI
  only the Send button of the sheet sends; Esc, an edit, or a chat switch
  cancels.
- setting `code-warning` (default on): `State.code_warning` in the vault
  (serde default true), `Client::set_code_warning`,
  `Snapshot.code_warning`. terminal: `/set` lists the settings,
  `/set code-warning on|off` changes it (example: `/set code-warning off`).
  GUI: the switch "Warn before a code goes into a chat" in the Settings
  window (`views/devices.rs`). with the setting off, a chat code and a
  right code go at once; a link code is still refused. tests:
  `im-app/tests/commands.rs` (`a_bare_code_of_any_*`,
  `a_group_code_is_a_chat_code`, `a_personal_code_is_a_right_code`,
  `a_voucher_is_a_right_code`, `a_real_code_inside_a_sentence_is_a_secret`,
  `set_shows_or_changes_the_code_warning`,
  `a_command_line_with_a_code_is_refused`,
  `a_code_after_a_quote_a_bracket_or_a_colon_is_seen`),
  `im-app/tests/state.rs` (`a_code_in_a_chat_waits_for_a_confirm`,
  `an_edit_clears_the_confirm`, `with_the_warning_off_a_code_goes_at_once`,
  and the others of task 10), `im-gui/src/model/composer.rs`,
  `im-gui/src/views/shell.rs` (`a_pasted_code_stays_*`,
  `send_in_the_code_sheet_sends_the_code`,
  `esc_closes_the_code_sheet_and_enter_under_it_sends_nothing`),
  `im-gui/src/views/devices.rs`
  (`the_code_warning_switch_turns_the_warning_off`),
  `im-tui/tests/screen.rs` (`a_code_line_shows_the_warning`),
  `im-core/src/client/state.rs`
  (`an_old_state_loads_with_the_code_warning_on`).
- terminal: `im-tui/src/{app,keys}.rs`, views in `im-tui/src/view/`.
- macOS GUI (GPUI): models in `im-gui/src/model/` (pure, unit tests), views
  in `im-gui/src/views/`. group Info: `views/group_info.rs`; chat Info:
  `views/info.rs`.
- a note only with a link code: `CodePreview::Group { at_once }` is true
  for a one-time code; the GUI join sheet shows no note field for it,
  `Action::Join` with a note fails with `JoinProblem::NoNoteAtOnce`, and
  `join_with_note` refuses it before any request. tests: `contact.rs`
  `a_once_code_previews_at_once`, `im-app/tests/state.rs`
  `a_note_with_an_at_once_code_is_refused`, `new_chat.rs`
  `the_join_sheet_has_no_note_for_an_at_once_code`,
  `a_hidden_note_is_not_sent` (a note typed for a link code is dropped when
  the code changes to a one-time code), `groups.rs`
  `join_with_note_refuses_an_at_once_code`.
- voucher in an open profile: `preview_code` reads a voucher as
  `CodePreview::Voucher { server }`; `Action::Join` of a voucher sends
  `Command::Redeem` (`Client::redeem`, which adds a new gateway when
  needed), so the GUI "Enter a code" and the terminal `/join` take a
  voucher ("A voucher for SERVER"). tests: `im-core/tests/contact.rs`
  `a_voucher_is_previewed_as_a_voucher`, `im-app/tests/state.rs`
  `a_voucher_in_join_redeems`, `a_typed_join_of_a_voucher_names_it_first`;
  the redeem itself: `access.rs`
  `an_enrolled_profile_gets_a_registration_by_a_voucher`.
- GUI "+" menu: "Invitation with access" is off with "Checking the
  invitations left…" until the worker read the balance of the sole eligible
  server; with multiple servers, the form chooses the target, so it does
  not go on and then off (`access_invitation` in `model/members.rs`); an
  action that spends an invitation drops the kept balance, and the worker
  reads it again in the next sync, not an hour later (`balance_dropped` in
  `im-app/src/worker.rs`, test `a_dropped_balance_is_read_again`); a reason
  line of a menu wraps in 300 px (`MENU_TEXT_WIDTH` in `views/mod.rs`).
  tests: `the_access_choice_is_off_at_zero_balance`,
  `a_long_reason_in_the_menu_wraps`.
- GUI invitation sheet: the QR module is 2 to 4 px from the free width of
  the sheet (`module_size` in `views/new_chat.rs`); Copy and Close are
  above the QR code, and the sheet scrolls in a low window. on iOS, the
  invitation and device-link sheets use the system font for code text.
  tests: `the_module_fits_the_free_width`,
  `the_copy_button_stays_in_a_narrow_window`.
- GUI Enter: each field runs the main button of its screen; the Status
  sheet closes on Enter (`views/shell_keys.rs`, `status_open`). tests send
  a real key event: `root.rs` `enter_in_the_password_field_unlocks`,
  `enter_unlocks_after_a_cancelled_touch_id`,
  `enter_unlocks_again_after_a_wrong_password`; `group_info.rs`
  `enter_saves_the_group_title`; `shell.rs`
  `enter_closes_the_status_sheet`.
- GUI chat order: [list model](../crates/im-gui/src/model/chats.rs) sorts
  by newest message timestamp. group events do not move the chat. ties keep
  snapshot order, and empty chats come last. the list cursor stays with its
  chat across refresh, and navigation uses the same order.
- iOS chat entry: [the list][ios-views-sidebar-rs] highlights the tapped
  row for 90 ms before opening the chat.
  [shell](../crates/im-gui/src/views/shell.rs) slides the chat in from the
  right over the list and respects Reduce Motion. shell tests exercise tap
  feedback, list selection, and back navigation. the initial phone list
  also sets List navigation mode before its first selection;
  `first_phone_chat_open_slides_from_the_initial_list` covers that path.
  phone Info puts the full endpoint above its invitation limit;
  `phone_server_address_has_its_own_wrapping_line` checks narrow layout,
  and `phone_server_details_distinguish_missing_limit_from_no_access`
  checks missing balance, known balance and registration. pending direct
  chats explain that the other person must open the app. phone Info keeps
  Verify visible but disabled until setup is ready;
  `phone_pending_verify_explains_wait_and_enables_after_connection` checks
  the explanation, blocked activation, and automatic enablement.
- GUI chat menu (Rename…, Reset Name, Leave): `model/chat_menu.rs`,
  `views/chat_menu.rs`; the rename sheet is in `views/info.rs`.
- GUI member menu from a sender name, and the member sheet:
  `model/members.rs` (`sender_member`, `member_header`), `views/feed.rs`
  (`FeedEvent`), `views/group_info.rs`.
- GUI date pill while the feed scrolls: `model/feed.rs` (`top_date`),
  `views/feed.rs` (`DATE_PILL`, `jumping`).
- the macOS app name: "Trust No One" (`brand::APP_NAME`). Cmd-Tab, the
  Dock, and the menu bar take it from the app bundle (`CFBundleName` in
  `crates/im-gui/Info.plist`, bundle id `org.tnom.gui`);
  `scripts/sign-gui.sh` makes the bundle `target/debug/Trust No One.app`
  for `cargo run`. the window title has the profile after a comma ("Trust
  No One, work", `app_name` in `platform/mod.rs`). tests:
  `the_app_name_has_the_profile_name`, `the_bundle_keys_match_the_brand`,
  `scripts/tests/sign-gui-cleans.sh`.
- GUI About window (app menu "About NAME"): `views/about.rs`
  (`version_text`, `AboutSheet`); the build hash `IM_BUILD` comes from
  `im-gui/build.rs`. `tnom --version` shows `IM_COMMIT` (`im-cli`).
- live check of the GUI with real data: `tools/gui-stand/` (see its
  README); headless screenshots, no screen permission.
- iOS input experiment: the [standalone probe][ios-input-probe] is retired.
  current keyboard, composer, and handoff checks use the production
  prepared backend and native host; see the iOS checks below.
- iOS client: [iOS host][ios-host] hosts the shared `im-gui` library.
  [main.m][ios-main-m] embeds GPUI in a single UIKit scene;
  [Info.plist][ios-info-plist] declares its lifecycle.
  [build.sh][ios-build-sh] compiles and [install.sh][ios-install-sh] signs
  and installs. local Apple team settings stay in ignored `Local.xcconfig`.
  phone policy and geometry: [mobile.rs][ios-src-mobile-rs],
  [mobile geometry][ios-model-mobile-geometry]; views adapt narrow
  navigation, Return, Send, touch actions, and scrolling sheets. packaging,
  lifecycle, and known limits are in [iOS client](ios.md). current
  unfinished work and checks: [iOS handover][ios-handover]. the iOS Home
  Screen shows Trust No One with [AppIcon][ios-launcher-icon].
- iOS startup activation: [UIKit host](../apps/ios/native/main.m) follows
  the window scene after asynchronous storage preparation. it accepts
  sceneDidBecomeActive before the application-wide state changes, while
  still rejecting inactive scenes and unavailable protected data. the
  [rendered-frame regression](../apps/ios/test-launch.py) checks cold
  launches and foreground return in a real simulator app.
- iOS local background notifications:
  [native controller](../apps/ios/native/Background.m) and
  [notice policy](../crates/im-gui/src/model/background.rs). Settings >
  Notifications is off by default. Enable keeps the unlocked profile in
  memory, gates the interface with device authentication, and allows
  BGAppRefreshTask sync with generic local alerts and no app-imposed start
  delay. iOS decides the launch time; runtime stays limited to 20 seconds.
  retained-screen authentication runs automatically once per background
  cycle. refusal waits for Unlock or Close profile; repeated scene-active
  callbacks and taps during an in-flight request do not rearm it. native
  regressions `testRejectedAuthenticationDoesNotRestartOnActiveCallbacks`
  and `testUnlockButtonRetriesButDoesNotRearmAnInFlightRequest` cover the
  prompt loop and explicit retry. the icon badge counts unread incoming
  messages and decreases on reading; disable clears it. badge updates reuse
  the existing poll, with no new timer or networking. native tests cover
  count changes, zero, off/locked gates, badge permission on enabled
  launch, and disablement cleanup. no APNs. pause/resume uses
  [session](../crates/im-app/src/session.rs) and
  [worker](../crates/im-app/src/worker.rs); a hidden interface cannot mark
  messages read. the phone list also blocks read markers for its hidden
  selected chat; opening that chat restores normal reading. regressions:
  `phone_list_does_not_mark_the_hidden_selected_chat_read`,
  `hidden_phone_main_does_not_block_reading_in_another_view`, and
  `phone_list_keeps_new_messages_unread_until_chat_open`. tests:
  `network_pause_keeps_the_profile_open`,
  `paused_worker_keeps_the_vault_and_fetches_after_resume`,
  `hidden_retained_interface_does_not_mark_messages_read`, notice policy
  tests, and
  [native tests](../apps/ios/tests/background/BackgroundTests.m). the owner
  confirmed background delivery and a badge update on a locked iPhone at
  `b78b3a3` on 2026-12-05, without reopening the app, after about five
  minutes of waiting. this is one live case, not an interval or energy
  guarantee. usage and exposure:
  [background notifications](ios.md#background-notifications).
- iOS text size: UIKit supplies the Dynamic Type sizes of body text,
  footnotes, subheadlines and headlines. [the Rust bridge][ios-host]
  updates the GPUI theme and phone layout sizes when they change. the chat
  feed and composer use the new sizes without restarting the app. the chat
  list updates virtual row sizes with the rendered text height. test:
  `phone_chat_rows_keep_room_when_system_text_sizes_change` in
  [sidebar.rs][ios-views-sidebar-rs].
- iOS back gesture: [UIKit host](../apps/ios/native/main.m) recognizes
  horizontal rightward swipes starting in the left 90 percent. drags that
  start in the message input or within a focused field and its selection
  handles stay with text editing. [shell navigation][ios-shell-keys] closes
  one layer or returns from the chat to the list and keeps the selection.
  the shell renders the real chat list behind the dragged chat and the real
  chat behind Info. the back button also slides the chat out to the right
  over the list. the shell view tests check the layer positions and back
  order.
- iOS list search: UIKit UISearchBar owns phone input, selection, marked
  text, and clear. Return opens the first result; the circular cross or Esc
  clears the filter and closes search. search replaces the header and
  ellipsis, as it does inside a chat. closing restores the header. the
  close button and ellipsis have the same size and right inset. the shared
  row padding also contains the native search frame. pull down at the top
  of the rows or tap Chats to reveal an initially hidden first list item.
  it shares the chats' scroll position and clips below the fixed header;
  the list viewport does not shrink. short lists keep enough scroll extent
  to hide it. native contacts go through the existing scroller and a drag
  cancels button activation. the header menu stays and no keyboard opens.
  tapping this system button gives standard press feedback and activates
  the UISearchBar in the header. ordinary scrolling reveals and hides the
  inactive row. Back/Esc hides it; header pull dismissal remains available
  for active search. scrolling elsewhere is unchanged. matching title text
  is highlighted, with a result count. server sections use aliases and keep
  Saved messages first, then recency within each server. tests:
  `phone_list_search_activation_and_header_pull_close`,
  `phone_search_reveal_scrolls_as_first_list_item`,
  `phone_closed_search_stays_hidden_after_viewport_grows`,
  `native_list_menu_hides_during_search`,
  `testNativeSearchReplacesHeaderWithMatchingCloseButton`,
  `testSearchReplacesHeaderAndCloseRestoresMenu`,
  `testRevealedSearchKeepsHeaderAndWaitsForTap`,
  `testRevealedSearchWaitsForTapBeforeFocusing`, and the actual-app
  `testActualHostPullRevealsSearchWithoutKeyboard`;
  `phone_sections_keep_servers_separate_and_recency_inside`, and
  `phone_scroll_indicator_fades_after_scroll_stops`.
- iOS message search: the magnifying glass opens the search header. the
  query runs as the user types and selects its first hit. round outlined
  arrows move among hits and keep the keyboard open. Results shows snippets
  and jumps to a message. iOS search arrows, search close buttons, and back
  buttons in a chat and Info have 44-point touch targets. the feed uses an
  embedded down arrow on iOS to jump to the newest messages while keeping
  the keyboard open. message search keeps UTF-8 match bounds, and the GUI
  highlights the matched text after display filtering. iOS shows the
  current hit and the total. the cross closes the mode. on iOS, search
  match borders take priority over the focused message border. the iOS feed
  shows a local send preview for each press of Send. the worker confirms
  each encrypted outbox write and starts sync as soon as waiting local
  commands are handled. `phone_preview_is_saved_before_network_work` in
  [worker.rs](../crates/im-app/src/worker.rs) checks that two local writes
  finish without mailbox requests and remain after reopening the profile.
  it reports delivery before refreshing invitation balances. a local write
  failure leaves a failed bubble in the open session. a final refusal of a
  queued message keeps a failed status in the encrypted history.
- iOS chat actions:
  [header menu binding](../crates/im-gui/src/views/header_menu.rs) and
  [native adapter](../apps/ios/native/HeaderMenus.m) open native menus
  beside the two header ellipsis buttons. the list uses a circular ellipsis
  instead of plus. both headers use the same filled circular UIKit button
  with shared-theme colors and a standard primary-action UIMenu. UIKit owns
  press feedback and appearance restoration. there is no custom button
  subclass or separate menu anchor. tests include
  `testBothHeaderButtonsKeepPixelsAfterMenuDismissal`, which compares the
  button image after three open/dismiss cycles for each header.
  private-chat titles without a subtitle are vertically centered;
  `phone_private_title_is_centered_without_a_subtitle` covers the layout.
  tokens bind the current source bounds, chat, label, and permitted
  actions, with action-time revalidation. stable polls keep the token;
  navigation, lock, and changed rights invalidate it.
  [new_chat.rs][ios-views-new_chat-rs] routes Create group, Invite someone,
  Saved messages, Paste the code, and Settings. creation actions require
  server access. tests: `native_header_menu_*`,
  `native_list_menu_routes_settings_and_consumes_token`, native
  `HeaderMenusTests`, and `testHeader*` UI cases. fractional trigger bounds
  are checked by edge containment, not exact equality with an intersection;
  the regression `native_header_menu_accepts_contained_fractional_bounds`
  covers valid fractional positions and rejects a clipped source. supported
  iOS creation and personal invitation forms use native navigation. Invite
  someone puts Server first, with a separate checkmarked list and pinned
  identity above the keyboard. it preserves fields on inline error and uses
  the shared view/token-bound result; unsupported-native and desktop paths
  keep their existing forms. a successful creation opens the new group
  directly unless a chat was selected while waiting. the new group always
  appears in the list. the phone list uses the message feed's scroll bounce
  at its edges. Paste the code reads the clipboard in the action panel and
  imports a valid code. a group link opens a confirmation with an optional
  note. a tap outside dismisses the input sheet and its keyboard. iOS rows
  in [sidebar.rs][ios-views-sidebar-rs] highlight while pressed. iOS
  restores the chat list or the open chat from the encrypted profile.
  [chat menu model][ios-model-chat-menu-model] and
  [chat_menu.rs][ios-views-chat_menu-rs] route the phone chat actions
  through the native header menu. [header.rs][ios-views-header-rs] shows
  the ellipsis when actions are available. the ellipsis highlights while
  pressed. Info leads the menu and opens the same animated screen as the
  chat header. Invite opens its choices in a rounded centered sheet over
  the chat. tap outside or press Esc to close it. the rename forms open
  with the keyboard. Rename opens over the current screen. the new title
  shows locally once the pending group change is saved. tap a member row
  for details or hold it for its context menu. the Info panel keeps leave
  and delete confirmations.
- iOS app Settings uses [native navigation](../apps/ios/native/Settings.m)
  for Appearance, Connection, Notifications, and code warning. the
  [Devices child](../apps/ios/native/SettingsDevices.m) presents passwords,
  biometrics, QR output, SAS, removal, history, and transfers over the
  existing session. final actual-host acceptance remains. theme writes use
  [the serial writer](../crates/im-gui/src/model/preferences.rs), with
  completion before selection changes. the same writer owns iOS identity
  preference updates. tests: `model::preferences::tests`, Settings native
  contract/UI tests, and
  `settings_connection_does_not_confirm_old_health_after_resume`.
  independent bridge ownership keeps choices available during another
  settings operation. `native_bridge_failure_consumes_its_ahead_ticket`
  checks error cleanup. [appearance.rs][ios-views-appearance-rs] supplies
  the shared palette and per-chat overrides. the encrypted appearance
  record keeps an automatic circle color for each chat on this device. the
  worker loads this record at unlock, before the chat screen opens or the
  first network sync starts. chats choose a least-used color. only a
  per-chat choice overrides it. chat Settings also holds the local name,
  the shared group title for members with the edit right, and admin rights
  for the group owner. chat Settings sheets open in the center, scroll
  inside, and close on a downward swipe on the handle or a tap outside. a
  view test checks scrolling and both ways to dismiss in a short viewport.
  the phone uses shared pill buttons and fields from
  [mod.rs][ios-views-mod-rs]. the app state previews color changes
  immediately and retains the latest choice while the worker saves earlier
  changes. tests cover a failed save, reopening the profile, and resetting
  to the inherited color. the composer and search share the phone field
  style with a focus ring. a GUI test checks composer and Send height.
- iOS sheet dismissal: [mod.rs][ios-views-mod-rs] places the close cross in
  the title row. chat Settings fades in and out at the center and keeps the
  title row visible while the content scrolls. the Info back button and
  swipe share the rightward exit animation.
- successful profile unlock opens the chat view without a notice. unlock
  failures still show their error.
- iOS biometric lifecycle: the password screen has a switch for future
  biometric unlock. [root.rs][ios-root] records the opt-in after the
  Keychain accepts the password. a GUI test covers success and failure. the
  scene gates Keychain reads and cancels them on background or
  protected-data loss. the [native adapter](../apps/ios/native/Platform.m)
  blocks resume from the lock notification until data becomes available. on
  unlock, one biometric evaluation gates a noninteractive Keychain read. a
  refusal offers password entry and keeps the existing item. native tests
  cover rejection and an active callback during lock.
- iOS keyboard: [backend preparation](../apps/ios/prepare.py) routes the
  software Return key to GPUI. the UIKit window forwards hardware Return
  from focused fields. in New group, Return submits the title as Create
  does. a view test checks validation and a single submission. the UIKit
  window forwards Esc and Cmd-Enter to [shell_keys.rs][ios-shell-keys]. Esc
  closes the top layer or animates back to the previous screen. in the
  message field, Enter inserts a line break and Cmd-Enter sends. shell
  tests: `phone_escape_steps_back_through_info_and_chat`,
  `phone_escape_animates_the_chat_back_to_the_list`, and
  `phone_return_inserts_a_line_and_command_return_sends`. the host also
  sends cursor and selection keys to the focused text field. the shell
  leaves those keys to the input, covered by
  `phone_cursor_keys_stay_in_the_message_field`.
- iOS keyboard trackpad: [floating cursor][ios-floating-cursor] forwards
  the software keyboard gesture to the focused GPUI field. horizontal
  movement crosses characters and vertical movement crosses lines.
- iOS feed keyboard dismissal: [feed.rs][ios-views-feed-rs] emits
  `FeedEvent::DismissKeyboard` for phone feed taps, including empty space;
  [shell.rs][ios-views-shell-rs] requests native dismissal. menus and
  dialogs retain their own interaction. shell tests:
  `phone_feed_tap_leaves_input_and_keeps_draft`,
  `phone_message_tap_dismisses_once_and_keeps_draft`,
  `desktop_feed_tap_does_not_request_keyboard_dismissal`. the feed test
  `phone_newest_jumps_without_dismissing_the_keyboard` covers the arrow.
- iOS password input: [native adapter](../apps/ios/native/Platform.m)
  replaces the hidden UIKit input on secure/ordinary mode changes.
  [backend preparation](../apps/ios/prepare.py) provides the pointer
  handoff; repeated typing keeps the same input.
  [UIKit tests][ios-input-tests] cover ordinary input, password-to-message
  input, and return to password entry, and showing a password field without
  typing. the UIKit host substitutes GPUI pointer ownership. the separate
  [handoff test][ios-handoff-test] compiles the exact
  [production helper](../apps/ios/input_handoff.rs) with the real
  Objective-C runtime and checks ABI and object lifetimes.

[ios-launcher-icon]: ../apps/ios/native/Assets.xcassets/AppIcon.appiconset/AppIcon.png
[ios-shell-keys]: ../crates/im-gui/src/views/shell_keys.rs
[ios-floating-cursor]: ../apps/ios/floating_cursor.rs
[ios-input-tests]: ../apps/ios/tests/InputTests.swift
[ios-handoff-test]: ../apps/ios/tests/handoff/Cargo.toml
[ios-input-probe]: ../tools/ios-input-spike/README.md
[ios-host]: ../apps/ios/AGENTS.md
[ios-main-m]: ../apps/ios/native/main.m
[ios-info-plist]: ../apps/ios/native/Info.plist
[ios-build-sh]: ../apps/ios/build.sh
[ios-install-sh]: ../apps/ios/install.sh
[ios-src-mobile-rs]: ../crates/im-gui/src/mobile.rs
[ios-model-mobile-geometry]: ../crates/im-gui/src/model/mobile.rs
[ios-views-new_chat-rs]: ../crates/im-gui/src/views/new_chat.rs
[ios-views-sidebar-rs]: ../crates/im-gui/src/views/sidebar.rs
[ios-views-chat_menu-rs]: ../crates/im-gui/src/views/chat_menu.rs
[ios-views-header-rs]: ../crates/im-gui/src/views/header.rs
[ios-views-devices-rs]: ../crates/im-gui/src/views/devices.rs
[ios-views-appearance-rs]: ../crates/im-gui/src/views/appearance.rs
[ios-views-mod-rs]: ../crates/im-gui/src/views/mod.rs
[ios-views-feed-rs]: ../crates/im-gui/src/views/feed.rs
[ios-views-shell-rs]: ../crates/im-gui/src/views/shell.rs
[ios-model-chat-menu-model]: ../crates/im-gui/src/model/chat_menu.rs
[ios-root]: ../crates/im-gui/src/views/root.rs

## tokens and paid logs (client)

- `im-core/src/client/tokens.rs`:
  `Client::{pay, settle, refill, refresh_keys, create_log}`. `create_log`
  pays with the first chat token of the gateway stock, or with the
  enrollment when there is no registration; `State::access` is the check
  that a gateway has a way to pay. a log paid by a token sends
  `create_join_box` with no payment (`box_payment`); the chat (`Chat.paid`)
  and the self group (`OwnDevices.paid`) keep the flag.
- the stock, the batch size, the keys seen, and the last checked list are
  in `Gateway` (`client/gateway.rs`: `chat`, `batch`, `keys`, `list`).
  `Client.dry` and `Client.keyed` (in memory) hold the gateways that
  refused the smallest batch and the gateways whose list was read in this
  process. `sync` calls `refresh_due` when the clock is past the end of the
  current chat key.
- rules: refill under 10 tokens; the batch size comes from `token_keys`;
  `quota` halves the batch; a token stays until the server answers; a list
  with a bad signature or a public key that does not hash to its ID is
  `Problem::Invalid`; `Problem::ChatLimit` for a dry gateway.
- tests: `im-evidence/tests/access.rs`
  (`a_registered_gateway_pays_a_new_chat_with_a_token`,
  `a_lost_create_reply_does_not_spend_twice`,
  `an_empty_budget_stops_new_chats_with_a_clear_problem`,
  `the_rest_of_a_budget_is_used_with_smaller_batches`,
  `the_client_uses_the_batch_size_of_the_gateway`,
  `the_stock_refills_under_ten`, `tokens_of_an_old_key_are_exchanged`,
  `tokens_of_a_rotated_key_are_dropped_and_issued_again`,
  `a_key_that_does_not_hash_to_its_id_is_refused`,
  `a_list_with_a_bad_signature_is_refused`,
  `a_gateway_with_only_enrollment_still_works`,
  `a_linked_device_invites_to_a_group_that_a_token_paid`,
  `an_unavailable_create_keeps_the_token`,
  `an_exchange_with_one_spent_token_keeps_the_rest`,
  `four_dead_tokens_end_a_new_chat_with_a_clear_problem`,
  `a_failed_refill_leaves_a_small_stock_in_use`,
  `a_lost_redeem_reply_says_to_try_the_same_code`,
  `a_lost_redeem_reply_keeps_the_voucher_at_first_start`,
  `a_lost_redeem_reply_keeps_the_voucher_of_a_profile`,
  `a_pending_registration_is_taken_before_a_new_voucher_is_used`,
  `a_refused_voucher_leaves_no_pending_secret`,
  `a_lost_redeem_reply_with_no_budget_left_keeps_the_registration`); unit
  tests in `tokens.rs` and `gateway.rs`
  (`a_pending_secret_is_saved_and_loaded`,
  `a_state_with_no_pending_field_loads`,
  `a_pending_secret_alone_is_no_profile`). a failed refill uses the stock
  when it has tokens; a halt in the refill gives the enrollment, else
  `NoAccess`; four refused tokens give `Problem::Invalid`; a `Redeem` with
  no reply gives `RedeemProblem::Lost`. the test module has
  `Fault::LoseCreateLogReply`, `Fault::IssueUnavailable`,
  `Fault::LoseRedeemReply`, `Fixture::register`, and
  `Fixture::reopen_tampered`.
- refund: `Client::refund` (`tokens.rs`), called by `delete_and_tell` in
  `client/group.rs` when a person deletes a chat. it sends `delete_log`
  with the manage token and one blinded element, and the finalized token
  goes to the stock. it runs only when the chat is `paid`, this device
  holds the manage token, the gateway has a registration and is not halted,
  the profile has one device in the chat, and nobody else reads the log: a
  direct chat in `Stage::Creating` or with `Problem::PeerLeft`, or a group
  with no other member. a `refunded` with a key that is not the current
  chat key is refused. the chat is deleted on this device first and the
  refund follows; a failed refund does not stop the delete. a device that
  learns of the delete from another own device sends no `delete_log`.
  tests: `im-evidence/tests/access.rs`
  (`deleting_an_unused_contact_gives_the_token_back`,
  `deleting_a_chat_after_the_peer_left_refunds`,
  `deleting_a_chat_while_the_peer_reads_refunds_nothing`,
  `leaving_a_live_group_keeps_the_log_and_refunds_nothing`,
  `deleting_a_group_with_no_other_member_refunds`,
  `a_chat_paid_by_enrollment_is_deleted_with_no_refund`,
  `a_failed_refund_still_deletes_the_chat`,
  `a_halted_gateway_gives_no_refund`,
  `the_chat_is_deleted_before_the_refund_request`);
  `Fault::DeleteLogUnavailable`.
- a new chat whose next request fails: `Client::drop_new_log`
  (`tokens.rs`), called by `create_contact_on` (`client.rs`), shares
  `delete_log` with `refund`. tests: `tests/access.rs`
  (`an_unavailable_join_box_costs_no_place`,
  `a_lost_join_post_reply_leaves_no_log_to_take_back`);
  `Fault::CreateJoinBoxUnavailable`. a joiner makes no log, so `join` never
  calls it.

## first start by a code (client)

- `im-core/src/client.rs`: `Client::initialize_from_code`,
  `Client::ensure_self`, `Snapshot.has_self`, `ChatView.can_create`;
  `im-core/src/client/gateway.rs`:
  `State::{self_gateway, self_group_gateway, has_self}`,
  `OwnDevices.gateway`, `AccessProblem`. a contact code or a group code
  starts a profile with the gateway of the code, no secret, and no self
  group. `join` runs at once. a link code or a voucher gives
  `JoinProblem::Invalid`.
- rules: the self group lives on the gateway with the lowest `GatewayId`
  that has a registration or an enrollment when the group is made; the
  gateway is then stored in `OwnDevices.gateway` and never moves.
  `create_self` fails with the no-access text when there is none; each
  action that makes a log (new contact, new group, invitation or link,
  device link) fails the same way, and an approval in an existing box
  works. `redeem` calls `ensure_self`; a gateway marked `self_wanted` by a
  voucher gets a retry in each sync. a definite refusal (an answer of the
  server, a `JoinProblem`, a client problem) removes the chat of the try,
  so the vault is no profile and setup resumes; a try with no answer keeps
  the attempt (a group join is a chat); a finished profile is not
  overwritten.
- screens: `im-app/src/worker.rs` (`Start::Code`, `CodeInput`),
  `im-app/src/onboard.rs` (`is_chat_code`, `NO_SELF_DEVICES`;
  `im-core/src/group/contact.rs` `is_chat_code` reads the magic with
  `ContactCode::read`, so it takes each contact or group form that the
  reader takes), `im-tui/src/setup.rs` (the first-start form takes the code
  and hides it), `im-gui/src/model/unlock.rs` and `views/onboarding.rs`
  (the field takes the code), `model/banners.rs` (no bar for a profile with
  no access; the text shows only at the actions that are off),
  `model/members.rs` (`Sections.no_access`: the invite section is off, the
  requests stay), `views/group_info.rs`, `views/devices.rs` (no self group:
  the devices text, no link button). tests:
  `onboard::a_chat_code_is_found_by_its_magic`,
  `setup::the_first_start_takes_a_group_code`,
  `unlock::a_group_code_starts_a_profile_with_one_chat`,
  `banners::no_access_shows_no_banner`,
  `members::a_chat_with_no_access_has_no_invite_action`,
  `new_chat::with_no_self_group_new_contact_and_group_are_off`,
  `worker::a_refused_chat_code_reports_its_reason`,
  `contact::chat_code_tests`,
  `state::a_profile_with_no_self_group_answers_the_no_access_text`. a
  refused chat code reaches the form as `UnlockFailure::Code`; the
  no-access text shows only at the actions that are off.
- tests: `im-evidence/tests/access.rs`
  (`a_profile_starts_from_a_group_link_alone`,
  `a_profile_starts_from_a_contact_code_alone`,
  `a_later_voucher_makes_the_self_group`,
  `a_code_of_another_type_starts_nothing`,
  `a_refused_code_leaves_no_profile_and_a_good_code_then_works`,
  `a_server_refusal_of_a_group_post_leaves_no_profile`,
  `a_lost_group_post_reply_keeps_the_attempt`,
  `a_finished_profile_is_not_overwritten_by_a_code`,
  `the_self_group_stays_on_its_gateway_after_a_voucher_on_a_lower_one`,
  `a_voucher_on_another_gateway_lets_a_code_start_make_logs`,
  `a_sync_makes_the_self_group_that_a_first_try_missed`,
  `a_code_start_that_leaves_its_only_chat_has_no_access`,
  `a_chat_of_a_linked_device_lands_on_the_self_gateway`),
  `im-evidence/tests/groups.rs`
  (`an_admin_with_no_access_approves_but_makes_no_link`).

## key consistency (client)

- `client/keycheck.rs`: `check_list` for a list from the gateway and
  `check_told` for a list from a peer. one function holds each check of a
  list: signature with the pin, one public key for each listed key that
  hashes to its ID (`BadKey`), the held list and `told` (`KeySplit`).
  `read_keys` in `client/tokens.rs` only reads the reply and the batch
  size. a bad list in a voucher path leaves no halt: `redeem_voucher`
  checks a copy of the gateway and gives `Problem::Invalid`.
- `Gateway.told`, `Halt.lists` (`client/gateway.rs`), `Chat.keys_sent` and
  `App::Keys` (`client/state.rs`). the record is queued in `queue_keys` and
  read in `receive` (`client/sync.rs`) and `receive_group`
  (`client/group.rs`). `refresh_told` reads the list of a gateway with a
  `told` list once in a sync.
- a halted gateway: `pay` gives `NoAccess` (an enrollment still pays),
  `refill`, `exchange_old`, and `refresh_keys` stop.
  `Client::resume_gateway` and `Command::ResumeGateway` lift it.
- tests: unit tests in `keycheck.rs`; `tests/access.rs`
  (`peers_tell_their_list_in_the_chat`,
  `a_split_key_halts_only_its_gateway`,
  `a_person_can_resume_a_halted_gateway`,
  `a_turnover_makes_a_new_keys_record` (an emergency turnover; bob's sync
  reads the list once because alice told it),
  `a_key_that_does_not_hash_to_its_id_is_refused`,
  `a_list_with_a_bad_signature_is_refused`). support:
  `Fixture::voucher_client_replacing`.

## redeem a voucher (client)

- `Client::redeem(code)` (`client.rs`) uses a `tnom:` code (`IMVCH002`; the
  old `imv1:` is read) (`im_wire::voucher::VoucherCode`) on the gateway
  with the pin of the code, or adds the gateway. it refuses a gateway with
  a registration (`RedeemProblem::Registered`) before any request. the work
  is `Client::redeem_voucher` in `client/tokens.rs`: it reads the key list
  with the same checks as `refresh_keys` (`read_keys`, `check_list`), makes
  a random 32-byte secret, blinds `batch` elements (one more for the self
  group when the gateway is the first one and `own` is none), sends
  `Redeem`, and checks the proof. before `Redeem` leaves, the secret is
  saved as `Gateway.pending` (with the gateway, if it is new); the
  registration, the keys, and the stock are saved with `pending` none in
  one transaction after the reply. a gateway with `pending` gets an `Issue`
  probe with it first (a good reply or `Quota`: the registration is ours;
  the right is not sent); `Conflict` gets one probe with the secret of the
  request; a refusal that shows that the server took nothing clears
  `pending`; a lost reply keeps it and gives `RedeemProblem::Lost`. the
  extra token pays the self group (`create_self`, `client/devices.rs`); a
  failure of that step does not fail the redeem. `Redeem` and the `Issue`
  probe go on a new connection (`Mailboxes::apart`, parameter `apart` of
  `redeem_voucher`) for `redeem` and `redeem_right`; the first start keeps
  the shared one. test: `im-evidence/tests/access.rs`
  (`redeem_of_a_right_never_shares_a_connection`).
- `Client::initialize_with_voucher(vault, connector, code)` makes a new
  profile from a voucher with the same `redeem_voucher`. it saves the state
  with `pending` before the request. a vault that holds an unfinished state
  (`State::unfinished`: no registration or enrollment on any gateway) with
  the pin of the code goes on from it, with the probe; one with another pin
  starts again and drops the old `pending`; a profile is refused. a refused
  code leaves a state with no `pending` and no registration, which
  `Client::connection` reads as no profile. a start by another way over a
  half voucher state drops `pending` (no code for it).
- `RedeemProblem` (`Invalid`, `Used`, `Full`, `Registered`, `Lost`): a text
  that does not decode and `unauthorized` are `Invalid`, `conflict` is
  `Used`, `quota` is `Full`, and no reply is `Lost` (the same code can be
  tried again).
- `im-app`: `Start::Voucher(VoucherInput)`, `Command::Redeem { code }`;
  `onboard::{is_voucher_code, check_voucher_code}`. the first-start form of
  `tnom` (`im-tui/src/setup.rs`) takes a voucher as it takes `ims1:`. the
  screens of access are stage E.
- tests: `im-evidence/tests/access.rs`
  (`a_voucher_makes_a_profile_that_can_chat`,
  `a_used_voucher_leaves_no_registration`,
  `a_full_day_shows_try_again_tomorrow`,
  `the_self_group_costs_no_chat_token_of_the_batch`,
  `a_second_redeem_on_one_gateway_is_refused`,
  `an_enrolled_profile_gets_a_registration_by_a_voucher`,
  `a_damaged_code_is_invalid`); `im-tui/src/setup.rs`
  (`a_voucher_code_finishes_the_first_start_form`). the test module has
  `Fixture::{voucher, voucher_client, client_from_voucher}`.

## watch: notices of new records

- server: `Operation::Watch`, `Reply::Changed`, `WatchLog`,
  `MAX_WATCH_LOGS`, `MAX_WATCH_WAIT` in `im-wire`; the check `watch` and
  `take_written` in `im-server/src/lib.rs`, the feature `watch-v1`; the
  wait (`Notices`), the tasks, `--max-connections`, and `--idle-timeout` in
  `im-server/src/net.rs`, the runtime in `im-server/src/main.rs`
  (`run_async`, `NetArgs`). tests: `im-server/tests/watch.rs`,
  `im-server/tests/net.rs`, the unit test
  `a_write_between_check_and_wait_wakes`.
- client: `Client::watch_plan` (`WatchPlan`), `watch_mailbox` in
  `im-core/src/client/watch.rs`; the watcher threads in
  `im-app/src/watcher.rs`; the passes of the worker (`HEARTBEAT`,
  `POLL_EVERY`) in `im-app/src/worker.rs`. tests: the unit tests of
  `watcher.rs`; in `worker.rs` `an_idle_client_sends_no_fetch`,
  `a_text_wakes_the_peer_at_once`,
  `a_dropped_watch_reconnects_and_gets_the_record`,
  `an_old_server_is_polled`, `a_down_server_is_down_not_polled`,
  `an_open_contact_code_is_watched`,
  `a_down_server_does_not_make_a_pass_each_second`; in `im-evidence`
  `a_new_device_that_waits_for_its_welcome_is_polled`,
  `a_finished_link_leaves_no_device_polled` (`watch.rs`),
  `a_moving_history_keeps_both_devices_polled` (`history_move.rs`); the
  fixture in `im-evidence/tests/common/mod.rs` and
  `im-evidence/tests/watch.rs`.
- rules: a watched log is a ready chat log, a log whose code waits for a
  join, or the self log; a server that answers with no `watch-v1`, a join
  of this profile that waits for its answer, own work over several passes
  (a new device that waits for its welcome, a chat that moves to a new
  device, a move of history), and a watcher that waits to connect again
  keep the pass each second; a server that does not answer gets a pass
  after a pause of 1 s doubled up to 5 s, with a random part of up to a
  fifth (tests: `a_backoff_doubles_up_to_five_seconds_and_resets`,
  `a_lost_watcher_waits_at_most_six_seconds`,
  `a_server_back_after_eight_seconds_delivers_within_seven`,
  `a_worker_that_starts_with_the_server_down_reaches_it_within_seven`). a
  Tor that fails at once keeps these pauses too (tests:
  `a_tor_that_fails_at_once_makes_no_burst_of_passes`,
  `a_switch_to_a_tor_that_fails_at_once_makes_no_burst`). nothing is sent
  on a watch connection while its `watch` waits.

## release data: schema versions and samples

- the server: `SERVER_SCHEMA`, `migrate`, `NewerDatabase` in
  `im-server/src/schema.rs`; the check at start in `main.rs`
  (`newer_database`). a vault: `PROFILE_SCHEMA`, `SCHEMA_KEY`,
  `NewerProfile`, `Vault::upgrade` in `im-core/src/vault.rs`;
  `UnlockFailure::Newer` in `im-app/src/worker.rs`. an unknown operation:
  `handle_frame` and `net.rs` `parse`.
- the samples: `samples/<version>/` and `im-evidence/tests/samples.rs`
  (`make_samples`, `make_archive`, `samples_exist`,
  `each_sample_opens_and_syncs`,
  `each_stored_frame_parses_and_gets_a_reply`); the fixture
  `Fixture::open_server`, `set_server_clock_at`, `Client::set_clock_at`.
- tests: `im-server/tests/schema.rs`, the unit tests of `schema.rs` and
  `vault.rs`, `a_newer_database_stops_tnomd`,
  `unlock_of_a_newer_profile_reports_newer`,
  `handle_frame_answers_an_unknown_operation`,
  `an_unknown_operation_gets_invalid_and_the_connection_stays`.
- rules: [storage.md](storage.md) (the versions),
  [protocol.md](protocol.md) ("rules of protocol changes"),
  [release.md](release.md) ("release steps").

## server

- transfer log (stage 3c, part 2): `im-server/src/objects.rs`
  (`StoreSettings`, `append`, `remove_expired`), routes in
  `im-server/src/lib.rs` (`CreateLog` with `log_kind`, `Append`, `Objects`,
  the columns `kind` and `created`), the feature `transfer-v1`, and the
  wire forms `LogKind`, `Operation::Objects`, `Reply::Objects` in
  `im-wire`. the flags of `tnomd`: `StoreArgs` and `parse_size` in
  `im-server/src/main.rs` (`--transfer-log-bytes`, `--transfer-rate`,
  `--total-bytes`, `--transfer-total-bytes`, `--objects-endpoint`). tests:
  `im-server/tests/transfer.rs`, `im-wire` unit tests
  (`a_create_log_with_no_kind_has_the_old_form`), `main.rs` unit tests
  (`a_size_takes_its_unit`, `a_size_needs_a_unit`), `server_process.rs`
  (`store_flags_are_checked_at_start`,
  `help_shows_the_store_flags_with_their_defaults`).
- `im-server/src/lib.rs`: logs with read, write, and manage tokens, join
  boxes, records, deletion, enrollment. `main.rs` prints the server code
  `ims1:`. a join box takes 64 open requests (rows with no answer); tests:
  `tests/logs.rs` (`join_box_limits`,
  `answered_requests_do_not_fill_the_box`).
- access settings and flags of `tnomd` (`--chat-budget`, `--invite-*`,
  `--daily-registrations`, `--token-*`): `im-server/src/access.rs`
  (`AccessSettings::validate`), `main.rs` (`AccessArgs`). test:
  `tests/server_process.rs` (`access_flags_are_checked_at_start`).
- the access line: after a good redeem of a grant the core adds one local
  line to the chat of the ask, "You have access to SERVER now." and, in the
  delay, "You can invite from DATE." (`GroupEvent::Access`, written with
  the end of the grant in one transaction, so a retry adds none;
  `asks.rs`). `/access ask` for a server with a registration fails at once
  with the `HasAccess` text. dates come from `im-core/src/time.rs`. tests:
  `access.rs` `a_redeemed_grant_says_access_now`,
  `a_grant_that_cannot_be_used_shows_its_end_to_the_asker`; `names.rs`
  `the_access_line_has_its_text`; `state.rs`
  `an_ask_for_a_gateway_with_a_registration_is_refused_at_once`.
- the delay on the screens: `Client::balance` asks `invite_state` when the
  gateway names it, else `balance`; `GatewayView.invite_delayed` carries
  the flag. the flag ends at the end that the kept balance named
  (`delay_runs`, test `a_delay_ends_at_its_time`). texts:
  `balance_text(balance, delayed)` gives "0 left, you can invite from
  DATE"; the off "Invitation with access" and an accept of an ask say "A
  new member can invite from DATE". tests: `access.rs`
  `a_right_registration_reads_its_delay`,
  `a_gateway_without_invite_state_gets_no_such_request`; `views.rs`
  `the_balance_text_names_the_delay`; `members.rs`
  `the_off_reason_names_the_delay`; `state.rs`
  `accept_in_the_delay_names_its_end`.
- `invite_state` (stage E): the balance and `delayed` of a registration;
  the column `registrations.delay_until` is set by the redeem of an
  invitation right. code: `im-server/src/access.rs` (`invite_state`,
  `create_tables`), `im-wire` (`Operation::InviteState`,
  `Reply::InviteState`, `features::INVITE_STATE`). tests:
  `im-server/tests/access.rs`
  `invite_state_tells_the_delay_of_a_right_registration`, unit
  `an_old_table_gets_delay_until`, `im-wire`
  `invite_state_has_its_json_form`.
- `make_right` and `balance` (stage C, part 3): `Operation::MakeRight`
  spends one `invite` token and stores a right with `rights.expires_at` (at
  most 30 days, else `invalid`; a known hash is `conflict`);
  `Operation::Balance` gives `Reply::Balance {invite, next_at}` from
  `refilled`, and changes nothing. `redeem` of an ended right gives
  `expired`; `sweep_rights` deletes unspent ended rights when a log is
  made. code: `im-server/src/access.rs` (`make_right`, `balance`,
  `use_right`, `sweep_rights`). tests: `im-server/tests/access.rs`
  (`an_invite_token_makes_a_right_once`,
  `a_right_of_an_invite_registers_with_the_delay`,
  `an_expired_right_is_refused_and_deleted`,
  `a_right_over_thirty_days_is_invalid`,
  `balance_shows_the_refill_and_the_delay`, `balance_changes_nothing`).
- the client makes and redeems a right (stage C, part 3):
  `im_wire::AccessRight` (`encode_bytes`, `decode_bytes`), in
  `im-wire/src/voucher.rs`. `Client::make_right(gateway, life)` issues one
  `invite` token when the stock `Gateway.invite` is empty (on a connection
  of its own, `Mailboxes::apart`), saves the secret, the end, and the life
  in `Gateway.rights`, then sends `MakeRight` on a connection of its own
  (no connection carries it and a request with the registration secret); a
  right of another life that an earlier call left is settled first and kept
  for a call of its life; `Client::balance` and `Client::refresh_balance`
  read `Balance` (kept in memory, read again after an hour);
  `GatewayView.invite_balance` shows it; `Client::redeem_right` finds or
  adds the gateway by the pin, checks the key IDs of the right
  (`keycheck::named_split`: a key of the same kind and period start with
  another ID is a split and stops this redeem with `RedeemProblem::Split`,
  with no halt saved; a named key that left the list, or a newer key, is
  none), then runs the redeem of a voucher (`Client::redeem_on`). both need
  the features `make_right` and `balance` (`Client::need_feature`, else
  `Problem::Upgrade`). `PERSONAL_LIFE` is 24 hours and `GRANT_LIFE` is 7
  days (`client/tokens.rs`). tests: `im-wire` lib
  (`a_right_reads_back_in_the_fixed_layout`), `client/keycheck.rs`
  (`a_newer_key_beside_the_named_one_is_no_split`,
  `a_named_key_that_left_the_list_is_no_split`,
  `another_key_of_the_same_period_is_a_split`), `client/gateway.rs`
  (`a_state_with_no_invite_fields_loads`), `im-evidence/tests/access.rs`
  (`a_right_registers_a_new_profile_on_a_second_gateway`,
  `a_right_with_a_split_key_is_not_redeemed`,
  `a_newer_key_than_the_right_names_is_not_a_split`,
  `a_restart_before_make_right_sends_the_same_hash`,
  `the_balance_comes_from_the_gateway`,
  `a_gateway_without_the_feature_needs_an_upgrade`,
  `a_right_after_a_turnover_of_keys_is_redeemed`,
  `a_lost_right_of_one_life_is_kept_for_a_call_of_that_life`,
  `make_right_never_shares_a_connection_with_the_secret`).
- ask for access inside a chat (stage C, part 4):
  `crates/im-core/src/client/asks.rs` (`Ask`, `AskSecret`, `AskEnd`,
  `AskView`, `receive`, `tidy`, `drop_unsent`,
  `Client::{ask_access, offer_access, answer_ask, cancel_ask, sync_asks}`),
  the `App` records `access_ask`, `access_offer`, `access_grant`,
  `access_refuse`, and `access_cancel` and `Chat.asks` in
  `client/state.rs`, the receive arms in `client/sync.rs` and
  `client/group.rs`, `ChatView.asks` in `client.rs`. the grant is HPKE
  (`seal_grant`, `open_grant` in `group/link_code.rs`, info
  `im-access-grant-v1`, aad the leaf of the asking device); the open
  functions of `chat_crypto` give the leaf of the sender. the grant waits
  in the outbox (`Purpose::AccessGrant`) next to its right
  (`MakingRight.ask`, `Client::{begin_grant, settle_grant}` in
  `tokens.rs`); `flush` sends `make_right` first and seals the record once.
  an ask to a person with no `access-v1` gives `AccessProblem::OldPeer`. an
  ask for a gateway where the asker has a registration gives
  `AccessProblem::HasAccess` at once, and nothing is sent (test
  `an_ask_for_a_gateway_with_a_registration_is_refused`). rules:
  `docs/protocol.md` ("access asks"). tests: `client/asks.rs` (unit tests),
  `im-evidence/tests/access.rs`
  (`a_member_with_no_access_asks_and_gets_access`,
  `a_grant_opens_only_on_the_asking_device`,
  `a_refused_ask_ends_with_refused`, `an_ask_ends_after_seven_days`,
  `an_ask_ends_when_the_asked_person_leaves`,
  `one_ask_gets_one_grant_from_two_devices`,
  `a_grant_survives_a_restart_before_its_send`,
  `an_offer_in_a_direct_chat_names_another_gateway`,
  `a_grant_that_cannot_be_redeemed_stops_no_record`,
  `a_grant_with_no_invitation_left_is_refused_at_once`,
  `a_refused_make_right_opens_the_ask_again`); `Fault::RefuseMakeRight`. no
  invitation left gives `AccessProblem::NoBudget`. the screens are task 11.
- the `im-token` crate: VOPRF tokens (blind, issue with a proof, finalize,
  verify): `crates/im-token/src/lib.rs`.
- the access operations `token_keys`, `redeem`, `issue`, `exchange`, and
  `delete_log`: `im-server/src/access.rs`. tests: `tests/access.rs`. the
  keys turn over each period; the emergency turnover is
  `tnomd --rotate-token-keys` (`QueueService::rotate_token_keys`; test
  `a_rotation_ends_the_keys_and_the_old_tokens`).
- the signed key list: `token_keys` replies with a list of the token keys
  that the TLS key of the gateway signs, with a counter. the list, the
  signed bytes, and the check (`SignedKeyList::verify`):
  `im-wire/src/keylist.rs`; the signature (`sign_key_list`), the table
  `key_list`, and the counter: `im-server/src/access.rs`;
  `QueueService::set_identity`, which `tnomd` calls at start:
  `im-server/src/{lib,main}.rs`. tests: unit tests in `keylist.rs`;
  `tests/access.rs` (`token_keys_come_in_a_signed_list`,
  `the_counter_stays_while_the_keys_stay`,
  `a_turnover_and_a_rotation_raise_the_counter`,
  `token_keys_need_an_identity`). the in-process service of `im-evidence`
  has its own identity, and its pin is SHA-256 of its certificate
  (`Shared::sign_key_list`).
- the server accepts TLS 1.3 only: `im-net/src/tls.rs`.
- vouchers, `tnomd --voucher N`, code `tnom:` + `IMVCH002` in the envelope:
  `im-wire/src/voucher.rs`, `QueueService::add_vouchers`, `main.rs`
  (`vouchers`, `code_text`; `--qr` draws a QR code for each code). tests:
  `tests/server_process.rs` (`voucher_prints_codes_that_redeem_once`,
  `voucher_qr_prints_a_qr_for_each_code_and_needs_voucher`), `main.rs`
  (`voucher_qr_prints_a_qr_for_each_code`), `voucher.rs`
  (`a_code_reads_back`, `an_old_voucher_still_decodes`), `onboard.rs`
  (`an_im_voucher_is_no_chat_code_and_no_link_code`).
- statistics, `stats.json` each minute, `tnomd --stats`, warnings of the
  ceiling and the storage: `im-server/src/stats.rs`,
  `QueueService::{stats, publish_stats}`; dates, new logs, appends, and the
  totals of logs and records; schema step 2 (`im-server/src/schema.rs`).
  tests: `stats.rs` (`an_old_stats_file_reads`, `the_print_has_labels`),
  `schema.rs` (`version_1_gets_the_traffic_columns`), `tests/transfer.rs`
  (`stats_count_logs_records_and_activity`), `tests/access.rs`
  (`a_full_ceiling_logs_a_warning`), `samples.rs` (`has_traffic_columns`),
  `tests/server_process.rs` (`stats_file_has_mode_0600_and_no_person_data`,
  `stats_command_needs_no_password`).
- `tnomd --setup` with no terminal (`serve` in `im-server/src/main.rs`): it
  makes the profile and serves, shows no secret, and writes on standard
  error where the profile is and that `--show-enrollment` shows the secret.
  tests: `server_process.rs`
  `setup_with_no_terminal_makes_the_profile_and_serves`,
  `setup_with_no_terminal_on_an_existing_profile_changes_nothing`.
- password sources of `tnomd`: `--password-fd`, `--password-file` or
  `TNOMD_PASSWORD_FILE`, `$CREDENTIALS_DIRECTORY/tnomd-password`, the
  terminal (`password`, `read_password_file` in `im-server/src/main.rs`);
  no environment value. tests: `server_process.rs`
  `imd_starts_from_a_password_file`, `imd_starts_from_imd_password_file`,
  `imd_starts_from_a_systemd_credential`,
  `a_password_file_that_others_can_write_is_refused`,
  `a_password_file_that_others_can_read_starts_with_a_warning`,
  `a_fifo_as_the_password_file_is_refused`,
  `no_terminal_and_no_source_names_the_sources`. guide:
  [tnomd as a service](server-service.md).

## load tool

- `tnom-load` (`tools/load`): load and crash tests with a real `tnomd`.
  usage: [`tools/load/README.md`](../tools/load/README.md); design:
  [load tests](superpowers/specs/2026-12-05-load-tests-design.md).
- run 1 (`run1.rs`, `setup.rs`, `client.rs`, `relay.rs`, `server.rs`):
  people and chats with real clients with no screen, two relays (one can be
  cut), kills of `tnomd` and of half of the clients at a send, and a check
  of the histories and vaults (`check.rs`). the report (`report.rs`,
  `sample.rs`) has latency with and outside crash windows, processes,
  refusals, and recovery. a sleep of the machine makes the run invalid;
  SIGINT and SIGTERM still write the report.
- run 2 (`run2.rs`, `conn.rs`): a protocol driver on tokio with the TLS
  settings of `im_net::client_config`. steps of append rates, a `watch` on
  each connection, marks "driver limit", "pool limit", "partial run", and
  "invalid run", and a step with long requests.
- unit tests: `cargo test -q -p tnom-load`: the plan, the schedule, the
  check, the timetable, the report parts, the stop rule, the marks of a
  step.
- ignored tests (release): `tnomd_starts`, `setup_makes_five_people`,
  `two_clients_exchange_texts`, `a_short_run1`, `a_short_run2`.
- measurements (ignored, print numbers):
  [`measure.rs`](../crates/im-evidence/tests/measure.rs) `welcome_sizes`
  (`MEASURE_MAX` limits the members) and `start_of_a_large_profile`.

## publication and licensing

original project work uses the [MIT license](../LICENSE). the
[publication procedure](publication.md) separates the sanitized source
history from the unchanged private original. the
[dependency inventory](dependency-licenses.json) records exact registry
versions and declared licenses; [distribution licensing](licensing.md)
tracks the additional binary and store gates. these checks do not change
protocol, stored state, or live acceptance marks.

## proofs

- `scripts/prove_first_chat.py --probe-burst`: real terminal processes for
  direct chats, groups, admission, and storage scans.
- `docs/evidence/gui-manual-check.md`: checks that need a person.

## devices

- removal (any own device removes another, after the password):
  `Client::remove_device` in `im-core/src/client/devices.rs` (the sweep
  `sweep_removed`, `remove_leaves`), `remove_self_device` and the rule of
  `open_self` in `chat_crypto/self_group.rs`, `SelfApp::Leaves` and
  `tell_leaves` in `client/transfer.rs`, the rotation in `merged`
  (`client/group.rs`); `Action::StartRemove`, `RemovePassword`,
  `Command::RemoveDevice` in `im-app`; Remove and its sheet in
  `im-gui/src/views/devices.rs`; `/device remove NAME` and its form in
  `tnom`. tests: `im-evidence/tests/devices.rs` (`a_device_removes_*`,
  `the_removed_device_*`, `a_removal_goes_on_after_a_restart`,
  `two_removals_at_the_same_time_end_with_one`,
  `a_removed_slot_takes_a_new_link`, `a_primary_with_no_roots_cannot_link`,
  `a_removed_device_cannot_append`,
  `a_peer_manager_rotates_after_a_device_removal`),
  `a_busy_server_keeps_a_group_rotation` in `im-evidence/tests/groups.rs`,
  the unit tests of `self_group`, `a_remove_needs_the_password`,
  `the_removed_notice_shows`,
  `the_remove_form_sends_the_password_of_a_removal`,
  `remove_shows_on_other_devices_only`.
- security residuals of a removal: the self group check keeps the name and
  date of each staying device (`open_self`, tests
  `an_add_that_renames_a_staying_device_is_refused`,
  `a_removal_that_changes_a_staying_device_is_refused`); a removal by a
  manager rotates the group tokens in the same commit (`remove_leaves`,
  `removed_leaves` filter of the access records; tests
  `a_manager_removal_rotates_the_group_at_once`,
  `a_lost_removal_race_gives_no_tokens_to_the_removed`,
  `a_stop_after_the_group_rotation_goes_on`); a direct chat rotates its
  tokens when the peer named `direct-access-v1`, and not on the rekey of an
  adopt (`client/direct_tokens.rs`, `App::DirectAccess`, `sync_direct`,
  `lost_leaf`; tests `a_removal_in_a_direct_chat_rotates_its_tokens`,
  `a_peer_removal_in_a_direct_chat_rotates_its_tokens`,
  `both_persons_name_the_direct_access_cap`,
  `a_peer_without_the_direct_access_cap_gets_no_rotation`,
  `an_old_caps_record_goes_again_with_the_direct_access_cap` (a chat sends
  caps again when this build has a new name, `Chat.caps_names`),
  `a_new_peer_device_joins_after_a_direct_rotation`,
  `a_direct_rotation_goes_on_after_a_restart` in
  `im-evidence/tests/devices.rs`;
  `the_rekey_of_an_adopt_keeps_the_direct_tokens` in
  `im-evidence/tests/devices_sync.rs`; unit
  `an_old_client_skips_direct_access` in `client/state.rs`,
  `a_rekey_loses_no_leaf` in `client/direct_tokens.rs`).
- self log tokens and the return to a chat: each own device takes the leaf
  records of another own device as bindings; the primary gives the self log
  tokens to each listed device (`SelfApp::Tokens`); a removal rotates them
  (`rotate_self`); a device that a removal took from a chat marks it lost
  (`Chat.lost`) and the primary brings it back (`SelfApp::Lost`, a new
  transfer). tests: `im-evidence/tests/devices.rs`
  (`each_device_gets_the_manage_token_of_the_self_log`,
  `a_leaf_record_keeps_a_device_that_sent_no_leaves`,
  `a_removal_rotates_the_self_log_tokens`,
  `a_staying_device_appends_after_the_rotation`,
  `a_rotation_goes_on_after_a_restart`,
  `a_device_with_no_manage_token_removes_with_no_rotation`,
  `a_primary_with_a_link_code_takes_the_rotated_tokens`,
  `a_remover_keeps_its_tokens_over_an_older_tokens_record`,
  `a_lost_tokens_reply_takes_a_later_rotation`,
  `a_refused_tokens_record_goes_again`,
  `three_refusals_show_the_self_log_problem`,
  `one_refusal_shows_no_self_log_problem`,
  `a_self_flush_with_no_read_adds_no_refusal`,
  `new_self_log_tokens_clear_the_refusals`,
  `a_lost_removal_race_shows_its_name`,
  `a_lost_removal_of_a_gone_device_shows_nothing`,
  `an_ask_in_a_lost_chat_is_refused`,
  `a_device_taken_from_a_chat_marks_it_lost`,
  `a_partial_leave_commit_marks_no_chat_lost`,
  `a_lost_device_gets_the_direct_chat_back_with_its_history`,
  `a_removed_device_is_not_brought_back`, `a_person_leaves_a_lost_group`,
  `the_primary_drops_transfers_of_a_removed_device`,
  `a_delete_in_a_lost_chat_is_refused`), the unit tests of
  `client/transfer.rs` (`a_remover_keeps_its_unsent_tokens`,
  `a_remover_with_a_lost_reply_takes_the_kept_tokens`,
  `a_queued_text_of_a_lost_chat_fails`,
  `a_chat_lost_for_good_drops_its_erases`,
  `a_failed_return_drops_the_erases`, `a_removed_device_gets_no_welcome`,
  `new_tokens_and_a_good_append_clear_the_refusals`,
  `a_chat_that_comes_back_keeps_its_marks_of_the_old_epochs`,
  `a_lost_chat_of_the_primary_tells_nobody`), the unit tests of
  `client/delete.rs` (`a_failed_text_goes_in_a_lost_chat`,
  `other_messages_stay_in_a_lost_chat`), and in `im-app/tests/state.rs`
  `the_self_log_notice_shows`,
  `a_self_log_closed_by_a_send_shows_its_notice`,
  `the_lost_removal_notice_shows`. a remover skips each tokens record of
  another device while its own rotated tokens are not in the self log
  (`OwnDevices::tokens_unsent`, `tokens_seq`), and keeps the newest of them
  (`OwnDevices::skipped_tokens`): a refused own record (a lost reply, then
  a later rotation) takes it. a primary that a removal took from a chat
  sends no `lost` and shows `LOST_PRIMARY_TEXT` (`Problem::LostPrimary`),
  also for a change of a lost group (`group_chat`). a chat lost for good
  (on the primary, or a failed join at a return) drops each outbox item of
  it, the deletions too; the primary drops each transfer to a device that
  the list does not have and sends it no welcome. the self log notice
  counts at most once for each read of a closed self log, 3 in a row; a
  good append or new tokens reset it. a lost chat refuses a deletion
  (`delete`) and an access ask, offer, or grant (`ask_access`,
  `offer_access`, `answer_ask`), as it refuses a send; a failed text that
  never left (no `seq`) goes without a trace.
- return notice: the primary shows each return of an own device into a chat
  (`Snapshot::returns`, `transfer::return_views`; only a device that the
  list still has); `im-app` shows one notice for each new entry and none
  for the entries of before the open (`the_return_notice_shows`,
  `a_lost_device_gets_the_group_back_with_its_history`).

- stages 1 to 3a of more devices for one person: the leaf binding, the link
  flow, the self group, the transfer of chats, chats made after a link, and
  the leave as a person. names, saved messages, the recovery key, and
  removal come later.
- leaf binding: `group/device.rs` (`im.device.v1`, `0xF0A4`, digest,
  `link_of`, `root_of`, `classify`, limits 5 leaves per root and 5000 per
  group). version 2 of the link has a number and a kind (`sign_numbered`,
  `next_number`); `next_link_number` in `client/state.rs` chooses the
  version by `return-v1`, for `leaf_made` in `client/transfer.rs` and
  `commit_rekey` in `client/adopt.rs`. `Chat::link_number` keeps the
  highest own number. tests: `group/device.rs`,
  `a_rekey_makes_a_device_link_with_no_lower_number` in
  `chat_crypto/tests.rs`, `a_chat_with_an_old_client_gets_old_links` and
  `a_rekey_gets_a_number`, `a_rekey_gets_no_number_with_an_old_client`, and
  `an_old_client_that_joins_after_the_link_stops_the_add` in
  `im-evidence/tests/caps.rs` (`Client::make_old_links` makes a client of
  before version 2; `add_ready` in `client/transfer.rs` holds the add),
  `the_copy_has_the_highest_number_of_the_own_links` in
  `im-evidence/tests/backup.rs`.
- rules: `group/rules.rs` `devices` (`RuleError::Devices`); a device change
  needs the root of the leaf.
- return of a person, the restored client: `client/comeback.rs`
  (`state_of`, `comeback_at`, `is_due`, `read_answers`, `join`, `settle`,
  `judge`), `State.returning`, `restore` in `client/restore.rs` (`Restore`;
  `empty_row` for a chat that only the copy has), `ChatView.returning` and
  `Client::returning`, `ChatView.unproved` (`comeback::maker`, and
  `kept::ended` after an end with no proof), `Client::replaced`,
  `Problem::Replaced`, `GroupEvent::CameBack`. rules: one chat stops no
  other; a request is stored before it is sent; at most 3 in 24 hours; the
  primary keeps the root at a rekey (`adopt::rekeyed`); the return goes on
  after each stop; the next copy of the keys has each chat that waits, with
  the newest tokens; the only manager of a group changes the tokens after
  `Returning::proves`, and no other own device gets the chat before that;
  `depart` waits while `holds_leave`, and a departing chat makes no
  request; `can_open` in `chat_crypto/mod.rs` chooses the records that
  count against a group, with the errors `OtherKeys` and `PendingEpoch`;
  the count goes on until the proof; a copy and an archive of a group with
  no proof keep the manage token and the members of the opened ones
  (`known_manage`, `hidden`); `next_step` decides on the state with no
  write. tests: the unit tests in `comeback/tests.rs`,
  `im-evidence/tests/comeback/` (`start.rs` the restore, `full.rs` the
  whole way, `repeat.rs` stops, weeks, and false answers with
  `Client::false_answer`, `lies.rs` old records and false groups,
  `proof.rs` the count until the proof and the name of the maker,
  `renew.rs` the request for a new file, `old_devices.rs` old devices and a
  lost primary, `rivals.rs` two restores of one file, `access.rs` tokens,
  servers, and own devices), a part of the test file `comeback.rs`.
- return of a person, the screens: the texts and rules are in
  `im-app/src/recovery.rs` (`RETURN_GUIDE`, `OTHER_DEVICES`, `RETURN_SOON`,
  `return_status`, `return_line`, `unproved_text`, `loss_text`,
  `roots_text`) and `state.rs` (`Panel::ReturnGuide`, `AppState::guide`,
  `closed_text`, `backup_page`); `worker.rs` opens the client after a
  restore (`show_opened`). the mark of the guide is `Snapshot.guide`
  (`return_guide` in the vault), and `Command::CloseGuide` ends it. the
  terminal draws them in `view/frame.rs` and `view/panels.rs`
  (`draw_guide`, `draw_backup`), and the Mac in
  `im-gui/src/views/comeback.rs` (the guide, the status line, the old
  words, the loss), `model/banners.rs` (`Banner::Return`), `model/chats.rs`
  (the text of a row with no messages), and `group_info.rs`
  (`remove_sheet`). the iPhone uses these views for the list, the chat, the
  guide, and the form of a restore; its Settings get the rest from
  `native_settings/codec.rs` (`returning`, `replaced`, `guide`,
  `backup.panel`, `SettingsPresentation::old_words`) into `Backup.m`, and
  its native Info has `return_line` and `remove_question` (action 14 is
  Cancel; `Participant.m`, `askRemovalAgain`). `AppState::removal_question`
  keeps the question of a removal in a sheet, and `roots_error` the error
  of the form of the words. rules: a removal in a group with no proof asks
  one time; the yes ends with the next action. a chat with
  `Problem::Replaced` takes no text, and a newer chat of the same profile
  does. `Snapshot.replaced` gives one notice in each open session.
  `Event::Backup` with `BackupView.destroy_old` gives the word to destroy
  the old files. after a key with a loss, `BackupView.keep_old` stays for
  each later key and gives `KEEP_OLD` in its place. tests:
  `the_old_files_go_after_the_first_file_with_the_new_key`,
  `a_restore_still_keeps_the_files_of_before_a_loss`
  (`im-evidence/tests/backup.rs`),
  `the_next_primary_keeps_the_files_of_before_a_loss`
  (`comeback/old_devices.rs`),
  `after_a_loss_the_page_says_to_keep_the_old_files`,
  `a_restore_with_keys_opens_the_client`, `the_worker_takes_the_old_words`
  (`worker.rs`), `the_guide_opens_once_after_a_restore`,
  `each_way_out_of_the_guide_closes_it`,
  `a_replaced_profile_has_no_composer`,
  `the_first_file_with_a_new_key_says_what_to_destroy`,
  `each_return_state_has_its_line`,
  `a_removal_in_an_unproved_group_asks_first`,
  `a_key_with_a_loss_names_the_number_first`,
  `a_window_sees_the_question_of_a_removal`,
  `the_form_of_the_old_words_has_its_own_error` (`im-app/tests/state.rs`),
  `a_returning_chat_shows_its_line`,
  `the_words_field_shows_when_roots_are_missing`,
  `lost_words_ask_before_a_new_key` (`im-gui`, `views/comeback.rs`),
  `the_restore_form_warns_about_the_other_devices` (`views/root.rs`),
  `the_snapshot_carries_the_return_and_its_guide`,
  `the_backup_page_takes_the_old_words`,
  `lost_words_ask_before_a_key_with_a_loss` (`native_settings/codec.rs`),
  `a_native_removal_in_an_unproved_group_asks_first`,
  `a_native_chat_carries_its_return_line` (`views/root/participant.rs`),
  `the_phone_reminds_after_a_new_chat` (`views/backup.rs`),
  `testTheBackupPageTakesTheOldWords`,
  `testLostWordsNameTheLossBeforeANewKey` (`SettingsContractTests.m`),
  `testUnprovedRemovalAsksASecondTime` (`ParticipantUITests.m`),
  `the_guide_fits_and_scrolls`, `the_request_for_the_words_stays`
  (`im-tui/tests/screen.rs`),
  `a_closed_participant_screen_ends_its_question` (`views/root.rs`),
  `testAWrongEntryIsSpoken` (`SettingsContractTests.m`).
- keys under a sheet of the Mac: `Shell::guard_composer`
  (`views/shell_keys.rs`). while a `Layer::Dialog` is open, the composer
  behind it loses the focus to `sheet_focus` and gets no key and no paste,
  and `ComposerView::enter` sends nothing; the focus comes back after the
  sheet. Enter closes a sheet that only informs (`only_informs`: Status,
  the guide of a restore), and answers no question. a sheet with a field of
  its own keeps its Enter. Cmd-1 to Cmd-9 and Ctrl-Tab change no chat
  behind a sheet (`sheet_open`; test
  `no_key_changes_the_chat_behind_a_sheet`). an error that a sheet shows
  has `Notice.in_sheet`, so Info and the composer do not show it; an answer
  that comes after the sheet closed shows there (`fail_in_sheet` and
  `LinkFailed` in `im-app/src/state.rs`). tests: `dialog_tests` in
  `views/shell_keys.rs`, `the_error_of_a_sheet_belongs_to_it`
  (`im-app/tests/state.rs`).
- return of a person, the work of a member: `client/return_record.rs`
  (request `IMRQ`, answer `IMRA`), `client/bring_back.rs` (`note_record`,
  `bring_back_due`, `merged_return`, `queue_answer`), `Chat.returns`,
  `PendingCommit.returned`, `Held::Answer` in `client/tree_object.rs`,
  `start_by_itself` in `client/direct_tokens.rs` (each start of new tokens
  that no person asked for; `comeback::holds_start` holds it),
  `GroupEvent::Returned`, `ChatView.return_waits`, and `waits_for_time` in
  `client/watch.rs`. rules: one request of each person; the caps of the
  lost person do not count; the answer is stored with the merge; each
  holder of the manage token rotates; a newer request outlives the merge of
  an older return (`after_commit`); an answer goes only while its leaf is
  in the chat (`is_waited`); a welcome that waits for its tree keeps its
  leaf (`a_late_answer_is_not_for_a_newer_leaf`). tests:
  `im-evidence/tests/comeback.rs`, the unit tests of `return_record.rs` and
  `bring_back.rs`, `the_return_line_has_its_text` in `client/names.rs`.
- return of a person, the commit: `return_of` in `group/device.rs`,
  `comes_back` in `group/rules.rs` (`RuleError::Return`), `bring_back` and
  `judge_return` in `chat_crypto/bring_back.rs`; `ReplacedByReturn` for an
  old leaf: `replaced` in `client/transfer.rs` stops the chat for good
  (`Chat.replaced`, `Problem::Replaced`). tests: unit tests in
  `group/rules.rs`, `chat_crypto/tests/returns.rs` (also the link and the
  number at an update and a rekey, `keeps_link`), and
  `a_return_drops_the_own_commit_in_a_group` in
  `client/sync/own_device.rs`.
- MLS: `chat_crypto/mod.rs` (`leaf_roots`, `roster`, `device_commit`),
  `chat_crypto/group.rs` (commit, open, welcome); the first device adds
  `0xF0A4` to `RequiredCapabilities` (`extension::context_extensions`). a
  bad link on any leaf refuses the commit or welcome.
- caps record: `App::Caps` in `client/state.rs` (`caps_support`, `chat_has`
  is the one rule for each chat feature, `devices_ready`; `Chat.caps` holds
  the names of each person; `access-v1` is named from this version on).
  tests: `stored_peer_caps_load_as_devices`,
  `a_feature_is_on_when_each_writer_named_it` in `client/state.rs`,
  `access_needs_the_caps_of_the_peer` in `im-evidence/tests/caps.rs`,
  `the_primary_sees_the_caps_the_peer_named_in_a_chat_of_the_phone` in
  `im-evidence/tests/devices_sync.rs` (the `welcome` event carries `caps`),
  `queue_caps` in `client/sync.rs`, caps again after an add in
  `client/group.rs`. a group reader sends no caps; only its leaf
  capabilities count.
- old leaves: an own leaf with no `0xF0A4` sends a capabilities-only update
  next to its caps record (`update_capabilities`,
  `update_group_capabilities`, `capabilities_only` in `chat_crypto`;
  `start_update` in `client/sync.rs`). a direct chat uses
  `Chat::pending_commit` as a group does. `devices_ready` also needs
  `leaves_ready`: each leaf lists `0xF0A4`.
- own device records: a text from another leaf of the own root shows as an
  own text (`receive` in `client/sync.rs`, `receive_group` in
  `client/group.rs`); an own receipt is no delivery. a device change of a
  merged commit gives a `GroupEvent::Device` line and `Chat::device_counts`
  (`note_devices` in `client/state.rs`); a direct chat gets the changes
  from `chat_crypto::open_devices`. `MemberView.devices` shows the count.
- link (stage 2): `client/devices.rs` (`link_device`, `join_device`,
  `confirm_link`, `sync_self`, `DeviceProblem`), `State.own` in
  `client/state.rs`; code, request, reply, and SAS in `group/link_code.rs`;
  MLS in `chat_crypto/self_group.rs`. the primary merges its own commit at
  its echo in the self log; then the sealed reply with the self log and the
  welcome goes to the new device. the reply holds the gateways of the
  profile with their secrets (see "gateways" above). tests:
  `im-evidence/tests/devices.rs`.
- direct chats of a new device (stage 2): `client/transfer.rs` (`SelfApp`
  events `offer`, `leaf`, `link`, `package`, `welcome`; `Transfer`,
  `Arrival`, the self outbox in `OwnDevices`). the primary commits one add
  at a time with a random pause of 5..=60 s, only when `devices_ready`;
  else the chat waits (`TransferState::OldPeer`). a chat that came back
  with no proof waits as `TransferState::Unproved` (`comeback::unproved`;
  `proof_came` starts the next pass), and a lost chat makes no offer and no
  add (`is_held`). the welcome goes after the merge
  (`PendingCommit.device`, `receive` in `client/sync.rs`).
  `Snapshot.transfers` shows the waiting chats. a final refusal of the add
  ends the transfer (`drop_refused_add` in `client/group.rs`); a closed
  chat ends its transfers (`advance`). tests:
  `im-evidence/tests/devices.rs`.
- failed first link: `Client::connection` in `client.rs` returns none for
  the state that a failed first `PostJoin` leaves (the first gateway has no
  enrollment and no registration, `own` is none, no chats, no outbox). the
  worker then shows the setup form, and `initialize_from_link` works again
  on the same vault. tests in `im-evidence/tests/devices.rs`:
  `a_failed_first_link_resumes_setup_instead_of_an_empty_client`,
  `a_waiting_link_keeps_its_connection_after_reopen`,
  `a_profile_with_only_a_registration_keeps_its_connection`.
- startup failures keep fixed storage, network, service, and device reasons
  (`UnlockFailure::setup_description` in `im-app/src/worker.rs`,
  `im-gui/src/model/unlock.rs`); no raw error or endpoint reaches the form.
- new chats after a link (stage 3a): `advance_transfers` calls `start` for
  each other device at each sync; `Chat::maker` is skipped. tests:
  `im-evidence/tests/devices_sync.rs`.
- adopt (stage 3a): a device that made a chat gives the root key to the
  primary and adds it. `client/adopt.rs` (`queue_roots`, `advance`;
  `Adopt`, `AdoptStep` in `OwnDevices`) and `rooted_offer`, `adopted`,
  `confirmed` in `client/transfer.rs`. the root key goes only in the sealed
  self event `root` and is erased on drop (`Secret`). the primary checks
  the key against the root of the chat (`chat_crypto::root_signer`), makes
  a leaf and a package, and joins at the welcome of the maker
  (`Arrival.maker`, `Chat::maker`). tests:
  `im-evidence/tests/devices_sync.rs`, unit tests in `client/transfer.rs`.
- rekey of the own leaf (stage 3a): `rekey_leaf`, `is_rekey`, and
  `apply_rekey` in `chat_crypto/mod.rs`; one commit with no proposals gives
  the own leaf a new key with a link to the same root. the others accept it
  as a device change of that root in a direct chat and in a group
  (`open_devices`, `open_group`); each other new leaf key stays refused.
  tests: `rekey` tests in `chat_crypto/tests.rs`.
- the maker erases the root (stage 3a): at the `rooted` event the adopt
  goes to `Confirmed`; `advance` in `client/adopt.rs` then makes the rekey
  (`commit_rekey`, `PendingCommit::rekey`). at the merge of the own rekey
  commit, `rekeyed` sets `Chat::leaf` and erases the root (`forget_signer`)
  in one transaction. a lost commit goes back to `Confirmed`. a rekey shows
  no device line. tests: `im-evidence/tests/devices_sync.rs`.
- leave as a person (stage 3a): `Client::leave` appends one remove proposal
  for each own leaf (`chat_crypto::leave_all`, the own leaf first), queues
  the self event `left` (`queue_left`), and deletes the chat (`delete_chat`
  in `client/group.rs`). a remove from a leaf of the same root counts as an
  own proposal (`own_remove` in `chat_crypto/group.rs`); the committer
  takes each leaf once. at `left` (`left` in `client/transfer.rs`) a direct
  chat goes with no record, a group chat gets `Chat::departing` (hidden, no
  texts, no commits; `depart` proposes the own leave in each epoch while
  the leaf stays; `comeback::holds_leave` holds it after a return with no
  proof, at most for the 14 days of a request), and an arrival, adopt,
  transfer, and adopted root of that chat go. tests:
  `im-evidence/tests/devices_sync.rs`, unit tests in
  `chat_crypto/group/tests.rs`.
- leave text (stage 3a): `all_devices_note` in `im-app/src/onboard.rs` adds
  "This happens on all your devices." to the leave and delete confirmation
  when the self group has more than one device: the GUI (`leave_text` in
  `im-gui/src/views/group_info.rs`) and the terminal (`/leave` in
  `im-app/src/state.rs`). tests: `im-app/tests/state.rs`,
  `views/group_info.rs`.
- owner fixes (stage 3a): Verify only when the other person is in a direct
  chat; `y` copies the link code in the terminal devices panel; a new link
  request opens the devices panel with its code, and `ConfirmLink` needs a
  waiting request; device lines of a direct chat name the peer by the chat
  label.
- groups of a new device (stage 2): `client/transfer.rs`
  (`commit_group_add` by `group::start_commit` and the group rules,
  `join_group_chat`). a reader gets no offer (`TransferState::ReadOnly`)
  until the role gives `send`. `merged` in `client/group.rs` sends the
  welcome by the self group; the new device starts its cursor and chain at
  the add and takes the tokens of the offer. access records go to each leaf
  of a person. tests: `im-evidence/tests/devices.rs`.
- Settings window (stage 2, GUI; "Devices" before 2026-12-25):
  `im-gui/src/views/devices.rs` (`DevicesSheet`: list, password, QR code
  and Copy, request with SAS, join form), app menu "Settings…" in
  `platform/macos.rs`, the entry "Link to my other device" in
  `views/feed.rs` for a new profile (`is_new_profile` in
  `views/onboarding.rs`). the code, QR code, and password go away when the
  window closes or the code expires. tests: `views/devices.rs`.
- terminal panels (stage 2): `draw_devices` in `im-tui/src/view/panels.rs`
  (list, code, request with SAS, waiting chats, and the commands
  `/device confirm` and `/device reject`); the password of `/device link`
  is a hidden form (`Wizard::link_password` in `im-tui/src/setup.rs`),
  never in the input history. the link code shows only in this panel.
  commands: `/devices`, `/device link`, `/device join CODE NAME`,
  `/device confirm`, `/device reject` (`im-app/src/commands.rs`); a bare
  link code in a chat line is refused. tests: `im-tui/tests/screen.rs`.
- new profile from a link code (no enrollment):
  `Client:: initialize_from_link`, `link_connection` (`client/devices.rs`);
  a link code makes no log: D2 posts with `answer_hash` and keeps an
  `AnswerRef` in `LinkJoin`, and D1 writes the reply with `Answer` to the
  slot (`LinkWaiting.number`, `Target::Answer`) in `send_link_welcome`;
  `LinkReply` holds the enrollment of D1 (`group/link_code.rs`);
  `State.enrollment` is `Option`, and a log action without it gives
  `DeviceProblem::NotLinked`. the worker start is `Start`
  (`im-app/src/worker.rs`), the shared texts are in
  `im-app/src/onboard.rs`. GUI: screens `LinkCode`, `LinkName`, `LinkSas`
  (`im-gui/src/model/unlock.rs`, `views/onboarding.rs`). terminal: the
  endpoint step of `Wizard` takes a link code, then a device name. tests:
  `im-evidence/tests/devices.rs` (`a_device_links_without_an_enrollment`,
  `a_link_code_makes_no_reply_log`, `an_old_link_code_says_older_version`,
  `a_code_holder_cannot_read_the_reply`).
- tests: unit tests in `group/device.rs`, `client/sync.rs`,
  `client/sync/own_device.rs`, `chat_crypto/tests.rs`,
  `chat_crypto/group/tests.rs`; `im-core/tests/group_rules.rs`,
  `im-evidence/tests/caps.rs`; see [protocol](protocol.md#devices).
- a moved chat: a chat that the primary moved to a new device starts there
  with the local line "Earlier messages are on your other devices"
  (`GroupEvent::MovedHere`, `Chat::add_moved_line`, the arrival in
  `client/transfer.rs`); a chat that an own device made after the link has
  no such line. tests: `devices_sync.rs`
  `a_moved_chat_says_where_its_older_messages_are`,
  `a_moved_group_says_where_its_older_messages_are`,
  `a_chat_made_on_the_other_device_has_no_moved_line`; `names.rs`
  `the_moved_line_has_its_text`.
- the move of the history (stage 3c, part 3): `client/history_move.rs`. the
  primary gives the history once to each other own device when each chat
  went to it (`history_done`), and again on an ask (`history_ask`,
  `Client::ask_history`). it makes a transfer log (`transfer_log`, only
  with `transfer-v1`, and none when nothing moves), sends the key and the
  tokens in the self event `history`, and uploads sealed parts
  (`seal_part`, `next_part`, at most 32 in a pass, the place saved after
  each part). the device takes the parts when no chat waits for it
  (`download_history`), skips a part number that came before, puts the
  entries after the moved line and before its own, skips an entry that it
  has, and at the end removes the moved line and deletes the log; a gone
  log or a bad part gives `MoveFailed`. a change of a chat copies no text
  (an `Arc` for each entry, `history.rs`). tests:
  `im-evidence/tests/history_move.rs`, unit tests of `history_move.rs`.
  screens: while the history comes, the moved line says "Older messages are
  coming from DEVICE" (`names::coming_line`, `Snapshot::history`,
  `HistoryView`); a failed move says "Older messages could not be moved",
  and the Settings window of `tnom-gui` shows "Get older messages"
  (`older-messages`), and `/device history` in the terminal does the same
  (`Action::AskHistory`, `Command::AskHistory`). tests: `names.rs`
  (`the_coming_line_names_the_device`, `the_failed_line_has_its_text`),
  `im-app/tests/commands.rs`, `im-gui` `devices.rs`
  (`the_devices_window_offers_older_messages_after_a_failure`).
- saved messages (stage 3c, part 4): `client/saved.rs` (`Chat::saved`,
  `Client::saved_chat`, `send_note`, `delete_note`, self events `note` and
  `note_deleted`). the chat comes at its first use (an open, a note of
  another own device, a moved history), is first in each list, and has no
  peer, no Info, and no "unverified" mark. GUI menus and phone swipes
  exclude chat rename and deletion for the saved flag; message actions are
  unchanged. iOS labels the saved-note delete as Delete and explains the
  own-device scope. native menu kind 4 represents a saved note without
  changing the ABI layout. regressions:
  `native_saved_message_menu_uses_saved_identity_not_display_name`,
  `saved_message_delete_copy_refers_to_own_devices`,
  `testSavedMessagesUsesDeleteWithoutForAllAndKeepsMessagePreview`,
  `saved_chat_menus_exclude_unsupported_actions`,
  `an_ordinary_chat_named_saved_messages_keeps_its_actions`,
  `phone_saved_row_cannot_reveal_delete`, and
  `phone_saved_chat_has_no_chat_action_menu`. a profile with no self group
  makes it at the first open. the notes move with the history under the
  group ID of the self group. screens: `/saved` (`Action::OpenSaved`,
  `Event::Opened`), "Saved messages" in the New menu of `tnom-gui` and the
  iOS chat-list actions. GUI recency sorting keeps this chat first even
  when empty. the worker reply selects the requesting view and opens the
  narrow chat once. tests:
  `saved_messages_stays_first_when_empty_or_older`,
  `phone_list_can_open_saved_messages`,
  `phone_saved_messages_needs_access`,
  `phone_opens_saved_messages_after_the_worker_reply` (GUI),
  `saved_messages_opens_in_its_requesting_view_once` (app views),
  `im-evidence/tests/saved.rs`, `the_saved_chat_has_no_member_info` (GUI
  shell), `the_saved_chat_has_no_unverified_mark` (GUI model),
  `the_saved_chat_header_has_no_peer` (terminal).
- synced own data (stage 3b): the aliases, the chat names, the verified
  marks of a direct chat and of group members, and the read markers are the
  same on each own device. `client/own_data.rs` (`ChatData`, `Synced`,
  `apply`, `queue`, `queue_reads`, `first_sync`) and the self event `data`
  (`SelfApp::Data` in `client/transfer.rs`). each setter (`set_alias`,
  `rename`, `clear_label`, `verify`, `verify_member`) queues a record; the
  later record of the self log wins, a local change that waits is kept, and
  the read marker (`Chat::read_seq`, a log seq) only grows. a read record
  goes after 3 s with no new read, or at once on a change of the main chat
  and at quit (`Client::flush_reads`, called by the worker; `tnom-gui`
  waits at most 3 s at quit, `Bridge::stop`). a received read sends no
  echo. a record for a deleted chat is dropped (`OwnDevices::gone_data`). a
  new device gets the data in the offer of each chat; a profile of before
  3b sends its data once (`OwnDevices::data_sent`). `last_chat`, drafts,
  and settings stay on each device. tests: `own_data.rs` (unit), `state.rs`
  (`an_old_read_count_loads_as_a_seq`, `unread_counts_by_seq`), and
  `devices_sync.rs`: `an_alias_and_a_label_reach_the_other_device`,
  `a_verify_reaches_the_other_device`,
  `a_group_check_reaches_the_other_device`,
  `two_names_end_as_the_later_one`,
  `a_profile_with_one_device_queues_no_data`,
  `a_read_reaches_the_other_device`,
  `reads_in_a_row_wait_for_a_quiet_time`,
  `an_older_read_does_not_move_the_marker_back`,
  `a_read_before_quit_reaches_the_other_device`,
  `a_new_device_gets_the_data_of_each_chat`,
  `the_first_sync_keeps_the_data_of_both_devices`,
  `data_set_on_a_new_chat_of_the_other_device_arrives`.

## Tor: onion servers and bridges

- path by address: `crates/im-net/src/onion.rs` (`OnionDialer`,
  `TorStatus`, `BOOTSTRAP_WAIT`, `tor_dirs`), `connect_cancellable` in
  `tls.rs` (an onion host goes only to the dialer, with the isolation
  `host:port`), `resolve` in `resolver.rs` and `dial` refuse an onion host;
  `TorNotReady`, `is_onion`, `is_tor_wait` in `im-core/src/mailbox.rs`;
  `Problem::WaitingForTor` from `Mailboxes::end_pass`. rule: no fallback;
  an onion host never reaches DNS. tests: `im-net` unit tests of `tls.rs`
  (`the_direct_dial_refuses_an_onion_host_before_a_lookup`,
  `an_onion_endpoint_with_no_dialer_is_not_ready`).
- bridges of a profile: `im-core/src/client/tor.rs` (`Bridges`,
  `check_bridges`, record `tor/bridges`); at most 32 lines of 1024 bytes,
  each `obfs4` or `webtunnel`. tests:
  `cargo test -p im-core --lib client::tor`.
- Arti: `crates/im-tor` (`ArtiDialer`, `arti`, `programs_dir` with
  `TNOM_PT_DIR`, `bridges.rs`, `pipe.rs`, `snowflake.txt`); Manual
  bootstrap in a task, a std channel with the deadline for each dial, a
  missing bridge program fails at once with its name. rule: the `vanguards`
  feature of `arti-client` is on, so an onion client uses vanguards-lite.
  tests: `cargo test -p im-tor --lib` (`an_onion_client_uses_vanguards`,
  `a_new_tor_with_bridges_gets_the_state_of_a_stopped_one`); rule: a stop
  of Tor waits until its client is gone (`STOP_WAIT`), so the next Tor of
  the profile gets the state lock; live (ignored, network):
  `cargo test -p im-tor --test live -- --ignored`, with
  `TNOM_PT_DIR=target/pt/aarch64-apple-darwin` for Snowflake.
- worker: `im-app/src/tor.rs` (`Tor`, `TorFactory`), `Command::SetBridges`,
  `Event::Tor`, `Event::Bridges`, `TorChoice` in `worker.rs`;
  `AppState.tor`, `AppState.bridges`; the Arti factory also runs on iOS.
  rule: a bridge choice restarts Tor at once through the thread
  `tor-status`, not after the pass of the worker (`Session::perform_in`,
  `TorChoice`); the worker saves it and does not restart Tor again. rule: a
  retained foreground resume also restarts a running Tor directly through
  `tor-status`, preserving the bridge choice. repeated active notifications
  leave it alone. rule: a network pause stops Tor until the resume
  (`Tor::pause`, `Tor::resume`, `Session::set_network_active`; test
  `a_network_pause_stops_tor_until_the_resume`). rule: a sleep of the
  computer restarts a running Tor (`SleepWatch`, `Tor::restart`,
  `SLEPT_AFTER` in `im-app/src/tor.rs`); unit tests
  `a_wake_restarts_a_running_tor_with_its_bridges`,
  `a_gap_of_the_wall_clock_is_a_sleep`. tests: `im-app` worker tests
  (`an_onion_server_is_reached_through_the_dialer`,
  `an_onion_server_with_tor_not_ready_waits_for_tor`,
  `bridges_set_before_unlock_reach_the_first_connection`,
  `new_bridges_restart_tor_and_the_watch_comes_back`,
  `a_tor_choice_restarts_a_stuck_tor_during_a_pass`,
  `foreground_resume_restarts_stuck_tor_without_a_bridge_button`,
  `a_profile_with_no_onion_server_starts_no_tor`), session test
  `a_tor_choice_shows_before_the_worker_answers`.
- terminal: `/tor [snowflake | no-snowflake | no-bridges | bridge LINE]`
  (`tor_action`, `tor_lines` in `im-app/src/commands.rs`;
  `Action::DropSnowflake` changes only Snowflake, `Action::TorStaysOn`
  answers `/tor off`, both in `im-app/src/state.rs`). rule: no command
  turns Tor off, since an onion server needs it. the flags `--snowflake`
  and `--bridges FILE` in `im-tui/src/main.rs`, the Tor span of the status
  line in `view/frame.rs`, "via Tor" and "waiting for Tor" in
  `gateway_line`. tests: `im-app/tests/commands.rs` (`tor_commands_parse`),
  `im-app/tests/state.rs` (`no_snowflake_drops_only_snowflake`,
  `tor_off_says_that_tor_stays`), `im-tui/tests/screen.rs`
  (`the_status_line_shows_tor_progress`), `im-tui/tests/cli.rs`
  (`snowflake_and_bridges_flags_conflict`).
- native Reconnect completion: `worker::PendingReconnect` spans the actual
  sync pass instead of reporting cache reset as success. tests
  `native_server_reconnect_completes_after_confirmed_pass`,
  `native_reconnect_waits_through_tor_not_ready`,
  `native_reconnect_reports_failure_after_tor_wait_budget`, and
  `native_reconnect_pause_finishes_the_pending_request`; native tests
  `testReconnectShowsPendingAndKeepsItsOwnOutcome` and
  `testReconnectFailureStaysVisibleAndAllowsRetry` cover presentation.
- automatic Snowflake: `Tor::fallback` in `im-app/src/tor.rs`; a Tor with
  no bridge and no progress for `FALLBACK_AFTER` (20 s) goes to Snowflake,
  a dial that waits goes on through it, and the worker saves it in the
  profile. tests: `a_stalled_direct_tor_falls_back_to_snowflake`,
  `a_direct_tor_that_moves_or_is_ready_stays`. native iOS opts out through
  `Session::set_automatic_tor_bridges(false)`; test
  `disabled_bridge_fallback_keeps_direct_tor_after_a_stall`.
- macOS: `im-gui/src/views/tor.rs`, the Tor section in Settings; the
  progress of Tor on the screen "Opening the profile";
  `scripts/build-pt.sh` builds the bridge programs, `scripts/sign-gui.sh`
  puts them into the app. tests:
  `opening_a_profile_shows_the_progress_of_tor`,
  `the_settings_set_tor_bridges`.
- iOS: [native transport adapter](../apps/ios/native/Tor.m),
  [Arti adapter](../crates/im-tor/src/ios.rs), pinned IPtProxy 5.10.0,
  loopback unmanaged PT listeners, generation-bound cleanup, and one
  controller per process. tests: `im-tor` unmanaged configuration and
  native lease tests; [native fixture](../apps/ios/tests/tor/TorTests.m).
  `phone_tor_connection_` tests cover chat/list progress and recovery. Tor
  settings before login and in Devices share bridge-line validation and
  Return submission.
- iOS system-camera links: `CFBundleURLTypes`, scene cold/warm URL
  delivery, bounded `tnom:` envelope validation, and zeroized pending
  memory in Root. the code waits for unlock, then opens confirmation; first
  setup prefills its code field. no automatic join. tests:
  `phone_url_waits_for_unlock_and_opens_confirmation` and
  `phone_url_prefills_setup_without_starting_it`.
- setup failures by cause: `connection_failure` in `im-app/src/worker.rs`
  (`UnlockFailure::Endpoint`, `ServerKey`, `Tor`, `Refused`, `NoAnswer`;
  fixed texts), `InvalidEndpoint` and `PIN_MISMATCH` in `im-net`; a voucher
  with no `HOST:PORT` is refused at entry (`onboard::NO_ADDRESS`); a
  request after a slow connect (Tor) gets its own time again
  (`after_connect`). tests: `a_connection_failure_names_its_cause`,
  `a_slow_connect_leaves_the_request_its_time`,
  `a_voucher_with_no_port_is_refused_at_once`.
- server log: `init_logs_from` in `im-cli` (a running `tnomd` shows info
  with no `-v`), connection lines in `im-server/src/net.rs`. test:
  `the_console_shows_what_the_server_does`.
- server: each endpoint is `HOST:PORT` (`has_port`); test:
  `a_public_endpoint_with_no_port_is_refused`.
- server: `check_onion` in `im-server/src/main.rs`; the setup on Ubuntu,
  macOS, and in Docker in [tor-server.md](tor-server.md) (`deploy/tor/`,
  `deploy/tnomd/Dockerfile`). tests: `server_process.rs`
  (`an_onion_public_endpoint_is_accepted`, `a_short_onion_name_is_refused`,
  `an_onion_server_with_a_direct_objects_endpoint_is_refused`).

## open work

- future iOS remote notifications use a separate relay with a different
  public IP; only it contacts APNs. notifications are off by default and
  carry only a generic signal plus required delivery/authentication fields.
  this is an approved architecture, not an implemented feature. see
  [the iOS boundary](ios.md#planned-push-notification-boundary) and
  [backlog](backlog.md#ios-push-notifications).


see the [feature backlog](backlog.md) for work with no plan and
[GitHub Issues](https://github.com/crazybrake/tnom/issues) for bugs.

## links and references

- [protocol](protocol.md)
- [storage](storage.md)
- [threat model](threat-model.md)
- [backlog](backlog.md)
- [code map](code-map.md)
- [defects](https://github.com/crazybrake/tnom/issues)

[ios-handover]: ios-handoff-2026-11-14.md

[composer-tests]: ../apps/ios/tests/composer/ComposerTests.m
[composer-ui-tests]: ../apps/ios/tests/composer/ComposerUITests.swift
