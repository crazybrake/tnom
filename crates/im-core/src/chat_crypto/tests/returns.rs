//! The commit of a return, and the numbers of the links, between real
//! MLS groups. A forged commit has no check of its maker.

use super::super::bring_back::{add_link, judge_return};
use super::super::group::{leave, open_group, Committed, Opened};
use super::*;
use device::{sign_numbered, DeviceLink, LinkKind, Numbered};

/// One leaf of a person, with its vault.
struct Seat {
    vault: Vault,
    leaf: Token,
    root: Token,
    _home: Option<tempfile::TempDir>,
}

/// A direct chat or a group. `lost` is the person that comes back: the
/// creator of the direct chat or the owner of the group.
struct Room {
    gid: Vec<u8>,
    group: bool,
    lost: Seat,
    /// The member that commits. It has no right in a group.
    helper: Seat,
    /// A member that only reads the commits: a second device of the
    /// helper in a direct chat, a third person in a group.
    other: Option<Seat>,
    _home: tempfile::TempDir,
}

fn seat(member: group_tests::Member) -> Seat {
    let root = member.id.0.clone();
    Seat {
        vault: member.vault,
        leaf: member.id.0,
        root,
        _home: member._home,
    }
}

fn group_room() -> Result<Room> {
    let t = group_tests::trio()?;
    Ok(Room {
        gid: t.gid,
        group: true,
        lost: seat(t.a),
        helper: seat(t.b),
        other: Some(seat(t.c)),
        _home: t._directory,
    })
}

/// A direct chat with one device of each person.
fn small_room() -> Result<Room> {
    let Pair { directory, a, b, gid, a_key, b_key } = pair()?;
    let seat = |vault, key: Token| Seat {
        vault,
        leaf: key.clone(),
        root: key,
        _home: None,
    };
    Ok(Room {
        gid,
        group: false,
        lost: seat(a, a_key),
        helper: seat(b, b_key),
        other: None,
        _home: directory,
    })
}

fn direct_room() -> Result<Room> {
    let mut room = small_room()?;
    let (other, commit, _) = room.add_device(Who::Helper, device(1))?;
    room.open(Who::Lost, &commit)?;
    room.other = Some(other);
    Ok(room)
}

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Lost,
    Helper,
    Other,
}

/// What a leaf took from one record.
#[derive(Debug, PartialEq)]
enum Seen {
    Text(Vec<u8>, MemberId),
    Commit,
    /// A commit that brought this person back.
    Return(MemberId),
}

/// The parts of a commit that no rule checked.
#[derive(Default)]
struct Forge {
    adds: Vec<KeyPackage>,
    removes: Vec<Token>,
    leaf: Option<LeafNodeParameters>,
    context: Option<Extensions<GroupContext>>,
    psk: Option<openmls::schedule::PreSharedKeyId>,
    /// The commit takes the waiting proposals too.
    stored: bool,
    /// The leaf of the committer gets a new signature key.
    new_key: bool,
}

impl Room {
    fn at(&mut self, who: Who) -> &mut Seat {
        match who {
            Who::Lost => &mut self.lost,
            Who::Helper => &mut self.helper,
            Who::Other => self.other.as_mut().expect("a third seat"),
        }
    }

    fn root(&mut self, who: Who) -> Result<SignatureKeyPair> {
        let seat = self.at(who);
        let root = seat.root.clone();
        seat.vault.transaction(|conn| Ok(signer_of(conn, &root)))
    }

    /// A key package with a link that the root of `who` signs.
    fn package(
        &mut self,
        who: Who,
        numbered: Numbered,
    ) -> Result<(Seat, KeyPackage)> {
        let root = self.root(who)?;
        let gid = self.gid.clone();
        let (device, package) = device_package_with(|id| {
            sign_numbered(&root, &gid, id, numbered).map(Some)
        })?;
        let seat = Seat {
            vault: device.vault,
            leaf: device.key,
            root: self.at(who).root.clone(),
            _home: Some(device._home),
        };
        Ok((seat, package))
    }

    /// Joins with a welcome as the device `seat`.
    fn join(&self, seat: &mut Seat, welcome: &[u8]) -> Result<()> {
        let own = MemberId(seat.root.clone());
        let leaf = MemberId(seat.leaf.clone());
        let peer = self.peer(&seat.root);
        let gid = Fixed(self.gid.as_slice().try_into()?);
        let group = self.group;
        seat.vault.transaction(|conn| {
            if group {
                let id = Some(&gid);
                join_group(conn, welcome, None, &leaf, &own, id, &[])?;
            } else {
                join_device(conn, welcome, &leaf.0, &own.0, &peer)?;
            }
            Ok(())
        })
    }

