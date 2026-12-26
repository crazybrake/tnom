use im_core::group::device::DeviceChange;
use im_core::group::{
    check, Change, GroupState, InviteKind, InviteRecord, MemberId, Rights,
    Role, RuleError,
};
use im_wire::Fixed;

const NOW: u64 = 1_000_000;
const DAY: u64 = 86_400;

fn member(byte: u8) -> MemberId {
    MemberId(Fixed([byte; 32]))
}

fn many(index: u16) -> MemberId {
    let mut bytes = [0xEE; 32];
    bytes[..2].copy_from_slice(&index.to_be_bytes());
    MemberId(Fixed(bytes))
}

const OWNER: u8 = 10;
const ADMIN: u8 = 11;
const MEMBER: u8 = 12;
const READER: u8 = 13;
const NEW: u8 = 20;

fn group() -> GroupState {
    let mut state = GroupState::group(
        Fixed([1; 32]),
        Fixed([2; 32]),
        "team",
        member(OWNER),
    )
    .unwrap();
    state.roles.insert(member(ADMIN), Role::Admin);
    state.roles.insert(member(MEMBER), Role::Member);
    state.roles.insert(member(READER), Role::Reader);
    state
}

fn invite(
    id: u8,
    kind: InviteKind,
    uses: u32,
    creator: u8,
) -> InviteRecord {
    InviteRecord {
        id: Fixed([id; 32]),
        kind,
        uses_left: uses,
        expires_at: NOW + DAY,
        approval: kind == InviteKind::Link,
        join_box: Fixed([id; 32]),
        creator: member(creator),
    }
}

struct Case {
    committer: MemberId,
    added: Vec<MemberId>,
    removed: Vec<MemberId>,
    leaving: Vec<MemberId>,
    renamed: bool,
    devices: Vec<DeviceChange>,
    most_devices: usize,
    leaves: usize,
}

fn by(committer: u8) -> Case {
    Case {
        committer: member(committer),
        added: Vec::new(),
        removed: Vec::new(),
        leaving: Vec::new(),
        renamed: false,
        devices: Vec::new(),
        most_devices: 1,
        leaves: 0,
    }
}

impl Case {
    fn adds(mut self, who: u8) -> Self {
        self.added.push(member(who));
        self
    }

    fn removes(mut self, who: u8) -> Self {
        self.removed.push(member(who));
        self
    }

    fn leaves(mut self, who: u8) -> Self {
        self.leaving.push(member(who));
        self
    }

    fn renames(mut self) -> Self {
        self.renamed = true;
        self
    }

    fn device(mut self, root: u8, added: bool, own: bool) -> Self {
        self.devices.push(DeviceChange {
            root: member(root),
            added,
            own_proposal: own,
        });
        self
    }

    fn run(
        &self,
        old: &GroupState,
        new: &GroupState,
    ) -> Result<(), RuleError> {
        check(&Change {
            old,
            new,
            committer: &self.committer,
            added: &self.added,
            removed: &self.removed,
            leaving: &self.leaving,
            renamed: self.renamed,
            devices: &self.devices,
            most_devices: self.most_devices,
            leaves: self.leaves,
            returned: None,
        })
    }
}

#[test]
fn an_empty_commit_is_refused() {
    // An empty commit needs no right, so a member could use it to win
    // each epoch before a manager.
    let old = group();
    assert_eq!(by(READER).run(&old, &old.clone()), Err(RuleError::Empty));
    assert_eq!(by(OWNER).run(&old, &old.clone()), Err(RuleError::Empty));
}

#[test]
fn the_committer_must_be_a_member() {
    let old = group();
    assert_eq!(by(99).run(&old, &old.clone()), Err(RuleError::NotMember));
}

