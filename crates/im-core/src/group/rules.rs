//! The rules that each member applies to a commit before it merges it.
//! The check is pure: the same change gives the same result on each
//! member, so members do not split on a decision.

use super::device::{DeviceChange, Return, MAX_DEVICES, MAX_LEAVES};
use super::{
    valid_title, GroupKind, GroupState, InviteKind, InviteRecord,
    MemberId, Rights, Role,
};
use std::collections::{BTreeMap, BTreeSet};

/// The most members of a group, with any count of devices of each.
pub const MAX_MEMBERS: usize = 300;
const MAX_LINK_USES: u32 = 1000;

/// One commit: the state before and after it, and the membership change
/// that MLS reports.
pub struct Change<'a> {
    pub old: &'a GroupState,
    pub new: &'a GroupState,
    pub committer: &'a MemberId,
    pub added: &'a [MemberId],
    pub removed: &'a [MemberId],
    /// Members whose own remove proposal is in the commit.
    pub leaving: &'a [MemberId],
    /// The committer changed the own name in its leaf. This needs no
    /// right.
    pub renamed: bool,
    /// Changes of single leaves. `committer` is the root of the leaf
    /// that made the commit.
    pub devices: &'a [DeviceChange],
    /// The most leaves of one root after the commit.
    pub most_devices: usize,
    /// The leaves of the group after the commit.
    pub leaves: usize,
    /// The commit adds a leaf with a return link.
    pub returned: Option<&'a Return>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleError {
    NotMember,
    Missing(u8),
    Owner,
    Grant,
    Invitation,
    Fixed,
    Direct,
    Size,
    Devices,
    /// A return link in a commit that is no valid return.
    Return,
    /// A commit that changes nothing. It needs no right, so a member
    /// could use it to win each epoch before a manager.
    Empty,
}

type Rule = Result<(), RuleError>;

fn need(rights: Rights, right: u8) -> Rule {
    if rights.has(right) {
        Ok(())
    } else {
        Err(RuleError::Missing(right))
    }
}

fn require(condition: bool, error: RuleError) -> Rule {
    if condition {
        Ok(())
    } else {
        Err(error)
    }
}

/// An owner, or an admin with `invite`, approves a request of a link. A
/// member with `invite` may make a link, but not approve its requests.
pub fn may_approve(state: &GroupState, member: &MemberId) -> bool {
    match state.roles.get(member) {
        Some(Role::Owner) => true,
        Some(Role::Admin) => state.admin_rights.has(Rights::INVITE),
        _ => false,
    }
}

pub fn check(change: &Change) -> Rule {
    let (old, new) = (change.old, change.new);
    if let Some(back) = change.returned {
        return comes_back(change, back);
    }
    if old.kind == GroupKind::Direct {
        // A direct state names no members, so MLS membership is the
        // committer check there.
        require(new.kind == GroupKind::Direct, RuleError::Fixed)?;
        return direct(change);
    }
    require(
        old.roles.contains_key(change.committer),
        RuleError::NotMember,
    )?;
    require(
        new.version == old.version
            && new.kind == old.kind
            && new.log == old.log,
        RuleError::Fixed,
    )?;
    require(
        !change.added.is_empty()
            || !change.removed.is_empty()
            || !change.leaving.is_empty()
            || !change.devices.is_empty()
            || change.renamed
            || new != old,
        RuleError::Empty,
    )?;
    let rights = old.rights_of(change.committer);
    devices(change, true)?;
    adds(change, rights)?;
    removals(change, rights)?;
    roster(change)?;
    roles(change, rights)?;
    admin_rights(change, rights)?;
    invitations(change, rights)?;
    if new.title != old.title || new.members_invite != old.members_invite {
        need(rights, Rights::EDIT)?;
        require(valid_title(&new.title), RuleError::Fixed)?;
    }
    // Members then get `invite`, so only a holder of it gives it.
    if new.members_invite && !old.members_invite {
        need(rights, Rights::INVITE)?;
    }
    if new.read != old.read {
        require(
            rights.0 & (Rights::REMOVE | Rights::INVITE) != 0,
            RuleError::Missing(Rights::REMOVE),
        )?;
    }
    require(new.roles.len() <= MAX_MEMBERS, RuleError::Size)?;
    require(new.validate().is_ok(), RuleError::Fixed)
}