    /// The other person of a direct chat.
    fn peer(&self, own: &Token) -> Token {
        if self.lost.root == *own {
            self.helper.root.clone()
        } else {
            self.lost.root.clone()
        }
    }

    /// Adds a device from the seat of `who`, which merges the commit.
    /// Returns the device, the commit, and the used key package.
    fn add_device(
        &mut self,
        who: Who,
        numbered: Numbered,
    ) -> Result<(Seat, Vec<u8>, KeyPackage)> {
        let (mut device, package) = self.package(who, numbered)?;
        let (gid, group) = (self.gid.clone(), self.group);
        let own = self.at(who).root.clone();
        let peer = self.peer(&own);
        let leaf = self.at(who).leaf.clone();
        let adds = vec![package.clone()];
        let (commit, welcome) =
            self.at(who).vault.transaction(|conn| {
                let signer = signer_of(conn, &leaf);
                let made = if group {
                    let plan = Plan { adds, ..plan() };
                    let made =
                        commit(conn, &gid, &signer, plan, usize::MAX)?;
                    (made.commit, made.welcome)
                } else {
                    let none = &[];
                    change_devices(
                        conn, &gid, &signer, &own, &peer, &adds, none,
                    )?
                };
                merge_pending(conn, &gid)?;
                Ok(made)
            })?;
        self.join(&mut device, &welcome.expect("welcome"))?;
        Ok((device, commit, package))
    }

    fn forge(&mut self, who: Who, forge: Forge) -> Result<Vec<u8>> {
        let gid = self.gid.clone();
        let seat = self.at(who);
        let leaf = seat.leaf.clone();
        seat.vault.transaction(|conn| {
            let provider = Provider::new(conn);
            let signer = signer_of(conn, &leaf);
            clear_pending(conn, &gid)?;
            let mut group = load(conn, &gid)?;
            let removes = group.members().filter(|member| {
                forge.removes.iter().any(|key| member_is(member, key))
            });
            let removes: Vec<_> = removes.map(|m| m.index).collect();
            assert_eq!(removes.len(), forge.removes.len());
            let mut builder = group
                .commit_builder()
                .consume_proposal_store(forge.stored)
                .propose_removals(removes)
                .propose_adds(forge.adds)
                .force_self_update(true);
            if let Some(leaf) = forge.leaf {
                builder = builder.leaf_node_parameters(leaf);
            }
            if let Some(context) = forge.context {
                builder =
                    builder.propose_group_context_extensions(context)?;
            }
            if let Some(psk) = forge.psk {
                let psk = Box::new(PreSharedKeyProposal::new(psk));
                let psk = Proposal::PreSharedKey(psk);
                builder = builder.add_proposal(psk);
            }
            let builder = builder.load_psks(provider.storage())?;
            let (rand, crypto) = (provider.rand(), provider.crypto());
            let built = if forge.new_key {
                let (new, credential_with_key, _) = new_identity(conn)?;
                let new =
                    NewSignerBundle { signer: &new, credential_with_key };
                builder.build_with_new_signer(
                    rand,
                    crypto,
                    &signer,
                    new,
                    |_| true,
                )?
            } else {
                builder.build(rand, crypto, &signer, |_| true)?
            };
            let bundle = built.stage_commit(&provider)?;
            Ok(bundle.into_messages().0.to_bytes()?)
        })
    }

    fn open(&mut self, who: Who, bytes: &[u8]) -> Result<Seen> {
        let own = self.at(who).root.clone();
        let peer = self.peer(&own);
        let (gid, group) = (self.gid.clone(), self.group);
        let creator = self.lost.root.clone();
        read(self.at(who), &gid, group, &peer, &creator, bytes)
    }

    /// Like `open`, for a leaf that has no place in the room.
    fn open_at(&self, seat: &mut Seat, bytes: &[u8]) -> Result<Seen> {
        let peer = self.peer(&seat.root);
        let creator = &self.lost.root;
        read(seat, &self.gid, self.group, &peer, creator, bytes)
    }

    /// Brings a person back from the seat of `who`. The commit waits.
    fn bring(
        &mut self,
        who: Who,
        package: &KeyPackage,
        inline: usize,
    ) -> Result<Committed> {
        let gid = self.gid.clone();
        let seat = self.at(who);
        let leaf = seat.leaf.clone();
        seat.vault.transaction(|conn| {
            clear_pending(conn, &gid)?;
            let signer = signer_of(conn, &leaf);
            bring_back(conn, &gid, &signer, package.clone(), inline)
        })
    }

    fn merge(&mut self, who: Who) -> Result<()> {
        let gid = self.gid.clone();
        self.at(who).vault.transaction(|conn| merge_pending(conn, &gid))
    }

