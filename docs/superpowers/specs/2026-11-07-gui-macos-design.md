# macOS graphical client design

## status and scope

the owner approved this design in conversation on 2026-11-07. the written
spec needs owner review before the implementation plans start.

this design adds a graphical client `im-gui` for macOS, written in Rust
with GPUI. it is for people who do not use a terminal. it has the same
functions as the terminal client `im`, with buttons and menus in place of
slash commands. the window layout and the smooth scrolling follow the
example of Telegram, with fewer functions.

the terminal client stays. the same person can use both clients with the
same profile, one at a time.

out of scope:

- new chat functions. the protocol and the server do not change.
- Linux and Windows builds. the choice of GPUI keeps them possible.
- a background service that lets both clients use one profile at the same
  time. this comes later as its own design.
- a signed and notarized `.app` or `.dmg`. the owner has no Apple
  Developer ID. a person starts the app with "Open" in the context menu.
- an invitation that also connects to a server. see "server code".

## goals

- a person starts the app, pastes one server code, sets a password, and
  enables Touch ID. no terminal is necessary.
- later starts need only Touch ID.
- each function of `im` has a button, a menu item, or a key.
- scrolling, chat changes, and new messages are smooth at 120 Hz.
- `im` and `im-gui` open the same profile one at a time. chats, history,
  drafts, and verification are the same in both.
- system notifications and a Dock badge show new messages.
- closing the window does not quit the app. it continues to sync.

## decisions

| question | decision | why |
| --- | --- | --- |
| user | people with no terminal skills | the owner's goal |
| toolkit | GPUI, exact version | Metal, 120 Hz, good text input |
| first start | one server code `ims1:` | three raw values are hard |
| unlock | Keychain, Touch ID; password fallback | no prompt each start |
| notifications | chat name only by default | the text can be private |
| window close | app stays, sync continues | usual on macOS |
| two clients | one profile, exclusive lock | MLS state allows one writer |

other toolkits that we compared:

- iced: its update model fits `im-app`, but it is less smooth.
- SwiftUI with a Rust core by UniFFI: most native, but the view is not
  Rust and works only on macOS.

## architecture

```text
im-core / im-net / im-wire     no change, except the lock and ims1:
        |
     im-app   worker: Command -> Event(Snapshot), shared by both clients
        |     state: shared state, and panel state for each client
   +----+---------+
 im-tui         im-gui (new)
                 bridge.rs    worker thread <-> GPUI loop
                 model/       pure Rust view models, no GPUI
                 views/       GPUI windows and components
                 actions.rs   buttons and menus -> im_app::Command
                 platform/    macOS: keychain, Touch ID, notify, badge
```

`im-gui` depends on `im-app` and `im-core`, as `im-tui` does. it sends
`im_app::worker::Command` values directly from buttons. it does not parse
slash commands for its own actions.

### use of im-app

`im-app` already has the GUI entry: `Session::perform(Action)` and
`Session::tick()`. a slash command and a button make the same `Action`, so
`AppState` applies the same rules for rights, secret text, and drafts in
both clients. `im-gui` reads `AppState.panel` for data that an action
returns, for example `Panel::Invitation` and `Panel::Verify`, and shows it
as a sheet. no split of `AppState` is necessary.

two small changes to `im-app`:

- actions on a member take a name now. a button knows the `MemberId`, and
  an alias can be equal to another local name. new actions take a
  `MemberId`: `SetRoleOf`, `RemoveMember`, `AliasOf`, `ShowVerifyMember`.
- an unlock failure is one text now. `im-gui` must know the reason,
  because it deletes the Keychain entry only after a wrong password, never
  when the profile is busy. a new event `Event::UnlockFailed` carries
  `UnlockFailure::{Busy, Password, Other}`.

the `Availability` and `Place` data from `commands.rs` tell `im-gui` which
buttons to show for a role. the tests of `im-tui` must pass.

### data flow

```text
click -> actions.rs -> Command -> worker thread (blocking I/O)
worker -> Event -> bridge -> AppState::apply -> cx.notify() -> redraw
```

the bridge reads the event channel in a task of the GPUI executor. the
worker stays a plain thread, as in `im-tui`.

### known limit

each event carries a full `Snapshot` with all messages. the views are
virtual lists, so only visible rows draw. if a long history is slow, the
fix belongs in `im-app`, not in the view.