#[test]
fn the_log_and_the_kind_are_fixed() {
    let old = group();
    let mut new = old.clone();
    new.log = Fixed([9; 32]);
    assert_eq!(by(OWNER).run(&old, &new), Err(RuleError::Fixed));
    let mut new = old.clone();
    new.version = 3;
    assert_eq!(by(OWNER).run(&old, &new), Err(RuleError::Fixed));
}

#[test]
fn a_direct_chat_allows_only_the_setup_add() {
    let old =
        GroupState::direct(Fixed([1; 32]), Fixed([2; 32]), Fixed([3; 32]));
    assert_eq!(by(OWNER).adds(NEW).run(&old, &old.clone()), Ok(()));
    assert_eq!(
        by(OWNER).removes(NEW).run(&old, &old.clone()),
        Err(RuleError::Direct)
    );
    let mut new = old.clone();
    new.read = Fixed([7; 32]);
    assert_eq!(by(OWNER).run(&old, &new), Err(RuleError::Direct));
    let mut new = old.clone();
    new.title = "x".into();
    assert_eq!(by(OWNER).run(&old, &new), Err(RuleError::Direct));
}

#[test]
fn an_add_must_use_an_invitation() {
    let old = group();
    let mut new = old.clone();
    new.roles.insert(member(NEW), Role::Member);
    assert_eq!(
        by(ADMIN).adds(NEW).run(&old, &new),
        Err(RuleError::Invitation)
    );

    let mut old = group();
    old.invites.push(invite(1, InviteKind::Link, 2, ADMIN));
    let mut new = old.clone();
    new.roles.insert(member(NEW), Role::Member);
    new.invites[0].uses_left = 1;
    assert_eq!(by(ADMIN).adds(NEW).run(&old, &new), Ok(()));
}

#[test]
fn an_added_member_starts_as_member() {
    let mut old = group();
    old.invites.push(invite(1, InviteKind::Link, 2, ADMIN));
    let mut new = old.clone();
    new.roles.insert(member(NEW), Role::Admin);
    new.invites[0].uses_left = 1;
    assert_eq!(
        by(ADMIN).adds(NEW).run(&old, &new),
        Err(RuleError::Invitation)
    );
}

#[test]
fn an_add_needs_the_invite_right() {
    // A one-time code of the member itself: no approval needed.
    let mut old = group();
    old.invites.push(invite(1, InviteKind::Once, 1, MEMBER));
    let mut new = old.clone();
    new.roles.insert(member(NEW), Role::Member);
    new.invites.clear();
    assert_eq!(
        by(MEMBER).adds(NEW).run(&old, &new),
        Err(RuleError::Missing(Rights::INVITE))
    );
    old.members_invite = true;
    new.members_invite = true;
    assert_eq!(by(MEMBER).adds(NEW).run(&old, &new), Ok(()));
}

#[test]
fn a_used_up_invitation_must_go() {
    let mut old = group();
    old.invites.push(invite(1, InviteKind::Once, 1, ADMIN));
    let mut new = old.clone();
    new.roles.insert(member(NEW), Role::Member);
    new.invites[0].uses_left = 0;
    assert_eq!(
        by(ADMIN).adds(NEW).run(&old, &new),
        Err(RuleError::Invitation)
    );
    new.invites.clear();
    assert_eq!(by(ADMIN).adds(NEW).run(&old, &new), Ok(()));
}

#[test]
fn an_invitation_cannot_gain_uses() {
    let mut old = group();
    old.invites.push(invite(1, InviteKind::Link, 2, ADMIN));
    let mut new = old.clone();
    new.invites[0].uses_left = 5;
    assert_eq!(by(ADMIN).run(&old, &new), Err(RuleError::Invitation));
}

#[test]
fn a_removal_needs_the_remove_right() {
    let old = group();
    let mut new = old.clone();
    new.roles.remove(&member(READER));
    assert_eq!(
        by(MEMBER).removes(READER).run(&old, &new),
        Err(RuleError::Missing(Rights::REMOVE))
    );
    assert_eq!(by(ADMIN).removes(READER).run(&old, &new), Ok(()));
}