    /// The lost person comes back through the helper, which merges. The
    /// others did not read the commit yet.
    fn come_back(
        &mut self,
        numbered: Numbered,
    ) -> Result<(Seat, Vec<u8>, KeyPackage)> {
        let (mut seat, package) = self.package(Who::Lost, numbered)?;
        let made = self.bring(Who::Helper, &package, usize::MAX)?;
        self.merge(Who::Helper)?;
        self.join(&mut seat, &made.welcome.expect("welcome"))?;
        Ok((seat, made.commit, package))
    }

    /// What the check of a return says of the pending commit of `who`.
    fn verdict(&mut self, who: Who) -> Result<()> {
        let gid = self.gid.clone();
        self.at(who).vault.transaction(|conn| {
            let group = load(conn, &gid)?;
            let staged = group.pending_commit().expect("pending");
            let own = group.own_leaf_index();
            let before = group_links(&group)?;
            let after = links_after(&group, &before, staged)?;
            let back = judge_return(&group, &before, &after, own, staged)?;
            assert!(back.is_some(), "no return in the commit");
            Ok(())
        })
    }

    /// The commit of the helper is refused by its own check, for the
    /// rule `rule` or with none for its form, and by `who`.
    fn bad(
        &mut self,
        who: &[Who],
        forge: Forge,
        rule: Option<RuleError>,
    ) -> Result<()> {
        let commit = self.forge(Who::Helper, forge)?;
        let error = self.verdict(Who::Helper).expect_err("a bad return");
        assert_eq!(broken(&error), rule);
        assert!(rule.is_some() || error.is::<InvalidPacket>());
        self.refused(who, &commit)
    }

    /// The request `package` brings nobody back, by the check of the
    /// helper and by the check of `who`.
    fn no_return(
        &mut self,
        who: &[Who],
        package: &KeyPackage,
        removes: Vec<Token>,
        rule: Option<RuleError>,
    ) -> Result<()> {
        let gid = self.gid.clone();
        // a forged commit of before can wait
        let vault = &mut self.helper.vault;
        vault.transaction(|conn| clear_pending(conn, &gid))?;
        let made = self.bring(Who::Helper, package, usize::MAX);
        let error = made.map(|_| ()).expect_err("a bad request");
        assert_eq!(broken(&error), rule);
        let on = self.helper.vault.transaction(|conn| {
            assert!(!pending_commit(conn, &gid)?);
            Ok(group::devices_on(&load(conn, &gid)?))
        })?;
        let context = if on { None } else { context(self, None, true)? };
        let adds = vec![package.clone()];
        let forge = Forge { adds, removes, context, ..Forge::default() };
        self.bad(who, forge, rule)
    }

    /// The seat of `who` removes the own leaf `leaf`; the helper and
    /// the other seat take the commit.
    fn remove_own(&mut self, who: Who, leaf: &Token) -> Result<()> {
        let removes = vec![leaf.clone()];
        let forge = Forge { removes, ..Forge::default() };
        let commit = self.forge(who, forge)?;
        self.merge(who)?;
        for who in [Who::Helper, Who::Other] {
            assert_eq!(self.open(who, &commit)?, Seen::Commit);
        }
        Ok(())
    }

    fn state(&mut self) -> Result<GroupState> {
        let gid = self.gid.clone();
        self.helper.vault.transaction(|conn| state(conn, &gid))
    }

    /// Each of `who` refuses the commit as a bad packet and keeps its
    /// epoch.
    fn refused(&mut self, who: &[Who], bytes: &[u8]) -> Result<()> {
        let gid = self.gid.clone();
        for who in who {
            let before = epoch(&mut self.at(*who).vault, &gid)?;
            let error = self.open(*who, bytes).expect_err("refused");
            assert!(error.is::<InvalidPacket>(), "{error:?}");
            assert_eq!(epoch(&mut self.at(*who).vault, &gid)?, before);
        }
        Ok(())
    }
}

fn read(
    seat: &mut Seat,
    gid: &[u8],
    group: bool,
    peer: &Token,
    creator: &Token,
    bytes: &[u8],
) -> Result<Seen> {
    let own = seat.root.clone();
    seat.vault.transaction(|conn| {
        let (text, returned) = if group {
            match open_group(conn, gid, bytes, true)? {
                Opened::Text(text, from, _) => (Some((text, from)), None),
                Opened::Commit(info) => (None, info.returned),
                Opened::Leaving(_) => (None, None),
            }
        } else {
            let opened =
                open_devices(conn, gid, &own, peer, creator, bytes)?;
            let text = opened.text.map(|(text, from, _)| (text, from));
            (text, opened.returned)
        };
        Ok(match (text, returned) {
            (Some((text, from)), _) => Seen::Text(text, from),
            (None, Some(root)) => Seen::Return(root),
            (None, None) => Seen::Commit,
        })
    })
}

fn broken(error: &anyhow::Error) -> Option<RuleError> {
    error.downcast_ref::<RuleBroken>().map(|broken| broken.0)
}