### toolkit risk

the GPUI API changes. `Cargo.toml` names an exact version. GPUI types stay
in `views/` and `bridge.rs`. `model/` has no GPUI types, so a change of
toolkit replaces only the views.

## one profile for two clients

- `im-gui` opens the same default profile as `im`, from
  `im-core/src/paths.rs`. both accept `-p NAME`.
- `im-core` takes an exclusive `flock` on `profile.lock` in the profile
  directory when it opens the vault. it keeps the file descriptor open
  until the client stops. the operating system releases the lock when the
  process stops, also after a crash.
- a second client, of either kind, gets the error `ProfileBusy`. `im`
  shows "the profile is open in another im client; close it first".
  `im-gui` shows the same text with a "Try again" button.
- the lock also stops two terminal clients on one profile. today nothing
  stops this, and two writers of MLS state can use one key twice.
- `im` asks for the password as today. `im-gui` keeps it in the Keychain.
  if the Keychain password does not open the profile, `im-gui` deletes
  the entry and asks for the password.

## server code

the server code holds the endpoint, the pin, and the enrollment secret in
one string, so that a person pastes one value.

- format: `ims1:` and base64url with no padding of: version byte `1`,
  endpoint length (2 bytes, big endian, 1 to 1024), endpoint UTF-8
  bytes, pin (32 bytes), enrollment (32 bytes), and the first 4 bytes of
  SHA-256 over the earlier bytes. the checksum finds a typing error
  before any network request. the decoder ignores white space and box
  characters, as `/join` does.
- `imd` puts the value of the new option `--public-endpoint HOST:PORT` in
  the code. the default is the `--listen` value. a listen address such as
  `0.0.0.0:7443` is not a value that clients can use, so `imd` refuses to
  make a code from it with no `--public-endpoint`.
- `im-core` has the only encoder and decoder, next to `ConnectionInfo`.
  `imd`, `im`, and `im-gui` use it.
- `imd --setup` and `imd --show-enrollment` write `Server code:` and a text
  QR code to the controlling terminal, the same place as `Enrollment:`.
  `imd --rotate-enrollment` gives a new code.
- the code holds a secret. the clients treat it as `im1:`: it is not a
  draft, it is not sent as a message, and it stays in `Zeroizing` memory.
  a paste of `ims1:` in a composer is refused with a hint.
- the first-start form of `im` and the `/enroll` panel accept `ims1:`. the
  three separate fields stay under "advanced" in both clients.
- for a new enrollment, a client uses only the enrollment part. if the
  endpoint of the code is not the endpoint of the profile, it refuses
  with "this server code is for another server".
- `docs/protocol.md` gets a section about the format. the wire protocol
  does not change.

## screens

the window has three columns: the chat list, the open chat, and an
optional "Info" panel. the theme follows the system light or dark mode.

```text
+--------------+------------------------------+-------------+
| Search       | Team Alpha - 4 members    i  | Info        |
|--------------|------------------------------|             |
| * Alpha    3 |            +------------+    | members     |
|   Bob   ok   |            | hello      | vv| roles       |
|   Eve   !    |  +---------+            |   | invitations |
|              |  | answer  |                | requests    |
| [+ New]      |------------------------------| verify      |
|              | [ message...            ] >  | leave       |
+--------------+------------------------------+-------------+
```

### first start and unlock

1. welcome, then "paste the server code".
2. "make a password", 12 bytes or more, with a strength bar.
3. "use Touch ID to open im?"
4. the chat list.

later starts: Touch ID, then the chat list. if a person cancels Touch ID,
the password field stays.

### functions

