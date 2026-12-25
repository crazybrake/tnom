use std::process::{Command, Stdio};

#[test]
fn help_explains_required_operator_options() {
    let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("--profile"));
    assert!(text.contains("--listen"));
    assert!(text.contains("--setup"));
}

#[test]
fn first_creation_requires_explicit_setup_without_secret_prompt() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("private-profile-marker");
    let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
        .arg("--profile")
        .arg(&profile)
        .args(["--listen", "127.0.0.1:0"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!profile.exists());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("setup is required"));
    assert!(!stderr.contains("private-profile-marker"));
    assert!(!stderr.contains("Password"));
}

#[test]
fn invalid_arguments_never_echo_supplied_secret_text() {
    let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
        .arg("private-argument-marker")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains("private-argument-marker"));
}

#[test]
fn access_flags_are_checked_at_start() {
    let cases: [(&[&str], &str); 7] = [
        (&["--chat-budget", "10"], "chat budget"),
        (&["--invite-start", "30"], "invitations at the start"),
        (&["--token-batch", "0"], "invalid value"),
        (&["--token-batch", "501"], "invalid value"),
        (&["--invite-refill-days", "0"], "invalid value"),
        (&["--token-period-days", "3651"], "invalid value"),
        (&["--daily-registrations", "0"], "greater than 0"),
    ];
    for (flags, text) in cases {
        let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
            .args(flags)
            .arg("--check")
            .env("HOME", "/nonexistent")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(64), "{flags:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(text), "{flags:?}: {stderr}");
    }
}

#[test]
fn store_flags_are_checked_at_start() {
    for flags in [
        ["--transfer-log-bytes", "2048"],
        ["--transfer-rate", "64MB"],
        ["--total-bytes", "1.5GiB"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
            .args(flags)
            .arg("--check")
            .env("HOME", "/nonexistent")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(64), "{flags:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("invalid value"), "{flags:?}: {stderr}");
    }
}

#[test]
fn the_transfer_reserve_must_leave_room_for_chats() {
    let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
        .args(["--total-bytes", "2GiB", "--check"])
        .env("HOME", "/nonexistent")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(64));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("room stays for the chats"), "{stderr}");
}

#[test]
fn help_shows_the_store_flags_with_their_defaults() {
    let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
        .arg("--help")
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    for part in [
        "--transfer-log-bytes",
        "[default: 2GiB]",
        "--transfer-rate",
        "[default: 64MiB]",
        "--total-bytes",
        "[default: 8GiB]",
        "--transfer-total-bytes",
        "[default: 4GiB]",
        "--objects-endpoint",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn help_shows_the_access_flags_with_their_defaults() {
    let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
        .arg("--help")
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    for flag in [
        "--chat-budget",
        "--invite-start",
        "--invite-refill-days",
        "--invite-max",
        "--invite-delay-days",
        "--daily-registrations",
        "--token-batch",
        "--token-period-days",
        "--voucher",
        "--stats",
    ] {
        assert!(text.contains(flag), "{flag}");
    }
    assert!(text.contains("[default: 1000]"), "{text}");
}

#[test]
fn stats_command_needs_no_password() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("server");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_tnomd"))
            .env_clear()
            .env("HOME", root.path())
            .arg("-p")
            .arg(&profile)
            .arg("--stats")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    // no file yet: a clear message
    let output = run();
    assert_eq!(output.status.code(), Some(78));
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("No statistics yet"), "{text}");
    assert!(!text.contains("Password"), "{text}");
    let mut stats = im_server::stats::Stats {
        live_logs: 7,
        stored_bytes: 3 << 20,
        total_limit: 8 << 30,
        ..Default::default()
    };
    stats.daily.push(im_server::stats::DayRow {
        date: "2024-10-04".into(),
        registrations: 12,
        exchanged: 5,
        ..Default::default()
    });
    std::fs::create_dir_all(&profile).unwrap();
    im_server::stats::write(&profile, &stats).unwrap();
    let output = run();
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("2024-10-04"), "{text}");
    assert!(text.contains("registrations"), "{text}");
    assert!(text.contains("exchanged"), "{text}");
    assert!(text.contains("live logs: 7"), "{text}");
    assert!(text.contains("3.0 MiB of 8192 MiB"), "{text}");
}

mod operator {
    use std::ffi::CString;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    const PASSWORD: &str = "synthetic operator password";