fn plan() -> Plan {
    Plan {
        adds: Vec::new(),
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: None,
        own_name: None,
    }
}

fn device(number: u64) -> Numbered {
    Numbered { number, kind: LinkKind::Device }
}

fn back(number: u64) -> Numbered {
    Numbered { number, kind: LinkKind::Return }
}

/// Own leaf parameters with this name and link.
fn leaf_with(
    name: Option<&str>,
    link: Option<&DeviceLink>,
) -> Result<LeafNodeParameters> {
    Ok(LeafNodeParameters::builder()
        .with_extensions(extension::member_extensions(name, link)?)
        .with_capabilities(extension::capabilities())
        .build())
}

#[test]
fn a_rekey_does_not_lower_the_number() -> Result<()> {
    for mut room in [group_room()?, direct_room()?] {
        let gid = room.gid.clone();
        let (mut second, commit, _) =
            room.add_device(Who::Helper, device(9))?;
        room.open(Who::Lost, &commit)?;
        room.open(Who::Other, &commit)?;
        let root = room.root(Who::Helper)?;
        let leaf = second.leaf.clone();
        let mut rekey = |numbered| {
            let vault = &mut second.vault;
            vault.transaction(|conn| clear_pending(conn, &gid))?;
            let link =
                |id: &MemberId| sign_numbered(&root, &gid, id, numbered);
            forged_rekey_with(vault, &gid, &leaf, link, None, &[])
        };
        let all = [Who::Lost, Who::Helper, Who::Other];
        for bad in [device(8), back(8), back(10)] {
            let commit = rekey(bad)?;
            room.refused(&all, &commit)?;
        }
        // the same number is not lower
        let commit = rekey(device(9))?;
        for who in all {
            assert_eq!(room.open(who, &commit)?, Seen::Commit);
        }
    }
    Ok(())
}

#[test]
fn a_rekey_of_a_root_leaf_makes_no_return() -> Result<()> {
    let mut room = direct_room()?;
    let gid = room.gid.clone();
    let root = room.root(Who::Lost)?;
    let leaf = room.lost.leaf.clone();
    let link = |id: &MemberId| sign_numbered(&root, &gid, id, back(10));
    let vault = &mut room.lost.vault;
    let commit = forged_rekey_with(vault, &gid, &leaf, link, None, &[])?;
    // a bad packet, not a new key of the peer
    room.refused(&[Who::Helper, Who::Other], &commit)
}

#[test]
fn an_update_keeps_the_link_of_the_leaf() -> Result<()> {
    for mut room in [group_room()?, direct_room()?] {
        let gid = room.gid.clone();
        let (second, commit, _) = room.add_device(Who::Lost, device(9))?;
        room.open(Who::Helper, &commit)?;
        room.open(Who::Other, &commit)?;
        let root = room.root(Who::Lost)?;
        let leaf = MemberId(second.leaf.clone());
        let first = std::mem::replace(&mut room.lost, second);
        for bad in [device(8), device(10), back(10)] {
            let link = sign_numbered(&root, &gid, &leaf, bad)?;
            let leaf = Some(leaf_with(Some("new"), Some(&link))?);
            let commit =
                room.forge(Who::Lost, Forge { leaf, ..Forge::default() })?;
            room.refused(&[Who::Helper, Who::Other], &commit)?;
        }
        let link = sign_numbered(&root, &gid, &leaf, device(9))?;
        let leaf = Some(leaf_with(Some("new"), Some(&link))?);
        let commit =
            room.forge(Who::Lost, Forge { leaf, ..Forge::default() })?;
        assert_eq!(room.open(Who::Helper, &commit)?, Seen::Commit);
        drop(first);
    }
    Ok(())
}

#[test]
fn a_used_key_package_does_not_replace_its_leaf() -> Result<()> {
    // the leaf has lost the secrets of its package, so this would put
    // the device out, and the tree would look the same
    let mut room = group_room()?;
    let (second, commit, package) =
        room.add_device(Who::Lost, device(9))?;
    room.open(Who::Helper, &commit)?;
    room.open(Who::Other, &commit)?;
    let commit = room.forge(
        Who::Helper,
        Forge {
            adds: vec![package],
            removes: vec![second.leaf.clone()],
            leaf: Some(leaf_with(Some("new"), None)?),
            ..Forge::default()
        },
    )?;
    room.refused(&[Who::Lost, Who::Other], &commit)
}

#[test]
fn a_leaf_key_does_not_come_back_in_its_removal() -> Result<()> {
    // openmls puts the adds first, but another client need not
    let id = |byte| MemberId(Fixed([byte; 32]));
    let link = device::LeafLink { root: id(1), number: 9, returns: true };
    let before = Links::from([(id(2), link.clone())]);
    let mut after = Links::new();
    assert!(add_link(&before, &mut after, id(2), link.clone()).is_err());
    add_link(&before, &mut after, id(3), link.clone())?;
    assert!(add_link(&before, &mut after, id(3), link).is_err());
    Ok(())
}