/// The one commit that changes the leaves of another person: a member,
/// with no right, replaces all leaves of a present person by one new
/// leaf with a return link, and changes nothing else. The number of the
/// link must be higher than each number of the old leaves, so an old
/// request does not work again.
fn comes_back(change: &Change, back: &Return) -> Rule {
    let old = change.old;
    if old.kind == GroupKind::Group {
        require(
            old.roles.contains_key(change.committer),
            RuleError::NotMember,
        )?;
        require(old.roles.contains_key(&back.root), RuleError::Return)?;
    }
    let adds = change.devices.iter().filter(|device| device.added).count();
    // A direct state names no members: there the removal of an old leaf
    // shows that the person is present.
    let removes = change.devices.len() - adds;
    let one = change.devices.iter().all(|d| d.root == back.root);
    require(
        back.root != *change.committer
            && back.number > back.last
            && back.staying == 0
            && (one && adds == 1 && removes >= 1)
            && change.added.is_empty()
            && change.removed.is_empty()
            && change.leaving.is_empty()
            && !change.renamed
            && change.new == old,
        RuleError::Return,
    )
}

fn direct(change: &Change) -> Rule {
    devices(change, false)?;
    require(
        change.added.len() <= 1
            && change.removed.is_empty()
            && change.leaving.is_empty()
            && change.new == change.old,
        RuleError::Direct,
    )
}

/// A device change needs no right, but only the root of the leaf may
/// make it. A person that leaves with all leaves is not one.
fn devices(change: &Change, group: bool) -> Rule {
    require(
        change.most_devices <= MAX_DEVICES && change.leaves <= MAX_LEAVES,
        RuleError::Devices,
    )?;
    for device in change.devices {
        let own = device.root == *change.committer;
        let allowed = if device.added {
            // A direct chat: the crypto layer checks the root.
            own && (!group || change.old.roles.contains_key(&device.root))
        } else {
            own || device.own_proposal
        };
        require(allowed, RuleError::Devices)?;
    }
    Ok(())
}

fn adds(change: &Change, rights: Rights) -> Rule {
    let (old, new) = (change.old, change.new);
    if !change.added.is_empty() {
        need(rights, Rights::INVITE)?;
    }
    for member in change.added {
        require(
            !old.roles.contains_key(member)
                && new.roles.get(member) == Some(&Role::Member),
            RuleError::Invitation,
        )?;
    }
    let before: u64 =
        old.invites.iter().map(|i| u64::from(i.uses_left)).sum();
    let mut after = 0u64;
    for record in &new.invites {
        if let Some(earlier) = find(&old.invites, record) {
            require(
                record.uses_left <= earlier.uses_left,
                RuleError::Invitation,
            )?;
            after += u64::from(record.uses_left);
        }
    }
    require(
        before.saturating_sub(after) >= change.added.len() as u64,
        RuleError::Invitation,
    )?;
    // A link use is an approval, so only an approver may spend one.
    let link_spent = !change.added.is_empty()
        && old.invites.iter().any(|earlier| {
            earlier.kind == InviteKind::Link
                && find(&new.invites, earlier).is_none_or(|record| {
                    record.uses_left < earlier.uses_left
                })
        });
    if link_spent {
        require(
            may_approve(old, change.committer),
            RuleError::Invitation,
        )?;
    }
    require(
        new.invites.iter().all(|record| record.uses_left > 0),
        RuleError::Invitation,
    )
}

fn removals(change: &Change, rights: Rights) -> Rule {
    let old = change.old;
    if !change.removed.is_empty() {
        need(rights, Rights::REMOVE)?;
    }
    for member in change.removed {
        require(old.roles.contains_key(member), RuleError::NotMember)?;
        require(
            old.roles.get(member) != Some(&Role::Owner),
            RuleError::Owner,
        )?;
    }
    for member in change.leaving {
        require(old.roles.contains_key(member), RuleError::NotMember)?;
        if old.roles.get(member) == Some(&Role::Owner) {
            require(old.roles.len() == 1, RuleError::Owner)?;
        }
    }
    Ok(())
}

fn roster(change: &Change) -> Rule {
    let mut expected: BTreeSet<&MemberId> =
        change.old.roles.keys().collect();
    expected.extend(change.added);
    for member in change.removed.iter().chain(change.leaving) {
        expected.remove(member);
    }
    let found: BTreeSet<&MemberId> = change.new.roles.keys().collect();
    require(found == expected, RuleError::Fixed)
}