| terminal client | graphical client |
| --- | --- |
| `/chats`, `/open`, Ctrl-O | the list, its search field, Cmd-K |
| `/contact` | New > Invite a person: code, QR, Copy |
| `/join CODE` | New > Enter a code; a paste of a code opens it |
| `/group NAME` | New > New group |
| `/verify [MEMBER]` | "not verified" banner, Verify in member menu |
| `/rename NAME` | Info > chat name |
| `/search`, Ctrl-F | Cmd-F: bar above the feed, Up and Down, marks |
| `/status` | state dot in the title, Profile > Status |
| `/enroll` | Settings > Server > new server code |
| `/invite`, `/link` | Info > Invite: one-time code or link form |
| `/invites`, `/revoke N` | Info > Invitations, with Revoke |
| `/requests`, `/approve`, `/reject` | request badge, Accept, Reject |
| `/members`, `/role`, `/remove`, `/alias` | member list, context menu |
| `/rights` | Info > Admin rights: check boxes |
| `/title`, `/name` | Info: group title, "my name in this group" |
| `/leave` | Info > Leave, with a confirmation |
| message deletion | context menu or Delete key > Delete for all |
| Up for sent input | Up in an empty composer |
| `/debug` | Debug menu, only with `--debug` |
| `/help`, `/quit`, Ctrl-Q | Help menu, Cmd-Q; the draft stays |

the verification panel shows 22 emoji, 22 words, or the hexadecimal code,
with a switch and a "They match" button. `KeyChanged` shows a warning.

a menu shows only the actions that the own role allows. the owner sees a
hint to give the owner role to another member before Leave.

banners above the feed show `history_differs`, missed history, and other
chat problems, with the texts of `im-app`. a reader sees "read only" in
place of the composer.

messages show a clock while they wait, one check when the server has
them, and two checks when delivered, as the terminal client shows. the
chat list shows unread counts, and the feed shows a "new messages" line.

### composer

- Enter sends. Shift-Enter makes a new line.
- a paste of `im1:` offers "accept the invitation?" and does not send.
- a paste of `ims1:` is refused with a hint to Settings > Server.
- a text that starts with `/` is a message. the graphical client has no
  slash commands.

### motion

the feed and the chat list are virtual lists. scrolling has momentum and
sticks to the bottom for new messages. each chat keeps its scroll place.
new messages and panels animate for about 150 ms.

## macOS integration

all calls to macOS go through the trait `Platform` in `platform/`, with
these functions: keychain read, write, and delete; user check with Touch
ID; notification; badge. the tests use a fake.

### Keychain and Touch ID

the Keychain entry holds the profile password. the service is `im`, and
the account is the absolute profile path, so each profile has its own
entry. the password stays in `Zeroizing` memory.

- plan A: an entry with `SecAccessControl` and `biometryCurrentSet`. the
  Secure Enclave protects it. a change of enrolled fingers makes the
  entry invalid, and `im-gui` asks for the password one time.
- plan B: a normal entry that the Keychain ties to the app signature, and
  a `LAContext` Touch ID check before the app reads it.

plan A can need an entitlement and a Team ID. the first plan step is a
spike that finds which plan works with an ad-hoc or Personal Team
signature. `docs/threat-model.md` records the result. for plan B it says
that the app itself does the check, and that the Keychain access rule
protects the entry from other programs.

Settings has "open with Touch ID". when it is off, the entry is deleted.

### notifications and badge

- a notification shows when the window is not in focus or another chat is
  open.
- by default it shows the chat name and "new message". Settings has "show
  message text".
- a click on a notification opens its chat.
- macOS shows notifications only for an app bundle. the script
  `scripts/bundle_gui.sh` makes `im.app` with an ad-hoc signature.
- the Dock badge shows the sum of unread messages.

### life cycle

- closing the window keeps the app and the worker. sync and notifications
  go on. a click on the Dock icon opens the window again.
- Cmd-Q quits, saves the draft, and releases the profile lock.

### settings file

`gui.json` in the profile directory holds only data that is not secret:
window size, "show message text", and "open with Touch ID". it holds no
message text, names, or codes.

## errors

| case | what the person sees |
| --- | --- |
| `Event::Failed`, `Event::Problem` | a short toast, text from `im-app` |
| no connection | "connecting" and a yellow dot; waiting messages |
| `ProfileBusy` | a screen with the reason and "Try again" |
| wrong or damaged Keychain entry | entry deleted, password field |
| Touch ID cancelled | password field |
| bad server code | an error under the field, no network request |
| `Event::Stopped` | "client stopped", log path, "Start again" |

## testing

- `im-core`: a second open of a locked profile gives `ProfileBusy`, also
  from a second process; an open after close works. `ims1:` round trip,
  checksum error, unknown version, and `Zeroizing`.
- `im-app`: the member actions by `MemberId` and `Event::UnlockFailed`.
  the tests of `im-tui` pass.