/// The lost person has a second device in the room.
fn with_two_devices(room: &mut Room) -> Result<Seat> {
    let (second, commit, _) = room.add_device(Who::Lost, device(5))?;
    room.open(Who::Helper, &commit)?;
    if room.other.is_some() {
        room.open(Who::Other, &commit)?;
    }
    Ok(second)
}

/// A person comes back, and all present leaves talk with the new leaf.
/// The old leaves `old` learn of it and read nothing new.
fn check_a_return(mut room: Room, mut old: Vec<Seat>) -> Result<()> {
    let gid = room.gid.clone();
    let root = MemberId(room.lost.root.clone());
    let before = room.state()?;
    let (mut seat, commit, _) = room.come_back(back(6))?;
    let mut present = vec![Who::Helper];
    if room.other.is_some() {
        let seen = room.open(Who::Other, &commit)?;
        assert_eq!(seen, Seen::Return(root.clone()));
        present.push(Who::Other);
    }
    // the roles, the title, and the tokens stay
    assert!(room.state()? == before);
    let links = room.helper.vault.transaction(|conn| {
        assert!(group::devices_on(&load(conn, &gid)?));
        leaf_links(conn, &gid)
    })?;
    let own: Vec<_> =
        links.into_iter().filter(|(_, link)| link.root == root).collect();
    let leaf = MemberId(seat.leaf.clone());
    let link =
        device::LeafLink { root: root.clone(), number: 6, returns: true };
    assert_eq!(own, [(leaf.clone(), link)]);
    let key = seat.leaf.clone();
    let from_new = text(&mut seat.vault, &gid, &key, b"i am back")?;
    let helper = room.helper.leaf.clone();
    let to_new = text(&mut room.helper.vault, &gid, &helper, b"hello")?;
    for who in present {
        let seen = room.open(who, &from_new)?;
        assert_eq!(seen, Seen::Text(b"i am back".into(), root.clone()));
    }
    let from = MemberId(room.helper.root.clone());
    let seen = room.open_at(&mut seat, &to_new)?;
    assert_eq!(seen, Seen::Text(b"hello".into(), from));
    // the first leaf is still at its place in the room
    for at in 0..=old.len() {
        let mut open = |bytes: &[u8]| match old.get_mut(at) {
            Some(seat) => room.open_at(seat, bytes),
            None => room.open(Who::Lost, bytes),
        };
        let error = open(&commit).expect_err("replaced");
        let replaced = error.downcast_ref::<ReplacedByReturn>();
        assert_eq!(replaced.map(|new| &new.0), Some(&leaf));
        assert!(open(&from_new).is_err() && open(&to_new).is_err());
    }
    Ok(())
}

#[test]
fn a_member_brings_a_person_back() -> Result<()> {
    // one leaf, which is the root itself, and no linked leaf yet
    check_a_return(small_room()?, Vec::new())?;
    check_a_return(group_room()?, Vec::new())?;
    for mut room in [direct_room()?, group_room()?] {
        // the lost person of the group is the owner
        let second = with_two_devices(&mut room)?;
        check_a_return(room, vec![second])?;
    }
    Ok(())
}

#[test]
fn a_person_comes_back_again_and_adds_a_device() -> Result<()> {
    for mut room in [direct_room()?, group_room()?] {
        let (mut first, commit, _) = room.come_back(back(6))?;
        room.open(Who::Other, &commit)?;
        let (second, commit, _) = room.come_back(back(7))?;
        room.open(Who::Other, &commit)?;
        let error = room.open_at(&mut first, &commit).unwrap_err();
        assert!(error.is::<ReplacedByReturn>());
        // the joins above and below take a tree with a return link
        let root = room.root(Who::Lost)?;
        room.lost = second;
        room.lost.vault.transaction(|conn| keep_signer(conn, &root))?;
        let (_, commit, _) = room.add_device(Who::Lost, device(8))?;
        for who in [Who::Helper, Who::Other] {
            assert_eq!(room.open(who, &commit)?, Seen::Commit);
        }
    }
    Ok(())
}