fn roles(change: &Change, rights: Rights) -> Rule {
    let (old, new) = (change.old, change.new);
    let changed: BTreeMap<&MemberId, (Role, Role)> = old
        .roles
        .iter()
        .filter_map(|(member, before)| {
            let after = *new.roles.get(member)?;
            (after != *before).then_some((member, (*before, after)))
        })
        .collect();
    if changed.is_empty() {
        return Ok(());
    }
    need(rights, Rights::GRANT)?;
    let owners = new.roles.values().filter(|r| **r == Role::Owner).count();
    let gives_owner =
        changed.values().any(|(_, after)| *after == Role::Owner);
    for (member, (before, after)) in &changed {
        if *before == Role::Owner {
            // Only a transfer moves the owner, and the old owner stays
            // as an admin.
            require(
                *member == change.committer
                    && gives_owner
                    && *after == Role::Admin,
                RuleError::Owner,
            )?;
        } else if *after == Role::Owner {
            require(
                old.roles.get(change.committer) == Some(&Role::Owner),
                RuleError::Owner,
            )?;
        } else {
            require(
                rights.contains(new.rights_of(member)),
                RuleError::Grant,
            )?;
        }
    }
    require(owners == 1, RuleError::Owner)
}

fn admin_rights(change: &Change, rights: Rights) -> Rule {
    let (before, after) =
        (change.old.admin_rights, change.new.admin_rights);
    if before == after {
        return Ok(());
    }
    need(rights, Rights::GRANT)?;
    require(after.0 & !Rights::ALL == 0, RuleError::Grant)?;
    require(rights.contains(Rights(after.0 & !before.0)), RuleError::Grant)
}

fn find<'a>(
    records: &'a [InviteRecord],
    record: &InviteRecord,
) -> Option<&'a InviteRecord> {
    records.iter().find(|other| other.id == record.id)
}