- `im-gui` `model/`: most unit tests. they check which actions show for
  each role, which banners show, the notification text with and without
  "show message text", and the badge number.
- `im-gui` views: `gpui::TestAppContext` with no window. a click on Delete
  sends `Command::DeleteMessage`. a paste of `im1:` opens the join dialog
  and sends nothing.
- `Platform`: a fake in tests. tests with the real Keychain are
  `#[ignore]` and run by hand on macOS.
- `im-evidence`: a real server, a client from the `im-gui` model, and a
  terminal client on the same profile, one after the other. a message sent
  in one shows in the other after restart.
- manual check: a checklist in `docs/evidence/` with screenshots: first
  start with a server code, Touch ID, a notification, the badge, and a
  group of three. a GPUI window has no text output, so
  `scripts/prove_first_chat.py` cannot check it.

## implementation phases

1. spike, thrown away: Keychain and Touch ID with an ad-hoc signature; a
   GPUI window with a virtual list of 10000 rows to measure smoothness.
2. core: profile lock, unlock failure reasons, `ims1:` in `im-core`,
   `imd`, and `im`, member actions by `MemberId`.
3. graphical client base: start, first start, unlock, chat list, feed,
   composer, direct chat, invitation, verification.
4. groups: members, roles, rights, invitations and links, requests, names,
   aliases, title, deletion, leave, history banners.
5. macOS: notifications, badge, life cycle, `.app` script.
6. documents and checks: README, threat model, protocol, checklist, full
   test run.

the first plan covers phases 1 to 3. the second plan covers phases 4 to
6, after the owner checks the first.

## spike results

the spike ran on 2026-11-07 on macOS with Xcode 27.2, the Metal
Toolchain, and rustc 1.99.1. the code was thrown away.

| item | result | decision |
| --- | --- | --- |
| crate pair | `gpui 0.2.2` does not fit `gpui-component` | `gpui-pre` |
| build | builds and starts, needs Metal Toolchain | note in build docs |
| 10000 rows | starts. smoothness and IME not checked | needs owner |
| test support | `TestAppContext` runs from crates.io | use it for views |
| Keychain A | `-34018` with ad-hoc signature | not used |
| Keychain B | write and read give `0` | plan B, biometry not verified |

notes for the table:

- crate pair: `gpui-component` 0.6.6 to 0.9.0 depend on `gpui-pre`, not
  on `gpui`. only `gpui-component` 0.5.0 and older use `gpui 0.2.2`. the
  decision is `gpui-pre =0.3.11`, `gpui-component =0.9.0`, and
  `gpui-pre-platform =0.3.11`
  (with feature `font-kit`).
- build: the Metal Toolchain comes with
  `xcodebuild -downloadComponent MetalToolchain`.
- 10000 rows: the window has a virtual list of 10000 rows of 1 to 5
  lines and a text input. frame drops, 120 Hz scroll, and IME (Russian
  layout, emoji picker) need the owner.
- test support: `gpui-pre` with feature `test-support` builds. a
  `#[gpui::test]` with `TestAppContext` passes. view models stay pure
  Rust, and a view test can use `TestAppContext`.
- Keychain A: `SecItemAdd` with `biometryCurrentSet` gives `-34018`
  (errSecMissingEntitlement), in the data protection keychain and in the
  file keychain. a Personal Team signature is not tried and needs the
  owner.
- Keychain B: a read from another program waits for a Keychain access
  prompt. `LAContext::evaluatePolicy` returned `-4` (system cancel) at
  once, because the spike had no window session. the Touch ID check must
  run in the GUI app. the prompt text needs the owner.
- Keychain B decision: biometry is not verified and needs the owner.
- plan B limit: the item is a plain generic password. only the code of
  the app does the Touch ID check, not the OS. the Keychain access rule
  ties the item to the app signature and stops other programs.

the GPUI names that compiled. the dependency lines are:

```toml
gpui = { package = "gpui-pre", version = "=0.3.11" }
gpui-component = "=0.9.0"
gpui-pre-platform = { version = "=0.3.11", features = ["font-kit"] }
```

the feature `font-kit` is required. without it GPUI uses a text system
that has no fonts, draws no text, and only writes a `log` warning. im-gui
checks the font list at start and quits when it is empty.

