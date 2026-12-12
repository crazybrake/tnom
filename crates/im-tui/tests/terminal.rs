use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::time::{Duration, Instant};

const ENTER_ALT: &[u8] = b"\x1b[?1049h";
const LEAVE_ALT: &[u8] = b"\x1b[?1049l";
const PASTE_OFF: &[u8] = b"\x1b[?2004l";

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|part| part == needle)
}

struct Child {
    pid: libc::pid_t,
    master: libc::c_int,
    output: Vec<u8>,
}

fn cstring(text: &[u8]) -> CString {
    CString::new(text).unwrap()
}

// Everything that the child needs is built before fork, because a forked
// child of a threaded process must not allocate memory.
fn spawn_with(
    args: &[&str],
    extra_env: Option<(&str, &str)>,
) -> (Child, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let child = spawn_in(root.path(), args, extra_env);
    (child, root)
}

// The profile is `p` in the given directory.
fn spawn_in(
    root: &std::path::Path,
    args: &[&str],
    extra_env: Option<(&str, &str)>,
) -> Child {
    let binary = cstring(env!("CARGO_BIN_EXE_tnom").as_bytes());
    let mut owned_args = vec![binary.clone()];
    let profile = root.join("p");
    owned_args.push(cstring(b"--profile"));
    owned_args.push(cstring(profile.as_os_str().as_bytes()));
    owned_args.extend(args.iter().map(|arg| cstring(arg.as_bytes())));
    let mut arg_pointers: Vec<*const libc::c_char> =
        owned_args.iter().map(|arg| arg.as_ptr()).collect();
    arg_pointers.push(std::ptr::null());
    let mut owned_env = vec![cstring(b"TERM=xterm-256color")];
    if let Some((key, value)) = extra_env {
        owned_env.push(cstring(format!("{key}={value}").as_bytes()));
    }
    let mut env_pointers: Vec<*const libc::c_char> =
        owned_env.iter().map(|item| item.as_ptr()).collect();
    env_pointers.push(std::ptr::null());
    let mut size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let mut master = 0;
    // SAFETY: the child calls only execve and _exit, and all pointers stay
    // valid until after the call returns.
    let pid = unsafe {
        // the size is `*mut` on macOS and `*const` on Linux
        #[allow(clippy::unnecessary_mut_passed)]
        let pid = libc::forkpty(
            &mut master,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        );
        if pid == 0 {
            libc::execve(
                binary.as_ptr(),
                arg_pointers.as_ptr().cast(),
                env_pointers.as_ptr().cast(),
            );
            libc::_exit(127);
        }
        pid
    };
    assert!(pid > 0);
    // SAFETY: master is the open descriptor from forkpty.
    unsafe {
        let flags = libc::fcntl(master, libc::F_GETFL);
        libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    Child { pid, master, output: Vec::new() }
}

fn spawn(extra_env: Option<(&str, &str)>) -> (Child, tempfile::TempDir) {
    spawn_with(&[], extra_env)
}

impl Child {
    // Reads until the predicate is true, the child closes, or time ends.
    fn read_until(&mut self, done: impl Fn(&[u8]) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut buffer = [0u8; 4096];
        while Instant::now() < deadline {
            // SAFETY: the buffer pointer and length are valid.
            let count = unsafe {
                libc::read(
                    self.master,
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                )
            };
            if count > 0 {
                self.output.extend_from_slice(&buffer[..count as usize]);
            } else if count == 0 {
                return done(&self.output);
            } else {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() == Some(libc::EIO) {
                    return done(&self.output);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            if done(&self.output) {
                return true;
            }
        }
        false
    }

    fn signal_and_check(&mut self, signal: libc::c_int) {
        assert!(self.read_until(|out| contains(out, ENTER_ALT)));
        assert!(self.read_until(|out| contains(out, b"Password")));
        // SAFETY: pid is the child from forkpty.
        unsafe { libc::kill(self.pid, signal) };
        self.check_restored();
    }

    fn check_restored(&mut self) {
        let restored = |out: &[u8]| {
            contains(out, LEAVE_ALT) && contains(out, PASTE_OFF)
        };
        assert!(self.read_until(restored), "terminal was not restored");
        // A process on macOS cannot exit until its output is read.
        self.read_until(|_| false);
        let mut status = 0;
        // SAFETY: pid is the child from forkpty.
        unsafe { libc::waitpid(self.pid, &mut status, 0) };
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: both values come from forkpty.
        unsafe {
            libc::kill(self.pid, libc::SIGKILL);
            libc::close(self.master);
        }
    }
}

#[test]
fn verbose_without_log_file_on_a_terminal_exits_64() {
    let (mut child, _root) = spawn_with(&["-v"], None);
    child.read_until(|_| false);
    let mut status = 0;
    // SAFETY: pid is the child from forkpty.
    unsafe { libc::waitpid(child.pid, &mut status, 0) };
    assert!(libc::WIFEXITED(status));
    assert_eq!(libc::WEXITSTATUS(status), 64);
    assert!(!contains(&child.output, ENTER_ALT));
}

#[test]
fn check_terminal_reports_keyboard_color_and_size_and_exits_0() {
    let (mut child, _root) = spawn_with(&["--check-terminal"], None);
    child.read_until(|_| false);
    let mut status = 0;
    // SAFETY: pid is the child from forkpty.
    unsafe { libc::waitpid(child.pid, &mut status, 0) };
    assert_eq!(libc::WEXITSTATUS(status), 0);
    for name in ["kitty-keyboard", "color", "size", "bracketed-paste"] {
        assert!(contains(&child.output, name.as_bytes()), "{name}");
    }
    assert!(contains(&child.output, b"80x24"));
    assert!(!contains(&child.output, ENTER_ALT));
}

#[test]
fn an_idle_client_writes_nothing_to_the_terminal() {
    let (mut child, _root) = spawn(None);
    assert!(child.read_until(|out| contains(out, b"Password")));
    std::thread::sleep(Duration::from_millis(300));
    let drain = Instant::now() + Duration::from_millis(100);
    let mut buffer = [0u8; 4096];
    while Instant::now() < drain {
        // SAFETY: the buffer pointer and length are valid.
        unsafe {
            libc::read(child.master, buffer.as_mut_ptr().cast(), 4096)
        };
    }
    std::thread::sleep(Duration::from_millis(500));
    // SAFETY: the buffer pointer and length are valid.
    let count = unsafe {
        libc::read(child.master, buffer.as_mut_ptr().cast(), 4096)
    };
    assert!(count <= 0, "idle output: {count} bytes");
}

#[test]
fn closing_the_terminal_stops_in_order() {
    let (mut child, _root) = spawn(None);
    assert!(child.read_until(|out| contains(out, b"Password")));
    // SAFETY: master is open, and it is not used after this close.
    unsafe { libc::close(child.master) };
    child.master = -1;
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut status = 0;
    while Instant::now() < deadline {
        // SAFETY: pid is the child from forkpty.
        let done = unsafe {
            libc::waitpid(child.pid, &mut status, libc::WNOHANG)
        };
        if done != 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(libc::WIFEXITED(status), "status {status}");
    assert_eq!(libc::WEXITSTATUS(status), 0);
}

#[test]
fn sigterm_restores_the_terminal() {
    let (mut child, _root) = spawn(None);
    child.signal_and_check(libc::SIGTERM);
}

#[test]
fn sighup_restores_the_terminal() {
    let (mut child, _root) = spawn(None);
    child.signal_and_check(libc::SIGHUP);
}

#[test]
fn panic_restores_the_terminal_and_hides_the_message() {
    let (mut child, _root) =
        spawn(Some(("IM_TEST_PANIC", "secret-value")));
    assert!(child.read_until(|out| contains(out, ENTER_ALT)));
    child.check_restored();
    assert!(!contains(&child.output, b"secret-value"));
    assert!(contains(&child.output, b"Internal failure at"));
}

#[test]
fn a_terminal_client_shows_busy_while_the_gui_runs() {
    let root = tempfile::tempdir().unwrap();
    let holder = im_core::vault::Vault::create(
        &root.path().join("p"),
        b"synthetic busy password",
    )
    .unwrap();
    let mut child = spawn_in(root.path(), &[], None);
    assert!(child.read_until(|out| contains(out, b"Password")));
    // SAFETY: master is open, and the buffer is valid.
    unsafe {
        libc::write(child.master, b"any password\r".as_ptr().cast(), 13)
    };
    assert!(
        child.read_until(|out| contains(out, b"close it first")),
        "no busy text"
    );
    drop(holder);
}