    fn cstring(text: &[u8]) -> CString {
        CString::new(text).unwrap()
    }

    // Runs setup in a PTY, because the enrollment value goes only to the
    // controlling terminal. Returns the pin that the server printed.
    fn setup(home: &Path, profile: Option<&Path>) -> String {
        let binary = cstring(env!("CARGO_BIN_EXE_tnomd").as_bytes());
        let mut owned = vec![binary.clone(), cstring(b"--setup")];
        owned.push(cstring(b"-l"));
        owned.push(cstring(b"127.0.0.1:0"));
        if let Some(profile) = profile {
            owned.push(cstring(b"-p"));
            owned.push(cstring(profile.as_os_str().as_bytes()));
        }
        let mut pointers: Vec<*const libc::c_char> =
            owned.iter().map(|arg| arg.as_ptr()).collect();
        pointers.push(std::ptr::null());
        let home_entry =
            [b"HOME=".as_slice(), home.as_os_str().as_bytes()].concat();
        let env = [cstring(&home_entry)];
        let env_pointers = [env[0].as_ptr(), std::ptr::null()];
        let mut master = 0;
        // SAFETY: the child calls only execve and _exit, and all pointers
        // stay valid until the call returns.
        let pid = unsafe {
            let pid = libc::forkpty(
                &mut master,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if pid == 0 {
                libc::execve(
                    binary.as_ptr(),
                    pointers.as_ptr().cast(),
                    env_pointers.as_ptr().cast(),
                );
                libc::_exit(127);
            }
            libc::fcntl(master, libc::F_SETFL, libc::O_NONBLOCK);
            pid
        };
        let mut output = Vec::new();
        let read_until = |output: &mut Vec<u8>, needle: &[u8]| {
            let deadline = Instant::now() + Duration::from_secs(60);
            let mut buffer = [0u8; 1024];
            while Instant::now() < deadline {
                if output.windows(needle.len()).any(|p| p == needle) {
                    return;
                }
                // SAFETY: the buffer pointer and length are valid.
                let count = unsafe {
                    libc::read(master, buffer.as_mut_ptr().cast(), 1024)
                };
                if count > 0 {
                    output.extend_from_slice(&buffer[..count as usize]);
                } else {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            panic!("no {needle:?} in output");
        };
        read_until(&mut output, b"Password:");
        let line = format!("{PASSWORD}\n");
        // SAFETY: the pointer and length describe the line.
        unsafe { libc::write(master, line.as_ptr().cast(), line.len()) };
        read_until(&mut output, b"Listening:");
        let text = String::from_utf8_lossy(&output).into_owned();
        let pin = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("Pin: "))
            .unwrap()
            .to_owned();
        // SAFETY: pid is the child from forkpty.
        unsafe {
            libc::kill(pid, libc::SIGTERM);
            let mut buffer = [0u8; 1024];
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut status = 0;
            while Instant::now() < deadline {
                libc::read(master, buffer.as_mut_ptr().cast(), 1024);
                if libc::waitpid(pid, &mut status, libc::WNOHANG) != 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            libc::kill(pid, libc::SIGKILL);
            libc::close(master);
        }
        pin
    }

    fn imd(home: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tnomd"));
        command
            .env_clear()
            .env("HOME", home)
            .args(["--password-fd", "0"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn start(mut command: Command) -> Child {
        let mut child = command.spawn().unwrap();
        let line = format!("{PASSWORD}\n");
        // A process that stops early does not read this, which is not an
        // error here. The test checks the exit code.
        let _ = child.stdin.take().unwrap().write_all(line.as_bytes());
        child
    }

    fn finish(command: Command) -> std::process::Output {
        start(command).wait_with_output().unwrap()
    }

    fn signal(child: &Child, value: libc::c_int) {
        // SAFETY: the pid belongs to the running child.
        unsafe { libc::kill(child.id() as libc::pid_t, value) };
    }

    fn wait_for(path: &Path, needle: &str) -> bool {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            if text.contains(needle) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    fn prepared() -> (tempfile::TempDir, PathBuf, String) {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("server");
        let pin = setup(root.path(), Some(&profile));
        (root, profile, pin)
    }

    #[test]
    fn help_shows_defaults() {
        let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
            .arg("--help")
            .env("HOME", "/h")
            .env_remove("XDG_DATA_HOME")
            .env_remove("STATE_DIRECTORY")
            .output()
            .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("/h/.local/share/tnomd/default"), "{text}");
        assert!(text.contains("127.0.0.1:7443"), "{text}");
        assert!(text.contains("Trust No One Messenger"), "{text}");
        assert!(text.contains("TNOMD_PASSWORD_FILE"), "{text}");
        assert!(text.contains("TNOMD_PROFILE"), "{text}");
    }

    #[test]
    fn default_profile_is_created_in_the_home_directory() {
        let root = tempfile::tempdir().unwrap();
        setup(root.path(), None);
        let profile = root.path().join(".local/share/tnomd/default");
        assert!(profile.join("vault.db").exists());
    }

    #[test]
    fn imd_listen_env_is_used() {
        let (root, profile, _) = prepared();
        let log = root.path().join("log");
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile);
        command.env(im_core::brand::LISTEN_ENV, "127.0.0.1:0");
        command.arg("--log-file").arg(&log).arg("-v");
        let child = start(command);
        assert!(wait_for(&log, "listening\n"));
        signal(&child, libc::SIGTERM);
        let output = child.wait_with_output().unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("Listening: 127.0.0.1:"), "{text}");
    }

    #[test]
    fn check_validates_and_exits_0_without_a_listener() {
        let (root, profile, _) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        let output = finish(command);
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(!text.contains("Listening"), "{text}");
    }

    /// A v3 onion name of the tests: 56 characters of base32.
    const ONION: &str =
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaam2dqd.onion";

    #[test]
    fn an_onion_public_endpoint_is_accepted() {
        let (root, profile, _) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.args(["--public-endpoint", &format!("{ONION}:443")]);
        command.args(["--objects-endpoint", &format!("{ONION}:8443")]);
        let output = finish(command);
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(0), "{stderr}");
    }

    #[test]
    fn a_public_endpoint_with_no_port_is_refused() {
        let (root, profile, _) = prepared();
        for endpoint in [ONION, "gw.test:", "gw.test:0", "gw.test:http"] {
            for flag in ["--public-endpoint", "--objects-endpoint"] {
                let mut command = imd(root.path());
                command.arg("-p").arg(&profile).arg("--check");
                command.args([flag, endpoint]);
                let output = finish(command);
                assert_eq!(
                    output.status.code(),
                    Some(64),
                    "{flag} {endpoint}"
                );
                let stderr = String::from_utf8(output.stderr).unwrap();
                assert!(
                    stderr.contains("must be HOST:PORT"),
                    "{flag} {endpoint}: {stderr}"
                );
            }
        }
    }

    #[test]
    fn a_short_onion_name_is_refused() {
        let (root, profile, _) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.args(["--public-endpoint", "abc.onion:443"]);
        let output = finish(command);
        assert_eq!(output.status.code(), Some(64));
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains("The onion address must be a v3 address"),
            "{stderr}"
        );
    }

    #[test]
    fn an_onion_server_with_a_direct_objects_endpoint_is_refused() {
        let (root, profile, _) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.args(["--public-endpoint", &format!("{ONION}:443")]);
        command.args(["--objects-endpoint", "203.0.113.5:8443"]);
        let output = finish(command);
        assert_eq!(output.status.code(), Some(64));
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains(
                "With an onion public endpoint, the objects endpoint must \
                 be an onion address"
            ),
            "{stderr}"
        );
    }

    #[test]
    fn a_newer_database_stops_tnomd() {
        let (root, profile, _) = prepared();
        let mut vault =
            im_core::vault::Vault::open(&profile, PASSWORD.as_bytes())
                .unwrap();
        vault
            .transaction(|conn| {
                conn.pragma_update(None, "user_version", 99)?;
                Ok(())
            })
            .unwrap();
        drop(vault);
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        let mut child = command.spawn().unwrap();
        let typed = format!("{PASSWORD}\n");
        child.stdin.take().unwrap().write_all(typed.as_bytes()).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(78));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(
            text.contains("made by a newer version of tnomd"),
            "{text}"
        );
    }

