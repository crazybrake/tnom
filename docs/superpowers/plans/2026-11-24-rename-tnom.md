# rename to tnom implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** each name that a person sees, types, or configures is `tnom`, and
each new code starts with `tnom:`.

**Architecture:** all product names and environment names come from
[brand.rs](../../../crates/im-core/src/brand.rs); the names that are
written outside it now move into it. the code prefix is `PREFIX` in
[envelope.rs](../../../crates/im-wire/src/envelope.rs); each place that
builds or looks for a code uses `PREFIX`, not a literal. no migration and
no read of old names.

**Tech Stack:** Rust workspace (clap, tracing, GPUI), shell and Python
scripts, markdown documents.

**Spec:** [rename to tnom](../specs/2026-11-24-rename-tnom-design.md)

## Global Constraints

- short name `tnom`; full name "Trust No One Messenger".
- executables: `tnom` (crate `im-tui`), `tnom-gui` (crate `im-gui`),
  `tnomd` (crate `im-server`).
- environment: `IM_*` becomes `TNOM_*`, `IMD_*` becomes `TNOMD_*`
  (`TNOM_PROFILE`, `TNOM_LOG`, `TNOM_DEBUG_ENDPOINT`, `TNOM_DEBUG_PIN`,
  `TNOM_DEBUG_ENROLLMENT`, `TNOMD_PROFILE`, `TNOMD_LOG`, `TNOMD_LISTEN`,
  `TNOMD_PUBLIC_ENDPOINT`, `TNOMD_PASSWORD_FILE`). the test-only
  `IM_TEST_PANIC` and the build value `IM_BUILD` and `IM_COMMIT` are
  internal and stay; `IM_NO_SIGN` of `scripts/sign-gui.sh` becomes
  `TNOM_NO_SIGN`.
- profile directories: `~/.local/share/tnom/`, `~/.local/share/tnomd/`.
- systemd credential `tnomd-password`; Keychain service `tnom`.
- code prefix `tnom:`. an `im:` text is not read: it is no code.
- no migration: no old path, no old environment name, no old Keychain item,
  no old prefix is read.
- crate names (`im-core`, `im-gui`, ...) and format identifiers
  (`im-code-envelope-v1` and the other key domains, magics such as
  `IMINV010`, the forms `imv1:` and `ims1:`) stay.
- the iOS client (`apps/ios`, branch `feat/ios-client`) is out.
- plans and specs of earlier stages and `docs/evidence/` keep the old
  names: they are history.

## Review Focus

1. the log filter: `OWN_MODULES` in `im-cli/src/logging.rs` names the
   module roots of the executables (`im`, `imd`). with new executable names
   the root of each executable is `tnom`, `tnomd`, `tnom_gui`; an old list
   turns off the logs of the executables. task 1 adds a test.
2. the composer warning: `find_code` (`commands.rs` line 334) looks for
   words that start with the literal `"im:"`. a missed literal lets a
   `tnom:` code go into a chat with no warning. task 2 adds a test.
3. the macOS runner: `scripts/sign-gui.sh` signs only a program named
   `im-gui` (`case`). a missed name runs `tnom-gui` unsigned, and each
   start asks for the Keychain again. task 1 changes its test script.
4. a test that builds a plain old code with `format!("im:{}", ...)` (for
   "older version") must use `PREFIX`, else it tests a text that is no code
   and passes for the wrong reason. task 2 names these.
5. the `--help` text of each executable shows the new environment names and
   the new default path. task 1 checks it in the CLI tests.

---

### Task 1: the names of the programs, variables, and paths

**Files:**

- Modify: `crates/im-core/src/brand.rs`
- Modify: `crates/im-tui/Cargo.toml`, `crates/im-gui/Cargo.toml`,
  `crates/im-server/Cargo.toml` (the `[[bin]] name` only; the package names
  stay)
- Modify: `crates/im-tui/src/main.rs`, `crates/im-gui/src/main.rs`,
  `crates/im-server/src/main.rs` (clap `name` and `about`,
  `IMD_PASSWORD_FILE`, `CREDENTIAL`)