fn invitations(change: &Change, rights: Rights) -> Rule {
    let (old, new) = (change.old, change.new);
    let ids: BTreeSet<_> = new.invites.iter().map(|r| r.id.0).collect();
    require(ids.len() == new.invites.len(), RuleError::Invitation)?;
    let created: Vec<_> = new
        .invites
        .iter()
        .filter(|record| find(&old.invites, record).is_none())
        .collect();
    let dropped = old
        .invites
        .iter()
        .any(|record| find(&new.invites, record).is_none());
    // An add removes a used invitation, and the add needs `invite`.
    if !created.is_empty() || dropped {
        need(rights, Rights::INVITE)?;
    }
    for record in &new.invites {
        if let Some(earlier) = find(&old.invites, record) {
            let same = InviteRecord {
                uses_left: record.uses_left,
                ..earlier.clone()
            };
            require(same == *record, RuleError::Invitation)?;
            if record.uses_left != earlier.uses_left {
                need(rights, Rights::INVITE)?;
            }
        }
    }
    for record in created {
        let uses = match record.kind {
            InviteKind::Once => record.uses_left == 1,
            InviteKind::Link => {
                (1..=MAX_LINK_USES).contains(&record.uses_left)
            }
        };
        // No expiry limit here: member clocks differ, and a check that
        // reads a clock could split the group. The inviting client and
        // the code decoder limit the life.
        // Each new link needs approval; a one-time code admits alone.
        let approval =
            record.approval == (record.kind == InviteKind::Link);
        require(
            uses && approval && record.creator == *change.committer,
            RuleError::Invitation,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::InviteRecord;
    use im_wire::Fixed;

    const OWNER: u8 = 10;
    const MEMBER: u8 = 12;
    const READER: u8 = 13;
    const LOST: u8 = 14;

    fn id(byte: u8) -> MemberId {
        MemberId(Fixed([byte; 32]))
    }

    fn group() -> GroupState {
        let (log, read) = (Fixed([1; 32]), Fixed([2; 32]));
        let mut state =
            GroupState::group(log, read, "team", id(OWNER)).unwrap();
        state.roles.insert(id(MEMBER), Role::Member);
        state.roles.insert(id(READER), Role::Reader);
        state.roles.insert(id(LOST), Role::Admin);
        state
    }

    fn pair() -> GroupState {
        let [log, read, write] = [1, 2, 3].map(|byte| Fixed([byte; 32]));
        GroupState::direct(log, read, write)
    }

    /// A commit of a return, with owned parts.
    struct Case {
        old: GroupState,
        new: GroupState,
        committer: MemberId,
        added: Vec<MemberId>,
        removed: Vec<MemberId>,
        leaving: Vec<MemberId>,
        renamed: bool,
        devices: Vec<DeviceChange>,
        returned: Option<Return>,
    }

    fn device(root: u8, added: bool) -> DeviceChange {
        DeviceChange { root: id(root), added, own_proposal: false }
    }

    /// The valid return of `LOST`, which had two leaves.
    fn case(state: GroupState, committer: u8) -> Case {
        Case {
            new: state.clone(),
            old: state,
            committer: id(committer),
            added: Vec::new(),
            removed: Vec::new(),
            leaving: Vec::new(),
            renamed: false,
            devices: vec![
                device(LOST, true),
                device(LOST, false),
                device(LOST, false),
            ],
            returned: Some(Return {
                root: id(LOST),
                number: 8,
                last: 7,
                staying: 0,
            }),
        }
    }

    impl Case {
        fn back(&mut self) -> &mut Return {
            self.returned.as_mut().unwrap()
        }

        fn run(&self) -> Rule {
            check(&Change {
                old: &self.old,
                new: &self.new,
                committer: &self.committer,
                added: &self.added,
                removed: &self.removed,
                leaving: &self.leaving,
                renamed: self.renamed,
                devices: &self.devices,
                most_devices: 1,
                leaves: 4,
                returned: self.returned.as_ref(),
            })
        }
    }

    /// The result of the valid return after `change`, which must be the
    /// same in a group and in a direct chat.
    fn after(change: impl Fn(&mut Case)) -> Rule {
        let [group, direct] = [group(), pair()].map(|state| {
            let mut case = case(state, MEMBER);
            change(&mut case);
            case.run()
        });
        assert_eq!(group, direct);
        group
    }

    #[test]
    fn a_member_with_no_right_brings_a_person_back() {
        assert_eq!(after(|_| ()), Ok(()));
        assert_eq!(case(group(), READER).run(), Ok(()));
        let mut stranger = case(group(), MEMBER);
        stranger.committer = id(99);
        assert_eq!(stranger.run(), Err(RuleError::NotMember));
    }

    #[test]
    fn a_return_needs_a_higher_number() {
        for number in [7, 6, 0] {
            let found = after(|case| case.back().number = number);
            assert_eq!(found, Err(RuleError::Return));
        }
    }

    #[test]
    fn a_return_leaves_no_old_leaf() {
        let found = after(|case| {
            case.back().staying = 1;
            case.devices.pop();
        });
        assert_eq!(found, Err(RuleError::Return));
    }

    #[test]
    fn a_return_changes_nothing_else() {
        let changes: [fn(&mut Case); 10] = [
            |case| case.new.title = "other".into(),
            |case| case.new.read = Fixed([9; 32]),
            |case| case.new.members_invite = true,
            |case| {
                case.new.roles.insert(id(LOST), Role::Owner);
            },
            |case| {
                case.new.invites.push(InviteRecord {
                    id: Fixed([7; 32]),
                    kind: InviteKind::Once,
                    uses_left: 1,
                    expires_at: 1,
                    approval: false,
                    join_box: Fixed([8; 32]),
                    creator: id(MEMBER),
                });
            },
            |case| case.added.push(id(20)),
            |case| case.removed.push(id(READER)),
            |case| case.leaving.push(id(READER)),
            |case| case.renamed = true,
            |case| case.devices.push(device(LOST, true)),
        ];
        for change in changes {
            assert_eq!(after(change), Err(RuleError::Return));
        }
        for added in [true, false] {
            for root in [READER, MEMBER] {
                let found =
                    after(|case| case.devices.push(device(root, added)));
                assert_eq!(found, Err(RuleError::Return));
            }
        }
    }

    #[test]
    fn a_removed_person_does_not_return() {
        // no old leaf goes
        let found = after(|case| {
            case.devices.truncate(1);
            case.back().last = 0;
        });
        assert_eq!(found, Err(RuleError::Return));
        let mut case = case(group(), MEMBER);
        case.old.roles.remove(&id(LOST));
        case.new = case.old.clone();
        assert_eq!(case.run(), Err(RuleError::Return));
    }

    #[test]
    fn a_device_of_another_person_needs_a_return_link() {
        let found = after(|case| case.returned = None);
        assert_eq!(found, Err(RuleError::Devices));
    }

    #[test]
    fn the_own_root_does_not_return_by_its_own_leaf() {
        let found = after(|case| case.committer = id(LOST));
        assert_eq!(found, Err(RuleError::Return));
    }
}