#[test]
fn an_old_request_does_not_work_again() -> Result<()> {
    for mut room in [direct_room()?, group_room()?] {
        let (new, commit, package) = room.come_back(back(6))?;
        room.open(Who::Other, &commit)?;
        // while the leaf of the request is present
        let leaf = new.leaf.clone();
        room.no_return(&[Who::Other], &package, vec![leaf], None)?;
        // after a new linked device took the place of that leaf
        let root = room.root(Who::Lost)?;
        room.lost = new;
        room.lost.vault.transaction(|conn| keep_signer(conn, &root))?;
        let (device, commit, _) = room.add_device(Who::Lost, device(7))?;
        room.open(Who::Helper, &commit)?;
        room.open(Who::Other, &commit)?;
        let first = std::mem::replace(&mut room.lost, device);
        room.remove_own(Who::Lost, &first.leaf)?;
        let leaf = room.lost.leaf.clone();
        let rule = Some(RuleError::Return);
        let all = [Who::Lost, Who::Other];
        room.no_return(&all, &package, vec![leaf], rule)?;
    }
    Ok(())
}

#[test]
fn an_old_leaf_learns_of_the_return() -> Result<()> {
    for (mut room, loss) in [
        (direct_room()?, true),
        (group_room()?, true),
        (group_room()?, false),
    ] {
        let gid = room.gid.clone();
        // a bad return is a bad packet for the old leaf too
        let (_, package) = room.package(Who::Lost, back(0))?;
        let leaf = room.lost.leaf.clone();
        let rule = Some(RuleError::Return);
        let all = [Who::Lost, Who::Other];
        room.no_return(&all, &package, vec![leaf], rule)?;
        let (new, commit, _) = room.come_back(back(1))?;
        let before = epoch(&mut room.lost.vault, &gid)?;
        let error = if loss {
            room.open(Who::Lost, &commit).unwrap_err()
        } else {
            let opened = room.lost.vault.transaction(|conn| {
                open_group(conn, &gid, &commit, false)
            });
            opened.map(|_| ()).unwrap_err()
        };
        assert!(!error.is::<SelfRemoved>());
        let error = error.downcast::<ReplacedByReturn>()?;
        assert_eq!(error.0 .0, new.leaf);
        assert_eq!(epoch(&mut room.lost.vault, &gid)?, before);
    }
    Ok(())
}

/// The context of the room with the title `title`, and with the device
/// capability when `devices`.
fn context(
    room: &mut Room,
    title: Option<&str>,
    devices: bool,
) -> Result<Option<Extensions<GroupContext>>> {
    let mut state = room.state()?;
    if let Some(title) = title {
        state.title = title.into();
    }
    Ok(Some(extension::context_extensions(&state, devices)?))
}

#[test]
fn each_member_refuses_a_bad_return() -> Result<()> {
    for mut room in [direct_room()?, group_room()?] {
        let second = with_two_devices(&mut room)?;
        let all = [Who::Lost, Who::Other];
        let rule = Some(RuleError::Return);
        let old = vec![room.lost.leaf.clone(), second.leaf.clone()];
        let (_, package) = room.package(Who::Lost, back(6))?;
        let good = |adds: Vec<KeyPackage>| Forge {
            adds,
            removes: old.clone(),
            ..Forge::default()
        };
        // the numbers of the two leaves are 0 and 5
        for number in [0, 4, 5] {
            let (_, package) = room.package(Who::Lost, back(number))?;
            room.bad(&all, good(vec![package]), rule)?;
        }
        // an old leaf stays, each of the two or both
        for stays in 0..=2 {
            let mut forge = good(vec![package.clone()]);
            match stays {
                2 => forge.removes.clear(),
                at => drop(forge.removes.remove(at)),
            }
            room.bad(&all, forge, rule)?;
        }
        // one more leaf: of the same person, of the committer, and of
        // a new person
        let (_, device_too) = room.package(Who::Lost, device(9))?;
        let (_, two) = room.package(Who::Lost, back(9))?;
        let (_, own) = room.package(Who::Helper, device(9))?;
        let (_, stranger) = device_package_with(|_| Ok(None))?;
        for more in [device_too, two, own, stranger] {
            let forge = good(vec![package.clone(), more]);
            room.bad(&all, forge, rule)?;
        }
        // one more removal: in a direct chat a device of the committer,
        // in a group another person
        let mut forge = good(vec![package.clone()]);
        forge.removes.push(room.at(Who::Other).leaf.clone());
        room.bad(&all, forge, rule)?;
        // a new name, or new capabilities, of the committer
        let odd = Capabilities::new(
            None,
            None,
            Some(&[
                ExtensionType::Unknown(extension::EXTENSION_TYPE),
                ExtensionType::Unknown(extension::MEMBER_EXTENSION_TYPE),
                ExtensionType::Unknown(device::DEVICE_EXTENSION_TYPE),
                ExtensionType::Unknown(0xF0FF),
            ]),
            None,
            None,
        );
        let odd = LeafNodeParameters::builder()
            .with_extensions(Extensions::empty())
            .with_capabilities(odd)
            .build();
        for leaf in [leaf_with(Some("new"), None)?, odd] {
            let mut forge = good(vec![package.clone()]);
            forge.leaf = Some(leaf);
            room.bad(&all, forge, None)?;
        }
        // a new signature key of the committer: a bad packet, not a new
        // key of the peer
        let mut forge = good(vec![package.clone()]);
        forge.leaf = Some(leaf_with(None, None)?);
        forge.new_key = true;
        room.bad(&all, forge, None)?;
        // a link that the root signed for another group
        let root = room.root(Who::Lost)?;
        let (_, foreign) = device_package_with(|id| {
            sign_numbered(&root, &[9; 32], id, back(6)).map(Some)
        })?;
        room.no_return(&all, &foreign, old.clone(), None)?;
        // a context proposal, also one that changes nothing, as the
        // device capability is on
        for title in [None, Some("other")] {
            let mut forge = good(vec![package.clone()]);
            forge.context = context(&mut room, title, true)?;
            room.bad(&all, forge, None)?;
        }
        // a pre-shared key that each member has
        let psk = openmls::schedule::PreSharedKeyId::external(
            b"psk".to_vec(),
            vec![7; 32],
        );
        for who in [Who::Lost, Who::Helper, Who::Other] {
            room.at(who).vault.transaction(|conn| {
                Ok(psk.store(&Provider::new(conn), &[8; 32])?)
            })?;
        }
        let mut forge = good(vec![package.clone()]);
        forge.psk = Some(psk);
        room.bad(&all, forge, None)?;
        // the same commit with none of these is good
        let commit = room.forge(Who::Helper, good(vec![package]))?;
        room.verdict(Who::Helper)?;
        let root = MemberId(room.lost.root.clone());
        assert_eq!(room.open(Who::Other, &commit)?, Seen::Return(root));
    }
    Ok(())
}

