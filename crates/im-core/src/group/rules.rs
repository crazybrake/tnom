//! The rules that each member applies to a commit before it merges it.
//! The check is pure: the same change gives the same result on each
//! member, so members do not split on a decision.

use super::device::{DeviceChange, MAX_DEVICES, MAX_LEAVES};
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
