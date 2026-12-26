use im_core::group::{
    GroupKind, GroupState, MemberId, Rights, Role, EXTENSION_TYPE,
};
use im_wire::Fixed;

fn member(byte: u8) -> MemberId {
    MemberId(Fixed([byte; 32]))
}

fn group() -> GroupState {
    GroupState::group(Fixed([1; 32]), Fixed([2; 32]), "team", member(10))
        .unwrap()
}

#[test]
fn default_rights_follow_the_role_table() {
    let mut state = group();
    state.roles.insert(member(11), Role::Admin);
    state.roles.insert(member(12), Role::Member);
    state.roles.insert(member(13), Role::Reader);
    let all = [
        Rights::SEND,
        Rights::INVITE,
        Rights::REMOVE,
        Rights::DELETE,
        Rights::GRANT,
        Rights::EDIT,
    ];
    let table = [
        (10, [true, true, true, true, true, true]),
        (11, [true, true, true, true, false, true]),
        (12, [true, false, false, false, false, false]),
        (13, [false, false, false, false, false, false]),
    ];
    for (who, expected) in table {
        let rights = state.rights_of(&member(who));
        for (right, want) in all.iter().zip(expected) {
            assert_eq!(rights.has(*right), want, "{who} {right}");
        }
    }
    assert_eq!(state.rights_of(&member(99)).0, 0);
}

#[test]
fn members_invite_gives_invite_to_members_only() {
    let mut state = group();
    state.roles.insert(member(12), Role::Member);
    state.roles.insert(member(13), Role::Reader);
    state.members_invite = true;
    assert!(state.rights_of(&member(12)).has(Rights::INVITE));
    assert!(!state.rights_of(&member(13)).has(Rights::INVITE));
}

#[test]
fn holds_manage_follows_invite_remove_and_delete() {
    let mut state = group();
    state.roles.insert(member(11), Role::Admin);
    state.roles.insert(member(12), Role::Member);
    assert!(state.holds_manage(&member(10)));
    assert!(state.holds_manage(&member(11)));
    assert!(!state.holds_manage(&member(12)));
    state.admin_rights = Rights(Rights::SEND | Rights::DELETE);
    assert!(state.holds_manage(&member(11)));
    state.admin_rights = Rights(Rights::SEND);
    assert!(!state.holds_manage(&member(11)));
}

#[test]
fn a_new_group_has_one_owner_and_a_valid_title() {
    let state = group();
    assert_eq!(state.owner(), Some(&member(10)));
    assert_eq!(state.roles.len(), 1);
    assert_eq!(state.kind, GroupKind::Group);
    let long = "x".repeat(65);
    for bad in ["", long.as_str(), "a\u{202e}b"] {
        let made = GroupState::group(
            Fixed([1; 32]),
            Fixed([2; 32]),
            bad,
            member(1),
        );
        assert!(made.is_err(), "{bad:?}");
    }
}

#[test]
fn a_full_cyrillic_name_fits_and_a_device_name_is_shorter() {
    use im_core::group::extension::{valid_device_name, valid_own_name};
    let full = "Василий Ромуальдович Щекочихин-Крествоздвиженский";
    assert!(valid_own_name(full) && !valid_device_name(full));
    assert!(!im_core::group::valid_title(full));
    assert!(valid_own_name(&"я".repeat(64)));
    assert!(!valid_own_name(&"x".repeat(129)));
    assert!(!valid_own_name("a\u{202e}b") && !valid_own_name("  "));
    assert!(valid_device_name(&"x".repeat(32)));
    assert!(!valid_device_name(&"x".repeat(33)));
}

#[test]
fn state_round_trips_through_the_extension() {
    let mut state = group();
    state.roles.insert(member(11), Role::Reader);
    let extension = state.to_extension().unwrap();
    let extensions =
        openmls::prelude::Extensions::from_vec(vec![extension]).unwrap();
    let back = GroupState::from_extensions(&extensions).unwrap();
    assert_eq!(back.roles.get(&member(11)), Some(&Role::Reader));
    assert_eq!(back.title, "team");
    assert_eq!(EXTENSION_TYPE, 0xF0A2);
}

#[test]
fn a_direct_state_has_no_roles_and_no_invites() {
    let state =
        GroupState::direct(Fixed([1; 32]), Fixed([2; 32]), Fixed([3; 32]));
    assert!(state.roles.is_empty());
    assert!(state.invites.is_empty());
    assert!(state.write.is_some());
    assert!(state.rights_of(&member(5)).has(Rights::SEND));
}

#[test]
fn a_group_state_holds_no_write_token() {
    assert!(group().write.is_none());
}