#[test]
fn nobody_removes_the_owner() {
    let old = group();
    let mut new = old.clone();
    new.roles.remove(&member(OWNER));
    assert_eq!(
        by(ADMIN).removes(OWNER).run(&old, &new),
        Err(RuleError::Owner)
    );
}

#[test]
fn leaving_needs_no_right() {
    let old = group();
    let mut new = old.clone();
    new.roles.remove(&member(MEMBER));
    assert_eq!(by(READER).leaves(MEMBER).run(&old, &new), Ok(()));
}

#[test]
fn owner_cannot_leave_with_others() {
    let old = group();
    let mut new = old.clone();
    new.roles.remove(&member(OWNER));
    assert_eq!(
        by(ADMIN).leaves(OWNER).run(&old, &new),
        Err(RuleError::Owner)
    );
}

#[test]
fn last_member_can_leave() {
    let old = GroupState::group(
        Fixed([1; 32]),
        Fixed([2; 32]),
        "team",
        member(OWNER),
    )
    .unwrap();
    let mut new = old.clone();
    new.roles.clear();
    assert_eq!(by(OWNER).leaves(OWNER).run(&old, &new), Ok(()));
}

#[test]
fn the_roles_follow_the_membership_change() {
    let old = group();
    let new = old.clone();
    assert_eq!(
        by(ADMIN).removes(READER).run(&old, &new),
        Err(RuleError::Fixed)
    );
    let mut new = old.clone();
    new.roles.insert(member(NEW), Role::Member);
    assert_eq!(by(OWNER).run(&old, &new), Err(RuleError::Fixed));
}

#[test]
fn reader_cannot_change_a_role() {
    let old = group();
    let mut new = old.clone();
    new.roles.insert(member(READER), Role::Member);
    assert_eq!(
        by(READER).run(&old, &new),
        Err(RuleError::Missing(Rights::GRANT))
    );
    assert_eq!(by(OWNER).run(&old, &new), Ok(()));
}

#[test]
fn admin_cannot_give_owner() {
    let mut old = group();
    old.admin_rights = Rights(Rights::ALL);
    let mut new = old.clone();
    new.roles.insert(member(MEMBER), Role::Owner);
    new.roles.insert(member(OWNER), Role::Admin);
    assert_eq!(by(ADMIN).run(&old, &new), Err(RuleError::Owner));
}

#[test]
fn an_admin_cannot_change_the_owner() {
    let mut old = group();
    old.admin_rights = Rights(Rights::ALL);
    let mut new = old.clone();
    new.roles.insert(member(OWNER), Role::Reader);
    assert_eq!(by(ADMIN).run(&old, &new), Err(RuleError::Owner));
}

#[test]
fn owner_transfer_makes_the_old_owner_admin() {
    let old = group();
    let mut new = old.clone();
    new.roles.insert(member(ADMIN), Role::Owner);
    new.roles.insert(member(OWNER), Role::Admin);
    assert_eq!(by(OWNER).run(&old, &new), Ok(()));

    let mut new = old.clone();
    new.roles.insert(member(ADMIN), Role::Owner);
    assert_eq!(by(OWNER).run(&old, &new), Err(RuleError::Owner));

    let mut new = old.clone();
    new.roles.insert(member(ADMIN), Role::Owner);
    new.roles.insert(member(OWNER), Role::Member);
    assert_eq!(by(OWNER).run(&old, &new), Err(RuleError::Owner));
}

#[test]
fn grant_cannot_add_a_missing_right() {
    let mut old = group();
    old.admin_rights = Rights(Rights::GRANT | Rights::INVITE);
    let mut new = old.clone();
    new.roles.insert(member(READER), Role::Member);
    assert_eq!(by(ADMIN).run(&old, &new), Err(RuleError::Grant));

    let mut new = old.clone();
    new.roles.insert(member(MEMBER), Role::Reader);
    assert_eq!(by(ADMIN).run(&old, &new), Ok(()));
}