- Modify: `crates/im-cli/src/logging.rs` (`OWN_MODULES`)
- Modify: `crates/im-gui/src/platform/macos.rs` (`SERVICE`),
  `crates/im-gui/src/platform/mod.rs` (`app_name`),
  `crates/im-gui/src/views/onboarding.rs` line 150,
  `crates/im-gui/src/views/about.rs`
- Modify: `scripts/sign-gui.sh`, `scripts/tests/sign-gui-cleans.sh`,
  `.cargo/config.toml` (comment), `scripts/prove_first_chat.py`
- Modify: `tools/gui-stand/` texts that name the program (comments and the
  demo text only)
- Test: `crates/im-core/tests/paths.rs`, `crates/im-tui/tests/cli.rs`,
  `crates/im-tui/tests/terminal.rs`,
  `crates/im-server/tests/server_process.rs`,
  `crates/im-gui/tests/fonts.rs`, `crates/im-cli/src/logging.rs` (unit),
  `crates/im-gui/src/platform/mod.rs` (unit)

**Interfaces:**

- Produces in `brand.rs`: `NAME = "tnom"`, `SERVER_NAME = "tnomd"`,
  `DISPLAY_NAME = "tnom"`, new `GUI_NAME: &str = "tnom-gui"`, new
  `FULL_NAME: &str = "Trust No One Messenger"`, new
  `PASSWORD_FILE_ENV: &str = "TNOMD_PASSWORD_FILE"`, new
  `CREDENTIAL: &str = "tnomd-password"`, new
  `KEYCHAIN_SERVICE: &str = "tnom"`, and each `*_ENV` with its new value.
  the module comment says that format identifiers stay.
- Produces: `CARGO_BIN_EXE_tnom`, `CARGO_BIN_EXE_tnom-gui`,
  `CARGO_BIN_EXE_tnomd` for the tests.

- [ ] **Step 1: change the expected values of the tests first**

  `paths.rs`: each `/h/.local/share/im/...` becomes
  `/h/.local/share/tnom/...`, each `.../imd/...` becomes `.../tnomd/...`.
  `server_process.rs`: the paths, `"tnomd-password"`,
  `"TNOMD_PASSWORD_FILE"`, `CARGO_BIN_EXE_tnomd`. `im-tui/tests/cli.rs` and
  `terminal.rs`: `CARGO_BIN_EXE_tnom` and the path. `fonts.rs`:
  `CARGO_BIN_EXE_tnom-gui`. `platform/mod.rs`:
  `app_name(profile) == "tnom: work"`,
  `app_name(Path::new("/")) == "tnom"`. add to `cli.rs`: the `--help` of
  `tnom` contains `TNOM_PROFILE` and not `IM_PROFILE`; add to
  `server_process.rs`: the `--help` of `tnomd` contains
  `TNOMD_PASSWORD_FILE`.

- [ ] **Step 2: add the log filter test** in `logging.rs` unit tests:
      `is_own("tnom")`, `is_own("tnomd::x")`, `is_own("tnom_gui")` are
      true; `is_own("im")` is false.

- [ ] **Step 3: run the tests to see them fail**

  Run: `cargo test -q -p im-core --test paths` and
  `cargo test -q -p im-cli --lib` Expected: FAIL on the old paths and on
  `is_own("tnom")`.