with `gpui-pre` renamed to `gpui`, the code imports `gpui::*`. the
platform crate is used as `gpui_platform::application()`.

- start: `let app = gpui_platform::application();`, then
  `app.run(|cx: &mut App| { ... })`. `gpui_component::init(cx)` comes
  first in the closure.
- window: `cx.open_window(WindowOptions::default(), |window, cx| ...)`.
  the closure returns `cx.new(|cx| Root::new(view, window, cx))`, with
  `gpui_component::Root`. `cx.activate(true)` brings the app to the front.
- virtual list: `gpui_component::v_virtual_list(view, "id", sizes, f)`.
  `view` is `cx.entity()`. `sizes` is `Rc<Vec<Size<Pixels>>>`, one size
  for each row. `f` takes `(&mut V, Range<usize>, &mut Window,
  &mut Context<V>)` and returns `Vec<impl IntoElement>`. every row needs
  its height in `sizes` first.
- text input: `gpui_component::input::{Input, InputState}`.
  `cx.new(|cx| InputState::new(window, cx))` makes the state, and
  `Input::new(&state)` draws it. a multi-line field is `TextareaState` and
  `Textarea` in the same module (not run).
- timer task: `window.spawn(cx, async move |cx| loop {
  cx.background_executor().timer(Duration::from_secs(1)).await;
  let _ = entity.update(cx, |this, cx| { ...; cx.notify(); });
  }).detach()`.
- Dock reopen: `app.on_reopen(|cx| { ... })` on the value from
  `gpui_platform::application()`, before `app.run`. it compiled. a click
  on the Dock icon was not tested, because the spike had no screen.
- tests: the dev dependency line is
  `gpui = { package = "gpui-pre", version = "=0.3.11", features =
  ["test-support"] }` (one line in `Cargo.toml`).
  `#[gpui::test] fn t(cx: &mut TestAppContext)`, with `use
  gpui::{AppContext, TestAppContext}`. do not write `use gpui::*` in the
  test module: the glob import makes `#[test]` resolve to `gpui::test`,
  and the build stops with "recursion limit reached".

## phase 4 design: groups

the owner approved this section on 2026-11-08. it fills the info panel
of a group. `im-core` and `im-app` already have each action; the work is
in `im-gui`. a section shows only when the own role has its right.

- members (each role): name or alias, own name as a grey hint (`!` for
  a clash), role, verified mark.
- member menu: Verify, Set alias, Role (owner, admin, member, reader)
  with `GRANT`, Remove with `REMOVE`.
- invite (`INVITE`): a one-time code with QR and Copy; a link form with
  uses and days, and the fixed rule "Each join needs approval by an
  owner or admin" (admission update of 2026-11-08).
- invitations (`INVITE`): live codes and links with kind, uses left, and
  expiry; Revoke.
- requests (owner, or admin with `INVITE`): waiting join requests by
  name; Approve, Reject;
  a count in the chat header.
- group title (`EDIT`): a field for all members.
- admin rights (owner): check boxes for the rights of the admin role.
- my name (each role): the own name in the group, done in the redesign.
- leave (each role): Leave with a confirmation; an owner sees a hint to
  give the owner role first.

- the member menu opens with a right click, with Shift-F10 on the
  member in focus, and with Enter. Up and Down move in the member list.
- Set alias and the link form are small sheets with Enter to confirm
  and Esc to close.
- Revoke, Approve, and Reject send the 1-based place of the row in the
  last snapshot, as the terminal commands do. a list that changes
  between the frame and the click can hit another row; the core checks
  the right again, and the list is short. actions by ID are a later
  change of `im-core`.
- Remove and Leave have a confirmation with Cancel as the default.
- the answers are the notices of the terminal client, shown as toasts.

tests: pure models for the member rows (alias, hint, clash, role, own
member) and for the visible sections of each role; GPUI tests that each
button performs its `Action`; a stand run with a group of three where
alice is the owner.

## links and references

- [GPUI](https://www.gpui.rs/)
- [gpui-component](https://github.com/longbridge/gpui-component)
- [security-framework](https://crates.io/crates/security-framework)
- [objc2](https://github.com/madsmtm/objc2)
- [groups design](2026-11-03-groups-design.md)
- [console UI design](2026-10-31-console-ui-design.md)
- [threat model](../../threat-model.md)