#[test]
fn admin_rights_change_needs_grant() {
    let old = group();
    let mut new = old.clone();
    new.admin_rights = Rights(Rights::SEND);
    assert_eq!(
        by(ADMIN).run(&old, &new),
        Err(RuleError::Missing(Rights::GRANT))
    );
    assert_eq!(by(OWNER).run(&old, &new), Ok(()));

    let mut old = group();
    old.admin_rights = Rights(Rights::GRANT | Rights::SEND);
    let mut new = old.clone();
    new.admin_rights =
        Rights(Rights::GRANT | Rights::SEND | Rights::REMOVE);
    assert_eq!(by(ADMIN).run(&old, &new), Err(RuleError::Grant));
}

#[test]
fn a_new_invitation_follows_the_limits() {
    let old = group();
    let cases = [
        (invite(5, InviteKind::Once, 1, ADMIN), Ok(())),
        (invite(5, InviteKind::Link, 1000, ADMIN), Ok(())),
        (
            invite(5, InviteKind::Once, 2, ADMIN),
            Err(RuleError::Invitation),
        ),
        (
            invite(5, InviteKind::Link, 0, ADMIN),
            Err(RuleError::Invitation),
        ),
        (
            invite(5, InviteKind::Link, 1001, ADMIN),
            Err(RuleError::Invitation),
        ),
        (
            invite(5, InviteKind::Link, 5, OWNER),
            Err(RuleError::Invitation),
        ),
    ];
    for (record, expected) in cases {
        let mut new = old.clone();
        new.invites.push(record);
        assert_eq!(by(ADMIN).run(&old, &new), expected);
    }
}

#[test]
fn an_invitation_change_needs_the_invite_right() {
    let old = group();
    let mut new = old.clone();
    new.invites.push(invite(5, InviteKind::Once, 1, MEMBER));
    assert_eq!(
        by(MEMBER).run(&old, &new),
        Err(RuleError::Missing(Rights::INVITE))
    );

    let mut old = group();
    old.invites.push(invite(5, InviteKind::Once, 1, ADMIN));
    let mut new = old.clone();
    new.invites.clear();
    assert_eq!(
        by(MEMBER).run(&old, &new),
        Err(RuleError::Missing(Rights::INVITE))
    );
    assert_eq!(by(OWNER).run(&old, &new), Ok(()));
}

#[test]
fn a_title_change_needs_edit() {
    let old = group();
    let mut new = old.clone();
    new.title = "new team".into();
    assert_eq!(
        by(MEMBER).run(&old, &new),
        Err(RuleError::Missing(Rights::EDIT))
    );
    assert_eq!(by(ADMIN).run(&old, &new), Ok(()));
    new.title = "bad\u{1b}title".into();
    assert_eq!(by(ADMIN).run(&old, &new), Err(RuleError::Fixed));

    let mut new = old.clone();
    new.members_invite = true;
    assert_eq!(
        by(MEMBER).run(&old, &new),
        Err(RuleError::Missing(Rights::EDIT))
    );
}

#[test]
fn a_read_token_change_needs_remove_or_invite() {
    let old = group();
    let mut new = old.clone();
    new.read = Fixed([8; 32]);
    assert_eq!(
        by(MEMBER).run(&old, &new),
        Err(RuleError::Missing(Rights::REMOVE))
    );
    assert_eq!(by(ADMIN).run(&old, &new), Ok(()));
}

#[test]
fn a_group_state_holds_no_write_token() {
    let old = group();
    let mut new = old.clone();
    new.write = Some(Fixed([8; 32]));
    assert_eq!(by(OWNER).run(&old, &new), Err(RuleError::Fixed));
}