    /// `tnomd` with no password fd and no terminal: stdin is empty.
    fn service(home: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tnomd"));
        command
            .env_clear()
            .env("HOME", home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn password_file(dir: &Path, mode: u32) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("tnomd-password");
        std::fs::write(&path, format!("{PASSWORD}\n")).unwrap();
        std::fs::set_permissions(
            &path,
            std::fs::Permissions::from_mode(mode),
        )
        .unwrap();
        path
    }

    // The enrollment secret, as `--show-enrollment` shows it on a PTY.
    fn shown_enrollment(
        home: &Path,
        profile: &Path,
        file: &Path,
    ) -> String {
        let binary = cstring(env!("CARGO_BIN_EXE_tnomd").as_bytes());
        let owned = [
            binary.clone(),
            cstring(b"--show-enrollment"),
            cstring(b"-p"),
            cstring(profile.as_os_str().as_bytes()),
            cstring(b"--password-file"),
            cstring(file.as_os_str().as_bytes()),
        ];
        let mut pointers: Vec<*const libc::c_char> =
            owned.iter().map(|arg| arg.as_ptr()).collect();
        pointers.push(std::ptr::null());
        let home_entry =
            [b"HOME=".as_slice(), home.as_os_str().as_bytes()].concat();
        let env = [cstring(&home_entry)];
        let env_pointers = [env[0].as_ptr(), std::ptr::null()];
        let mut master = 0;
        // SAFETY: the child calls only execve and _exit, and all pointers
        // stay valid until the call returns.
        let pid = unsafe {
            let pid = libc::forkpty(
                &mut master,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if pid == 0 {
                libc::execve(
                    binary.as_ptr(),
                    pointers.as_ptr().cast(),
                    env_pointers.as_ptr().cast(),
                );
                libc::_exit(127);
            }
            libc::fcntl(master, libc::F_SETFL, libc::O_NONBLOCK);
            pid
        };
        let mut output = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut buffer = [0u8; 1024];
        let mut status = 0;
        // SAFETY: the buffer pointer and length are valid; pid is the
        // child from forkpty.
        unsafe {
            while Instant::now() < deadline {
                let count =
                    libc::read(master, buffer.as_mut_ptr().cast(), 1024);
                if count > 0 {
                    output.extend_from_slice(&buffer[..count as usize]);
                    continue;
                }
                if libc::waitpid(pid, &mut status, libc::WNOHANG) != 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            libc::close(master);
        }
        let text = String::from_utf8_lossy(&output).into_owned();
        text.lines()
            .find_map(|line| line.trim().strip_prefix("Enrollment: "))
            .unwrap_or_else(|| panic!("no enrollment in {text:?}"))
            .to_owned()
    }

    // `tnomd --setup` with no controlling terminal: the output until
    // `Listening:`, then standard error after a stop.
    fn setup_with_no_terminal(
        home: &Path,
        profile: &Path,
        file: &Path,
    ) -> (String, String) {
        use std::io::{BufRead, BufReader, Read};
        use std::os::unix::process::CommandExt;
        let mut command = service(home);
        command
            .arg("--setup")
            .args(["-l", "127.0.0.1:0"])
            .arg("-p")
            .arg(profile)
            .arg("--password-file")
            .arg(file);
        // SAFETY: setsid is safe to call between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let mut child = command.spawn().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut out = String::new();
        loop {
            let mut line = String::new();
            if stdout.read_line(&mut line).unwrap() == 0 {
                break;
            }
            out.push_str(&line);
            if line.starts_with("Listening:") {
                break;
            }
        }
        signal(&child, libc::SIGTERM);
        let mut err = String::new();
        child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
        child.wait().unwrap();
        (out, err)
    }

    const NO_TERMINAL: &str = "The enrollment secret is not shown: no \
        terminal. Show it with tnomd --show-enrollment on a terminal.";

    #[test]
    fn setup_with_no_terminal_makes_the_profile_and_serves() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("server");
        let file = password_file(root.path(), 0o600);
        let (out, err) =
            setup_with_no_terminal(root.path(), &profile, &file);
        assert!(out.contains("Listening:"), "{out} {err}");
        let created = format!(
            "Profile created at {}. {NO_TERMINAL}",
            profile.display()
        );
        assert!(err.contains(&created), "{err}");
        let secret = shown_enrollment(root.path(), &profile, &file);
        assert!(!out.contains(&secret) && !err.contains(&secret));
    }

    #[test]
    fn setup_with_no_terminal_on_an_existing_profile_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("server");
        let file = password_file(root.path(), 0o600);
        setup_with_no_terminal(root.path(), &profile, &file);
        let first = shown_enrollment(root.path(), &profile, &file);
        let (out, err) =
            setup_with_no_terminal(root.path(), &profile, &file);
        assert!(out.contains("Listening:"), "{out} {err}");
        assert!(!err.contains("Profile created"), "{err}");
        assert_eq!(shown_enrollment(root.path(), &profile, &file), first);
        assert!(!out.contains(&first) && !err.contains(&first));
    }

    #[test]
    fn imd_starts_from_a_password_file() {
        let (root, profile, _) = prepared();
        let file = password_file(root.path(), 0o600);
        let mut command = service(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.arg("--password-file").arg(&file);
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
    }

    #[test]
    fn imd_starts_from_imd_password_file() {
        let (root, profile, _) = prepared();
        let file = password_file(root.path(), 0o600);
        let mut command = service(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.env("TNOMD_PASSWORD_FILE", &file);
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
    }

    #[test]
    fn imd_starts_from_a_systemd_credential() {
        let (root, profile, _) = prepared();
        let dir = root.path().join("credentials");
        std::fs::create_dir(&dir).unwrap();
        password_file(&dir, 0o400);
        let mut command = service(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.env("CREDENTIALS_DIRECTORY", &dir);
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
    }

    #[test]
    fn a_password_file_that_others_can_write_is_refused() {
        let (root, profile, _) = prepared();
        let file = password_file(root.path(), 0o622);
        let mut command = service(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.arg("--password-file").arg(&file);
        let output = command.output().unwrap();
        assert_ne!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(text.contains("others can write"), "{text}");
        assert!(!text.contains(PASSWORD), "{text}");
    }

    #[test]
    fn a_password_file_that_others_can_read_starts_with_a_warning() {
        let (root, profile, _) = prepared();
        let file = password_file(root.path(), 0o644);
        let mut command = service(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.arg("--password-file").arg(&file);
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(text.contains("others can read"), "{text}");
    }

    #[test]
    fn a_fifo_as_the_password_file_is_refused() {
        let (root, profile, _) = prepared();
        let fifo = root.path().join("fifo");
        let path = cstring(fifo.as_os_str().as_bytes());
        // SAFETY: the path is a valid C string.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        let mut command = service(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        command.arg("--password-file").arg(&fifo);
        let output = command.output().unwrap();
        assert_ne!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(text.contains("not a regular file"), "{text}");
    }

    #[test]
    fn no_terminal_and_no_source_names_the_sources() {
        let (root, profile, _) = prepared();
        let mut command = service(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        let output = command.output().unwrap();
        assert_ne!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stderr).unwrap();
        for name in [
            "--password-fd",
            "--password-file",
            "TNOMD_PASSWORD_FILE",
            "CREDENTIALS_DIRECTORY",
        ] {
            assert!(text.contains(name), "{name}: {text}");
        }
    }

    #[test]
    fn check_with_a_missing_profile_exits_78() {
        let root = tempfile::tempdir().unwrap();
        let mut command = imd(root.path());
        command.arg("-p").arg(root.path().join("none")).arg("--check");
        assert_eq!(finish(command).status.code(), Some(78));
    }

    #[test]
    fn print_pin_is_equal_to_the_listening_pin() {
        let (root, profile, pin) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--print-pin");
        let output = finish(command);
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.trim(), pin);
    }

    #[test]
    fn print_pin_works_while_the_server_runs() {
        let (root, profile, pin) = prepared();
        let log = root.path().join("log");
        let server = running(&log, root.path(), &profile);
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--print-pin");
        let output = finish(command);
        signal(&server, libc::SIGTERM);
        server.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.trim(), pin);
    }

    #[test]
    fn voucher_qr_prints_a_qr_for_each_code_and_needs_voucher() {
        use im_server::voucher::VoucherCode;
        let (root, profile, _pin) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile);
        command.args(["--voucher", "2", "--qr"]);
        command.args(["--public-endpoint", "gw.test:1"]);
        let output = finish(command);
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout).unwrap();
        let codes = text
            .lines()
            .filter(|line| line.starts_with("tnom:"))
            .inspect(|line| {
                VoucherCode::decode(line).unwrap();
            })
            .count();
        assert_eq!(codes, 2);
        assert!(text.contains('\u{2588}') || text.contains('\u{2580}'));
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--qr");
        let output = finish(command);
        assert_eq!(output.status.code(), Some(64));
    }

    #[test]
    fn voucher_prints_codes_that_redeem_once() {
        use im_server::voucher::VoucherCode;
        use im_wire::{Code, Operation, Outcome, Request};
        let (root, profile, pin) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile);
        command.args(["--voucher", "2", "--public-endpoint", "gw.test:1"]);
        let output = finish(command);
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout).unwrap();
        let codes: Vec<VoucherCode> = text
            .lines()
            .map(|line| {
                assert!(line.starts_with("tnom:"), "{line}");
                VoucherCode::decode(line).unwrap()
            })
            .collect();
        assert_eq!(codes.len(), 2);
        assert_ne!(codes[0].right, codes[1].right);
        for code in &codes {
            assert_eq!(code.endpoint, "gw.test:1");
            assert_eq!(code.pin.encode(), pin);
        }
        let vault =
            im_core::vault::Vault::open(&profile, PASSWORD.as_bytes())
                .unwrap();
        let mut service =
            im_server::QueueService::new(vault, None).unwrap();
        let mut redeem = |right: &im_wire::Token| {
            let (blinded, _) = im_token::blind(&mut rand::rngs::OsRng)
                .map(|pair| (vec![pair.0], pair.1))
                .unwrap();
            service
                .handle(Request {
                    version: im_wire::PROTOCOL_VERSION,
                    request_id: 1,
                    operation: Operation::Redeem {
                        right: right.clone(),
                        secret: im_wire::Fixed(rand::random()),
                        blinded,
                    },
                })
                .outcome
        };
        assert!(matches!(redeem(&codes[0].right), Outcome::Ok(_)));
        assert!(matches!(
            redeem(&codes[0].right),
            Outcome::Error(Code::Conflict)
        ));
        assert!(matches!(redeem(&codes[1].right), Outcome::Ok(_)));
    }