#[test]
fn a_return_turns_on_only_the_device_capability() -> Result<()> {
    for mut room in [small_room()?, group_room()?] {
        let who: &[Who] = if room.group {
            &[Who::Lost, Who::Other]
        } else {
            &[Who::Lost]
        };
        let (_, package) = room.package(Who::Lost, back(1))?;
        let good = Forge {
            adds: vec![package],
            removes: vec![room.lost.leaf.clone()],
            ..Forge::default()
        };
        let with = |context| Forge {
            adds: good.adds.clone(),
            removes: good.removes.clone(),
            context,
            ..Forge::default()
        };
        // no proposal, and one that keeps the capability off
        room.bad(who, with(None), None)?;
        let off = context(&mut room, None, false)?;
        room.bad(who, with(off), None)?;
        let titled = context(&mut room, Some("other"), true)?;
        room.bad(who, with(titled), Some(RuleError::Return))?;
        let on = context(&mut room, None, true)?;
        let commit = room.forge(Who::Helper, with(on))?;
        room.verdict(Who::Helper)?;
        let error = room.open(Who::Lost, &commit).unwrap_err();
        assert!(error.is::<ReplacedByReturn>());
        if room.group {
            let root = MemberId(room.lost.root.clone());
            let seen = room.open(Who::Other, &commit)?;
            assert_eq!(seen, Seen::Return(root));
        }
    }
    Ok(())
}

#[test]
fn a_return_takes_no_waiting_proposal() -> Result<()> {
    let mut room = group_room()?;
    let gid = room.gid.clone();
    let second = with_two_devices(&mut room)?;
    let leaf = room.lost.leaf.clone();
    let proposal = room
        .lost
        .vault
        .transaction(|conn| leave(conn, &gid, &signer_of(conn, &leaf)))?;
    room.open(Who::Helper, &proposal)?;
    room.open(Who::Other, &proposal)?;
    let (_, package) = room.package(Who::Lost, back(6))?;
    // the first leaf goes by its own proposal, by reference
    let forge = Forge {
        adds: vec![package.clone()],
        removes: vec![second.leaf.clone()],
        stored: true,
        ..Forge::default()
    };
    room.bad(&[Who::Other], forge, None)?;
    // the third person also waits to leave, and it does not stop a
    // return
    let other = room.at(Who::Other);
    let leaf = other.leaf.clone();
    let proposal = other
        .vault
        .transaction(|conn| leave(conn, &gid, &signer_of(conn, &leaf)))?;
    room.open(Who::Helper, &proposal)?;
    let made = room.bring(Who::Helper, &package, usize::MAX)?;
    let root = MemberId(room.lost.root.clone());
    assert_eq!(room.open(Who::Other, &made.commit)?, Seen::Return(root));
    Ok(())
}