- [ ] **Step 4: change the code**

  `brand.rs` as in Interfaces. the three `[[bin]] name`. clap:
  `name = brand::NAME` (already), `brand::GUI_NAME` for the GUI, and an
  `about` that starts with `FULL_NAME` (for example "Trust No One
  Messenger: terminal client"). `IMD_PASSWORD_FILE` and the help text at
  `main.rs` lines 64 and 538 to 542 use `PASSWORD_FILE_ENV`; `CREDENTIAL`
  comes from `brand`. `OWN_MODULES`: replace `"im"`, `"imd"` by `"tnom"`,
  `"tnomd"`, `"tnom_gui"` (the array grows to 11). `SERVICE` is
  `brand::KEYCHAIN_SERVICE`. `app_name` and `onboarding.rs` line 150 use
  `DISPLAY_NAME`. the About window shows `FULL_NAME` under its title.
  `sign-gui.sh`: the `case` matches `tnom-gui`, `--identifier tnom-gui`,
  the identity "tnom local signing", the temp name `tnom-sign`,
  `TNOM_NO_SIGN`. `prove_first_chat.py`: the executables `tnom`, `tnomd`,
  `TNOM_PROFILE`, `.local/share/tnom`.

- [ ] **Step 5: run the tests of the task**

  Run: `cargo test -q -p im-core --test paths`,
  `cargo test -q -p im-cli --lib`, `cargo test -q -p im-tui --test cli`,
  `cargo test -q -p im-tui --test terminal`,
  `cargo test -q -p im-server --test server_process`,
  `cargo test -q -p im-gui --lib platform`,
  `cargo test -q -p im-gui --test fonts`,
  `sh scripts/tests/sign-gui-cleans.sh` Expected: PASS.

- [ ] **Step 6: look for old names that are left**

  Run:
  `rg -n '"(im|imd|im-gui)"|IM_PROFILE|IM_LOG|IM_DEBUG|IMD_|\.local/share/imd?\b|imd-password|IM_NO_SIGN' crates scripts tools .cargo -g '!**/target/**'`
  Expected: no line, except package names in `Cargo.toml` and history
  comments.

- [ ] **Step 7: the menu bar name.** start `cargo run -p im-gui` and look
      at the app menu. when it shows `tnom`, the backlog line "the GUI
      process name in the menu bar is still im-gui" is done (task 3 removes
      it); when it shows `tnom-gui`, report it, and task 3 keeps the line
      with the new name.

- [ ] **Step 8: commit** with the message
      `feat: the programs, variables, and paths are named tnom`.

### Task 2: the code prefix `tnom:`

**Files:**

- Modify: `crates/im-wire/src/envelope.rs` (`PREFIX` and its tests),
  `crates/im-wire/src/voucher.rs` (tests)
- Modify: `crates/im-app/src/commands.rs` line 334 (use `PREFIX`),
  `crates/im-app/src/onboard.rs` line 144
- Modify: `crates/im-gui/src/views/new_chat.rs` line 77 and `devices.rs`
  line 105 (placeholder `format!("{PREFIX}...")`)
- Modify the tests that build or check a code:
  `crates/im-core/src/{codes.rs,group/contact.rs,group/link_code.rs}`
  (unit), `crates/im-core/tests/contact.rs`,
  `crates/im-tui/src/{setup.rs,app.rs}` (unit),
  `crates/im-tui/tests/screen.rs`,
  `crates/im-gui/src/views/{new_chat,devices,shell}.rs`,
  `crates/im-gui/src/model/{qr,composer,unlock}.rs` (unit),
  `crates/im-app/tests/{state,views,commands}.rs`,
  `crates/im-evidence/tests/{chat_view,access,devices,direct_chat,groups,profile}.rs`

**Interfaces:**

- Consumes: nothing of task 1.
- Produces: `im_wire::envelope::PREFIX == "tnom:"`.

- [ ] **Step 1: write the failing tests** in `envelope.rs` unit tests:

```rust
#[test]
fn a_code_starts_with_tnom() {
    let t = seal(b"IMINV008 body").unwrap();
    assert!(t.starts_with("tnom:"));
}

#[test]
fn an_im_text_is_no_code() {
    let t = seal(b"IMINV008 body").unwrap();
    let old = format!("im:{}", &t["tnom:".len()..]);
    assert!(open(&old).is_none());
}
```

use the real seal function of the module and a body it takes. and in
`crates/im-app/tests/commands.rs`: `a_tnom_code_in_a_sentence_is_a_secret`
(a sentence with a real contact code gives `SecretKind::ChatCode`), and
`an_im_word_is_no_code` (`"see im:" + 70 letters` gives no secret kind).

- [ ] **Step 2: run them to see them fail**

  Run: `cargo test -q -p im-wire --lib envelope` Expected: FAIL: the code
  starts with `im:`.

- [ ] **Step 3: change the code.** `PREFIX = "tnom:"`; `commands.rs` line
      334 uses `im_wire::envelope::PREFIX`; `onboard.rs` line 144 and the
      two placeholders use `PREFIX`.