    #[test]
    fn voucher_needs_a_profile_and_the_right_password() {
        let (root, profile, _) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).args(["--voucher", "1"]);
        let mut child = command.spawn().unwrap();
        let wrong = b"another synthetic password\n";
        child.stdin.take().unwrap().write_all(wrong).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(77));
        assert!(output.stdout.is_empty());
    }

    #[test]
    fn stats_file_has_mode_0600_and_no_person_data() {
        use std::os::unix::fs::PermissionsExt;
        let (root, profile, _) = prepared();
        let log = root.path().join("log");
        let server = running(&log, root.path(), &profile);
        let file = profile.join("stats.json");
        let deadline = Instant::now() + Duration::from_secs(20);
        while !file.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        signal(&server, libc::SIGTERM);
        server.wait_with_output().unwrap();
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let text = std::fs::read_to_string(&file).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&text).unwrap();
        let mut keys: Vec<_> = value.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "active_logs_30d",
                "active_logs_7d",
                "chat_logs",
                "daily",
                "live_logs",
                "stored_bytes",
                "stored_records",
                "total_limit",
                "transfer_logs",
                "written_at"
            ]
        );
        // each value is a number or a list of rows of numbers; the
        // date of a row is the one text
        for row in value["daily"].as_array().unwrap() {
            assert!(row.as_object().unwrap().iter().all(|(key, v)| {
                v.is_u64() || (key == "date" && v.is_string())
            }));
        }
        assert!(!file.with_extension("json.tmp").exists());
    }

    #[test]
    fn a_held_profile_gives_its_own_error_text() {
        let (root, profile, _) = prepared();
        let log = root.path().join("log");
        let server = running(&log, root.path(), &profile);
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        let output = finish(command);
        signal(&server, libc::SIGTERM);
        server.wait_with_output().unwrap();
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(text.contains("in use by another program"), "{text}");
    }

    #[test]
    fn wrong_password_exits_77() {
        let (root, profile, _) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile).arg("--check");
        let mut child = command.spawn().unwrap();
        let wrong = b"another synthetic password\n";
        child.stdin.take().unwrap().write_all(wrong).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(77));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(text.contains("password is wrong"), "{text}");
    }

    #[test]
    fn password_arguments_are_rejected() {
        let output = Command::new(env!("CARGO_BIN_EXE_tnomd"))
            .args(["--password", "secret-marker"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(64));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(!text.contains("secret-marker"));
    }

    fn running(log: &Path, root: &Path, profile: &Path) -> Child {
        let mut command = imd(root);
        command.arg("-p").arg(profile);
        command.args(["-l", "127.0.0.1:0", "-v"]);
        command.arg("--log-file").arg(log);
        let child = start(command);
        // The earlier "listening on" line precedes signal handlers.
        assert!(wait_for(log, "listening\n"));
        child
    }

    #[test]
    fn the_console_shows_what_the_server_does() {
        use im_core::mailbox::Mailbox;
        use std::io::{BufRead, BufReader};
        let (root, profile, pin) = prepared();
        let mut command = imd(root.path());
        command.arg("-p").arg(&profile);
        command.args(["-l", "127.0.0.1:0", "-v"]);
        let mut child = start(command);
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let endpoint = loop {
            let mut line = String::new();
            assert!(stdout.read_line(&mut line).unwrap() > 0);
            if let Some(found) = line.trim().strip_prefix("Listening: ") {
                break found.to_owned();
            }
        };
        let pin: im_wire::Token =
            serde_json::from_value(serde_json::Value::String(pin.clone()))
                .unwrap();
        let mut mailbox =
            im_net::RemoteMailbox::connect(&endpoint, pin).unwrap();
        mailbox.request(im_wire::Operation::Hello {}).unwrap();
        drop(mailbox);
        std::thread::sleep(Duration::from_millis(300));
        signal(&child, libc::SIGTERM);
        let output = child.wait_with_output().unwrap();
        let text = String::from_utf8(output.stderr).unwrap();
        for needle in [
            "profile opened",
            "listening",
            "connection 1 opened",
            "connection 1: TLS ready",
            "connection 1: hello ok",
            "connection 1 closed",
            "stopping",
        ] {
            assert!(text.contains(needle), "{needle}: {text}");
        }
        let connections: Vec<_> =
            text.lines().filter(|l| l.contains("connection")).collect();
        assert!(
            connections.iter().all(|l| !l.contains("127.0.0.1")),
            "a client address in the log: {text}"
        );
    }

    #[test]
    fn sigterm_stops_with_exit_0() {
        let (root, profile, _) = prepared();
        let log = root.path().join("log");
        let child = running(&log, root.path(), &profile);
        signal(&child, libc::SIGTERM);
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn sighup_opens_the_log_file_again() {
        let (root, profile, _) = prepared();
        let log = root.path().join("log");
        let moved = root.path().join("log.1");
        let child = running(&log, root.path(), &profile);
        std::fs::rename(&log, &moved).unwrap();
        signal(&child, libc::SIGHUP);
        assert!(wait_for(&log, "log file opened again"));
        signal(&child, libc::SIGTERM);
        child.wait_with_output().unwrap();
        assert!(!std::fs::read_to_string(&moved)
            .unwrap()
            .contains("log file opened again"));
    }

    #[test]
    fn sigusr1_writes_counters_to_the_log() {
        let (root, profile, _) = prepared();
        let log = root.path().join("log");
        let child = running(&log, root.path(), &profile);
        signal(&child, libc::SIGUSR1);
        assert!(wait_for(&log, "active"));
        assert!(wait_for(&log, "accepted"));
        signal(&child, libc::SIGTERM);
        child.wait_with_output().unwrap();
    }
}

fn setup_in(profile: &std::path::Path, setup: bool) -> (bool, String) {
    let password = profile.with_extension("password");
    std::fs::write(&password, "synthetic server password").unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    std::fs::set_permissions(&password, mode).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_tnomd"));
    command.arg("--profile").arg(profile);
    command.arg("--password-file").arg(&password);
    // no address to listen at: a profile that opens stops there
    command.args(["--listen", "192.0.2.1:1"]);
    if setup {
        command.arg("--setup");
    }
    let output = command.stdin(Stdio::null()).output().unwrap();
    let text = String::from_utf8(output.stderr).unwrap();
    (output.status.success(), text)
}

#[test]
fn setup_makes_a_profile_in_an_empty_directory() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("server");
    std::fs::create_dir(&profile).unwrap();
    let (_, text) = setup_in(&profile, false);
    assert!(text.contains("setup is required"), "{text}");
    let (_, text) = setup_in(&profile, true);
    assert!(text.contains("listen address"), "{text}");
    assert!(profile.join("key.bin").exists());
}

#[test]
fn setup_refuses_a_directory_with_other_files() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("server");
    std::fs::create_dir(&profile).unwrap();
    std::fs::write(profile.join("notes.txt"), "mine").unwrap();
    let (ok, text) = setup_in(&profile, true);
    assert!(!ok);
    assert!(text.contains("holds other files"), "{text}");
    assert!(!profile.join("key.bin").exists());
    assert!(!profile.join("profile.lock").exists());
}