#[test]
fn a_return_link_makes_no_normal_device() -> Result<()> {
    for mut room in [direct_room()?, group_room()?] {
        let made = room.add_device(Who::Lost, back(6));
        let error = made.map(|_| ()).unwrap_err();
        assert_eq!(broken(&error), Some(RuleError::Return));
        let (_, package) = room.package(Who::Lost, back(6))?;
        let made = room.bring(Who::Lost, &package, usize::MAX);
        let error = made.map(|_| ()).unwrap_err();
        assert_eq!(broken(&error), Some(RuleError::Return));
        let all = [Who::Helper, Who::Other];
        let second = with_two_devices(&mut room)?;
        // also when all other own leaves go
        for removes in [Vec::new(), vec![second.leaf.clone()]] {
            let forge = Forge {
                adds: vec![package.clone()],
                removes,
                ..Forge::default()
            };
            let commit = room.forge(Who::Lost, forge)?;
            let error = room.verdict(Who::Lost).unwrap_err();
            assert_eq!(broken(&error), Some(RuleError::Return));
            room.refused(&all, &commit)?;
        }
    }
    Ok(())
}

#[test]
fn a_member_does_not_bring_a_normal_device() -> Result<()> {
    for mut room in [direct_room()?, group_room()?] {
        with_two_devices(&mut room)?;
        let (_, package) = room.package(Who::Lost, device(6))?;
        let made = room.bring(Who::Helper, &package, usize::MAX);
        let error = made.map(|_| ()).unwrap_err();
        assert_eq!(broken(&error), Some(RuleError::Return));
    }
    Ok(())
}

#[test]
fn a_removed_person_does_not_come_back() -> Result<()> {
    let mut room = group_room()?;
    with_two_devices(&mut room)?;
    let gid = room.gid.clone();
    // the owner removes the third person
    let root = room.at(Who::Other).root.clone();
    let leaf = room.lost.leaf.clone();
    let mut next = room.state()?;
    next.roles.remove(&MemberId(root.clone()));
    let commit = room.lost.vault.transaction(|conn| {
        let signer = signer_of(conn, &leaf);
        let removes = vec![MemberId(root)];
        let plan = Plan { removes, state: Some(next), ..plan() };
        let made = commit(conn, &gid, &signer, plan, usize::MAX)?;
        merge_pending(conn, &gid)?;
        Ok(made.commit)
    })?;
    room.open(Who::Helper, &commit)?;
    let (_, package) = room.package(Who::Other, back(6))?;
    let made = room.bring(Who::Helper, &package, usize::MAX);
    let error = made.map(|_| ()).unwrap_err();
    assert_eq!(broken(&error), Some(RuleError::Return));
    let forge = Forge { adds: vec![package], ..Forge::default() };
    room.bad(&[Who::Lost], forge, Some(RuleError::Return))
}

#[test]
fn a_return_that_fails_leaves_no_pending_commit() -> Result<()> {
    // the callers go on in the same transaction, with no rollback
    for (group, inline) in
        [(false, usize::MAX), (true, usize::MAX), (true, 0)]
    {
        let mut room = if group { group_room()? } else { small_room()? };
        let root = room.root(Who::Lost)?;
        let gid = room.gid.clone();
        // the leaf alone is larger than a record
        let name = "n".repeat(MAX_ENVELOPE);
        let home = tempfile::tempdir()?;
        let mut vault = Vault::create(&home.path().join("d"), PASSWORD)?;
        let package = vault.transaction(|conn| {
            let (own, credential, id) = new_identity(conn)?;
            let link = sign_numbered(&root, &gid, &id, back(6))?;
            let extensions =
                extension::member_extensions(Some(&name), Some(&link))?;
            key_package(conn, &own, credential, extensions)
        })?;
        let leaf = room.helper.leaf.clone();
        room.helper.vault.transaction(|conn| {
            let signer = signer_of(conn, &leaf);
            let made = bring_back(conn, &gid, &signer, package, inline);
            let error = made.map(|_| ()).expect_err("too large");
            assert!(error.to_string().contains("envelope"), "{error}");
            assert!(!pending_commit(conn, &gid)?);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_large_welcome_of_a_return_leaves_the_tree_out() -> Result<()> {
    let mut room = group_room()?;
    let (mut seat, package) = room.package(Who::Lost, back(6))?;
    let made = room.bring(Who::Helper, &package, 0)?;
    let (tree, welcome) = (made.tree.unwrap(), made.welcome.unwrap());
    assert!(room.join(&mut seat, &welcome).is_err());
    let gid = Fixed(room.gid.as_slice().try_into()?);
    let (leaf, root) =
        (MemberId(seat.leaf.clone()), MemberId(seat.root.clone()));
    seat.vault.transaction(|conn| {
        let (tree, id) = (Some(tree.as_slice()), Some(&gid));
        join_group(conn, &welcome, tree, &leaf, &root, id, &[])
    })?;
    let seen = room.open(Who::Other, &made.commit)?;
    assert_eq!(seen, Seen::Return(root));
    Ok(())
}