#[test]
fn a_group_cannot_grow_above_300() {
    let mut old = group();
    for index in 0..296 {
        old.roles.insert(many(index), Role::Member);
    }
    assert_eq!(old.roles.len(), 300);
    old.invites.push(invite(1, InviteKind::Link, 5, ADMIN));
    let mut new = old.clone();
    new.roles.insert(member(NEW), Role::Member);
    new.invites[0].uses_left = 4;
    assert_eq!(by(ADMIN).adds(NEW).run(&old, &new), Err(RuleError::Size));

    let mut new = old.clone();
    new.roles.remove(&member(READER));
    new.roles.insert(member(NEW), Role::Member);
    new.invites[0].uses_left = 4;
    assert_eq!(
        by(ADMIN).adds(NEW).removes(READER).run(&old, &new),
        Ok(())
    );
}

#[test]
fn a_repeated_invitation_id_is_refused() {
    let mut old = group();
    old.invites.push(invite(1, InviteKind::Link, 2, ADMIN));
    let mut new = old.clone();
    new.invites.push(invite(1, InviteKind::Link, 2, ADMIN));
    assert_eq!(by(ADMIN).run(&old, &new), Err(RuleError::Invitation));
}

#[test]
fn the_check_does_not_read_the_clock() {
    let old = group();
    let mut new = old.clone();
    new.invites.push(InviteRecord {
        expires_at: NOW + 400 * DAY,
        ..invite(5, InviteKind::Link, 5, ADMIN)
    });
    assert_eq!(by(ADMIN).run(&old, &new), Ok(()));
}

#[test]
fn turning_on_members_invite_needs_invite() {
    let mut old = group();
    old.admin_rights = Rights(Rights::EDIT | Rights::SEND);
    let mut new = old.clone();
    new.members_invite = true;
    assert_eq!(
        by(ADMIN).run(&old, &new),
        Err(RuleError::Missing(Rights::INVITE))
    );
}

#[test]
fn lowering_invitation_uses_needs_invite() {
    let mut old = group();
    old.invites.push(invite(1, InviteKind::Link, 5, ADMIN));
    let mut new = old.clone();
    new.invites[0].uses_left = 1;
    assert_eq!(
        by(READER).run(&old, &new),
        Err(RuleError::Missing(Rights::INVITE))
    );
    assert_eq!(by(ADMIN).run(&old, &new), Ok(()));
}

#[test]
fn a_rename_by_any_member_is_allowed() {
    let old = group();
    assert_eq!(by(READER).renames().run(&old, &old.clone()), Ok(()));
    assert_eq!(by(MEMBER).renames().run(&old, &old.clone()), Ok(()));
}

#[test]
fn a_rename_cannot_carry_a_change_without_its_right() {
    let old = group();
    let mut new = old.clone();
    new.title = "Other".into();
    assert_eq!(
        by(MEMBER).renames().run(&old, &new),
        Err(RuleError::Missing(Rights::EDIT))
    );
}

fn link_add(old: &GroupState) -> GroupState {
    let mut new = old.clone();
    new.roles.insert(member(NEW), Role::Member);
    new.invites[0].uses_left -= 1;
    new
}

#[test]
fn only_an_approver_spends_a_link() {
    let mut old = group();
    old.members_invite = true;
    old.invites.push(invite(1, InviteKind::Link, 5, MEMBER));
    let new = link_add(&old);
    assert_eq!(
        by(MEMBER).adds(NEW).run(&old, &new),
        Err(RuleError::Invitation)
    );
    assert_eq!(by(OWNER).adds(NEW).run(&old, &new), Ok(()));
    assert_eq!(by(ADMIN).adds(NEW).run(&old, &new), Ok(()));
    // The last use drops the record; that is a spend too.
    let mut last = old.clone();
    last.invites[0].uses_left = 1;
    let mut new = last.clone();
    new.roles.insert(member(NEW), Role::Member);
    new.invites.clear();
    assert_eq!(
        by(MEMBER).adds(NEW).run(&last, &new),
        Err(RuleError::Invitation)
    );
}

