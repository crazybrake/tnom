use im_cli::{
    color_enabled, level_filter, read_password_fd, ColorChoice, Exit,
};
use std::io::Write;
use std::os::fd::AsRawFd;

fn pipe_with(text: &[u8]) -> std::fs::File {
    let root = tempfile::tempfile().unwrap();
    let mut file = root;
    file.write_all(text).unwrap();
    std::io::Seek::rewind(&mut file).unwrap();
    file
}

#[test]
fn password_fd_reads_a_line() {
    let file = pipe_with(b"secret value\nrest");
    let password = read_password_fd(file.as_raw_fd()).unwrap();
    assert_eq!(password.as_str(), "secret value");
}

#[test]
fn password_fd_stops_at_end_of_file() {
    let file = pipe_with(b"secret value");
    let password = read_password_fd(file.as_raw_fd()).unwrap();
    assert_eq!(password.as_str(), "secret value");
}

#[test]
fn password_fd_with_a_bad_descriptor_exits_64() {
    assert!(matches!(read_password_fd(987), Err(Exit::Usage)));
    assert!(matches!(read_password_fd(-1), Err(Exit::Usage)));
}

#[test]
fn password_fd_refuses_empty_and_invalid_text() {
    let file = pipe_with(b"\n");
    assert!(matches!(
        read_password_fd(file.as_raw_fd()),
        Err(Exit::Usage)
    ));
    let file = pipe_with(b"\xff\xfe\n");
    assert!(matches!(
        read_password_fd(file.as_raw_fd()),
        Err(Exit::Usage)
    ));
}

#[test]
fn level_filter_cannot_enable_dependency_modules() {
    let filter =
        level_filter(0, false, Some("openmls=trace,rustls=trace"));
    assert!(!filter.contains("openmls"));
    assert!(!filter.contains("rustls"));
    let filter = level_filter(0, false, Some("trace"));
    assert!(filter.starts_with("off"));
    assert!(filter.contains("im_core=trace"));
    assert!(!filter.contains(",trace"));
    let filter = level_filter(0, false, Some("im_net=debug,rustls=trace"));
    assert!(filter.contains("im_net=debug"));
    assert!(!filter.contains("rustls"));
}

#[test]
fn verbose_count_selects_the_level() {
    assert!(level_filter(0, false, None).contains("im_core=warn"));
    assert!(level_filter(1, false, None).contains("im_core=info"));
    assert!(level_filter(2, false, None).contains("im_core=debug"));
    assert!(level_filter(3, false, None).contains("im_core=trace"));
    assert!(level_filter(9, true, None).contains("im_core=error"));
}

#[test]
fn color_choice_rules() {
    assert!(color_enabled(ColorChoice::Always, false, true));
    assert!(!color_enabled(ColorChoice::Never, true, false));
    assert!(color_enabled(ColorChoice::Auto, true, false));
    assert!(!color_enabled(ColorChoice::Auto, false, false));
    assert!(!color_enabled(ColorChoice::Auto, true, true));
}
