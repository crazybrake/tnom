#![cfg(target_os = "macos")]
use im_app::state::Phase;
use im_gui::bridge::Bridge;

#[test]
fn a_new_bridge_starts_locked_and_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing-profile");
    let bridge = Bridge::new(path, false).unwrap();
    let phase = &bridge.session.state.phase;
    assert!(matches!(phase, Phase::Locked { first: true }));
}