- [ ] **Step 4: change the tests of the files above.** a test that builds a
      code text (`format!("im:{}", ...)`, a plain old magic for "older
      version") uses `PREFIX`; a test that checks a visible text uses the
      literal `"tnom:"`; a test that wants a text that is no code
      (`"im:abc"`, `"im:junk"`) keeps a text that is no code: change it to
      `"tnom:abc"` so that it still tests the bad body after a right
      prefix. the composer test texts `"see im:..."` in `app.rs` and
      `shell.rs` become `"see tnom:..."`.

- [ ] **Step 5: look for literals that are left**

  Run: `rg -n '"im:|im:\{|\bim:[A-Za-z]' crates --type rust` Expected: only
  the new `an_im_text_is_no_code` and `an_im_word_is_no_code`.

- [ ] **Step 6: run the tests of the task**

  Run: `cargo test -q -p im-wire --lib`,
  `cargo test -q -p im-core --lib codes`,
  `cargo test -q -p im-core --lib contact`,
  `cargo test -q -p im-core --lib link_code`,
  `cargo test -q -p im-core --test contact`,
  `cargo test -q -p im-app --tests`, `cargo test -q -p im-tui --lib`,
  `cargo test -q -p im-tui --test screen`, `cargo test -q -p im-gui --lib`,
  and each changed `im-evidence` file:
  `cargo test -q -p im-evidence --test chat_view` (and `access`, `devices`,
  `direct_chat`, `groups`, `profile`). Expected: PASS.

- [ ] **Step 7: commit** with the message `feat: codes start with tnom:`.

### Task 3: the documents

**Files:**

- Modify: `README.md`, `AGENTS.md`, `TESTING.md`, `docs/code-map.md`,
  `docs/features.md`, `docs/protocol.md`, `docs/storage.md`,
  `docs/threat-model.md`, `docs/server-service.md`, `docs/release.md`,
  `docs/backlog.md`, `BUGS.md`, `docs/evidence/gui-manual-check.md`,
  `docs/superpowers/README.md`
- Do not change: `docs/superpowers/plans/`, `docs/superpowers/specs/`
  (other than this stage), `docs/evidence/` other than
  `gui-manual-check.md` (a check list that a person runs now),
  `docs/handoff.md`.

- [ ] **Step 1: change each name** of the Global Constraints in the
      documents above: the executables, the environment names, the paths,
      the credential, the prefix `tnom:` in examples and in the code
      envelope text of `protocol.md` and `features.md`. a crate name
      (`im-core`) and a format identifier stay. README.md names the full
      name "Trust No One Messenger" once at the top, and each flag keeps
      its default and example (AGENTS.md rule).

- [ ] **Step 2: the scope and the records.** `release.md`: the rename to
      `tnom` is in 0.1 (remove "the product name" from "out of 0.1", add a
      line to the scope), and the executables in the scope and the
      scenarios are `tnom` and `tnom-gui`. `BUGS.md`: the entry "the iPhone
      camera opens an invitation QR code in Messages" stays open, because
      the iOS client must still register `tnom:`; change its fix to "the
      prefix is `tnom:` on master; the iOS client registers it ([backlog],
      iOS)". `backlog.md`: the item "product name" goes, except the menu
      bar line when task 1 step 7 found `tnom-gui`.
      `superpowers/README.md`: the row "rename to tnom" names the plan and
      the state.

- [ ] **Step 3: format the documents.** use the `rumdl` command of the
  global rules (line length 75) on each changed document, and check the
  links.

  Run:
  `rg -n '\bimd\b|\bim-gui\b|IM_PROFILE|IMD_|\bim:' README.md AGENTS.md TESTING.md BUGS.md docs -g '!docs/superpowers/plans/**' -g '!docs/superpowers/specs/**' -g '!docs/evidence/0*' -g '!docs/handoff.md'`
  Expected: only crate names, format identifiers, and lines that name the
  old prefix on purpose (the BUGS entry, the spec).

- [ ] **Step 4: commit** with the message
      `docs: the product is named tnom`.

### Final checks

- [ ] `cargo fmt --all --check` and
      `cargo clippy --locked --workspace --all-targets -- -D warnings`: no
      output.
- [ ] `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`: each
      test passes (the prefix is a shared form).
- [ ] `.cache/pty-venv/bin/python scripts/prove_first_chat.py --probe-burst`
      with the new executable names: each check passes.
- [ ] a whole-branch review; then the owner checks on live devices: a new
      contact code starts with `tnom:`, `tnom --help` names `TNOM_PROFILE`,
      the macOS menu shows the name of task 1 step 7.