#[test]
fn an_admin_without_invite_cannot_spend_a_link() {
    let mut old = group();
    old.invites.push(invite(1, InviteKind::Link, 5, OWNER));
    old.admin_rights = Rights(Rights::REMOVE);
    let new = link_add(&old);
    assert!(by(ADMIN).adds(NEW).run(&old, &new).is_err());
}

#[test]
fn a_new_link_needs_approval_and_a_one_time_code_none() {
    let old = group();
    for (kind, uses, approval) in
        [(InviteKind::Link, 5, false), (InviteKind::Once, 1, true)]
    {
        let mut new = old.clone();
        let mut record = invite(1, kind, uses, OWNER);
        record.approval = approval;
        new.invites.push(record);
        assert_eq!(
            by(OWNER).run(&old, &new),
            Err(RuleError::Invitation),
            "{kind:?}"
        );
    }
}

#[test]
fn an_old_link_with_no_approval_flag_still_loads_and_needs_approval() {
    // A record from before the rule keeps its flag; only an approver
    // may spend it.
    let mut old = group();
    old.members_invite = true;
    let mut record = invite(1, InviteKind::Link, 5, MEMBER);
    record.approval = false;
    old.invites.push(record);
    let new = link_add(&old);
    assert_eq!(by(OWNER).adds(NEW).run(&old, &new), Ok(()));
    assert_eq!(
        by(MEMBER).adds(NEW).run(&old, &new),
        Err(RuleError::Invitation)
    );
}

#[test]
fn a_reader_adds_an_own_device() {
    let old = group();
    let case = by(READER).device(READER, true, false);
    assert_eq!(case.run(&old, &old.clone()), Ok(()));
}

#[test]
fn a_member_cannot_add_a_device_of_another() {
    let old = group();
    let case = by(MEMBER).device(READER, true, false);
    assert_eq!(case.run(&old, &old.clone()), Err(RuleError::Devices));
    let case = by(MEMBER).device(99, true, false);
    assert_eq!(case.run(&old, &old.clone()), Err(RuleError::Devices));
}

#[test]
fn nobody_removes_one_foreign_device() {
    let old = group();
    let case = by(OWNER).device(MEMBER, false, false);
    assert_eq!(case.run(&old, &old.clone()), Err(RuleError::Devices));
}

#[test]
fn a_device_may_propose_its_own_removal() {
    let old = group();
    let case = by(READER).device(MEMBER, false, true);
    assert_eq!(case.run(&old, &old.clone()), Ok(()));
}

#[test]
fn a_sixth_device_is_refused() {
    let old = group();
    let mut case = by(READER).device(READER, true, false);
    case.most_devices = 6;
    assert_eq!(case.run(&old, &old.clone()), Err(RuleError::Devices));
}

#[test]
fn more_than_5000_leaves_are_refused() {
    let old = group();
    let mut case = by(READER).device(READER, true, false);
    case.leaves = 5001;
    assert_eq!(case.run(&old, &old.clone()), Err(RuleError::Devices));
    case.leaves = 5000;
    assert_eq!(case.run(&old, &old.clone()), Ok(()));
}

#[test]
fn a_direct_chat_allows_own_devices() {
    let old =
        GroupState::direct(Fixed([1; 32]), Fixed([2; 32]), Fixed([3; 32]));
    let case = by(OWNER).device(OWNER, true, false);
    assert_eq!(case.run(&old, &old.clone()), Ok(()));
    let case = by(OWNER).device(NEW, true, false);
    assert_eq!(case.run(&old, &old.clone()), Err(RuleError::Devices));
}

#[test]
fn a_device_change_is_not_empty() {
    let old = group();
    let case = by(MEMBER).device(MEMBER, true, false);
    assert_eq!(case.run(&old, &old.clone()), Ok(()));
}
