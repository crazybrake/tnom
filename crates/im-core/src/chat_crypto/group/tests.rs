use super::*;
use crate::chat_crypto::{create_group, key_package, seal};
use crate::group::device::{sign_link, DeviceChange};
use crate::group::{
    load_signer, new_identity, GroupState, InviteKind, InviteRecord,
    MemberId, Role,
};
use crate::vault::Vault;
use anyhow::Result;
use im_wire::{Blob, Fixed};

const PASSWORD: &[u8] = b"synthetic group crypto password";
const NOW: u64 = 1_800_000_000;

#[test]
fn name_records_keep_legacy_names_and_explicit_removal() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut vault = Vault::create(&directory.path().join("a"), PASSWORD)?;
    vault.transaction(|conn| {
        for (name, revision, expected) in [
            (Some("Legacy"), None, Some((Some("Legacy".into()), 0))),
            (None, None, None),
            (Some("Current"), Some(7), Some((Some("Current".into()), 7))),
            (None, Some(8), Some((None, 8))),
        ] {
            let (signer, credential, _) = new_identity(conn)?;
            let extensions =
                extension::member_extensions_at(name, None, revision)?;
            let package =
                key_package(conn, &signer, credential, extensions)?;
            if let Some(bytes) =
                extension::member_bytes(package.leaf_node())
            {
                // The deployed text client reads only version and name.
                #[derive(serde::Deserialize)]
                struct LegacyName {
                    version: u16,
                    name: String,
                }
                let legacy: LegacyName = serde_json::from_slice(&bytes)?;
                assert_eq!(legacy.version, 1);
                assert_eq!(legacy.name, name.unwrap_or(""));
            }
            assert_eq!(
                extension::own_name_record(package.leaf_node()),
                expected
            );
            assert_eq!(
                extension::own_name_of(package.leaf_node()),
                name.map(str::to_owned)
            );
            assert!(extension::own_name_legacy_matches(
                package.leaf_node(),
                name
            ));
        }
        Ok(())
    })
}

#[test]
fn experimental_name_records_request_a_legacy_readable_rewrite(
) -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut vault = Vault::create(&directory.path().join("a"), PASSWORD)?;
    vault.transaction(|conn| {
        let (signer, credential, _) = new_identity(conn)?;
        let extensions = Extensions::from_vec(vec![Extension::Unknown(
            extension::MEMBER_EXTENSION_TYPE,
            UnknownExtension(
                br#"{"version":2,"name":"Current","revision":7}"#.to_vec(),
            ),
        )])?;
        let package = key_package(conn, &signer, credential, extensions)?;
        assert_eq!(
            extension::own_name_record(package.leaf_node()),
            Some((Some("Current".into()), 7))
        );
        assert!(!extension::own_name_legacy_matches(
            package.leaf_node(),
            Some("Current")
        ));
        Ok(())
    })
}

pub(crate) struct Member {
    pub vault: Vault,
    pub id: MemberId,
    pub _home: Option<tempfile::TempDir>,
}

pub(crate) struct Trio {
    pub _directory: tempfile::TempDir,
    pub gid: Vec<u8>,
    pub welcome: Vec<u8>,
    pub a: Member,
    pub b: Member,
    pub c: Member,
}

fn invited(owner: &MemberId) -> GroupState {
    let mut state = GroupState::group(
        Fixed([4; 32]),
        Fixed([5; 32]),
        "team",
        owner.clone(),
    )
    .unwrap();
    state.invites.push(InviteRecord {
        id: Fixed([7; 32]),
        kind: InviteKind::Link,
        uses_left: 5,
        expires_at: NOW + 86_400,
        approval: false,
        join_box: Fixed([8; 32]),
        creator: owner.clone(),
    });
    state
}

pub(crate) fn trio() -> Result<Trio> {
    trio_with(usize::MAX)
}

/// A group of three, before the joins: the vaults, the ids, the group,
/// its welcome, and the tree when the welcome left it out.
struct Founded {
    directory: tempfile::TempDir,
    vaults: [Vault; 3],
    ids: [MemberId; 3],
    gid: Vec<u8>,
    welcome: Vec<u8>,
    tree: Option<Vec<u8>>,
}

fn founded(inline: usize) -> Result<Founded> {
    let directory = tempfile::tempdir()?;
    let mut vaults = Vec::new();
    for name in ["a", "b", "c"] {
        vaults
            .push(Vault::create(&directory.path().join(name), PASSWORD)?);
    }
    let mut c_vault = vaults.pop().unwrap();
    let mut b_vault = vaults.pop().unwrap();
    let mut a_vault = vaults.pop().unwrap();
    let package = |vault: &mut Vault| {
        vault.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            Ok((
                key_package(
                    conn,
                    &signer,
                    credential,
                    Extensions::empty(),
                )?,
                id,
            ))
        })
    };
    let (b_package, b_id) = package(&mut b_vault)?;
    let (c_package, c_id) = package(&mut c_vault)?;
    let (gid, welcome, tree, a_id) = a_vault.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        let state = invited(&id);
        let gid = create_group(conn, &signer, credential, &state)?;
        let mut next = state.clone();
        next.roles.insert(b_id.clone(), Role::Member);
        next.roles.insert(c_id.clone(), Role::Member);
        next.invites[0].uses_left = 3;
        let plan = Plan {
            adds: vec![b_package.clone(), c_package.clone()],
            state: Some(next),
            ..empty()
        };
        let committed = commit(conn, &gid, &signer, plan, inline)?;
        crate::chat_crypto::merge_pending(conn, &gid)?;
        Ok((gid, committed.welcome.expect("welcome"), committed.tree, id))
    })?;
    Ok(Founded {
        directory,
        vaults: [a_vault, b_vault, c_vault],
        ids: [a_id, b_id, c_id],
        gid,
        welcome,
        tree,
    })
}

fn trio_with(inline: usize) -> Result<Trio> {
    let Founded { directory, vaults, ids, gid, welcome, tree } =
        founded(inline)?;
    let [a_vault, mut b_vault, mut c_vault] = vaults;
    let [a_id, b_id, c_id] = ids;
    for (vault, id) in [(&mut b_vault, &b_id), (&mut c_vault, &c_id)] {
        let expected = Fixed(gid.as_slice().try_into()?);
        let (joined, state) = vault.transaction(|conn| {
            join_group(
                conn,
                &welcome,
                tree.as_deref(),
                id,
                id,
                Some(&expected),
                &[],
            )
        })?;
        assert!(joined == gid);
        assert_eq!(state.roles.len(), 3);
        assert_eq!(state.roles.get(id), Some(&Role::Member));
    }
    let trio = Trio {
        _directory: directory,
        gid,
        welcome,
        a: Member { vault: a_vault, id: a_id, _home: None },
        b: Member { vault: b_vault, id: b_id, _home: None },
        c: Member { vault: c_vault, id: c_id, _home: None },
    };
    Ok(trio)
}

#[test]
fn a_small_welcome_keeps_the_tree() -> Result<()> {
    let found = founded(usize::MAX)?;
    assert!(found.tree.is_none());
    Ok(())
}

#[test]
fn a_large_welcome_leaves_the_tree_out() -> Result<()> {
    let mut found = founded(0)?;
    assert!(found.tree.is_some());
    // with no tree from outside, the welcome alone cannot join
    let id = found.ids[1].clone();
    let welcome = found.welcome.clone();
    let joined = found.vaults[1].transaction(|conn| {
        join_group(conn, &welcome, None, &id, &id, None, &[])
    });
    assert!(joined.is_err());
    Ok(())
}

#[test]
fn a_join_with_the_tree_from_outside_works() -> Result<()> {
    let mut t = trio_with(0)?;
    let gid = t.gid.clone();
    let sealed = text(&mut t.b, &gid, b"tree from outside")?;
    let opened = open(&mut t.a, &gid, &sealed)?;
    assert!(matches!(opened, Opened::Text(..)));
    Ok(())
}

#[test]
fn a_changed_tree_is_refused() -> Result<()> {
    let mut found = founded(0)?;
    let mut tree = found.tree.clone().expect("tree");
    let last = tree.len() - 1;
    tree[last] ^= 1;
    let id = found.ids[1].clone();
    let welcome = found.welcome.clone();
    let joined = found.vaults[1].transaction(|conn| {
        join_group(conn, &welcome, Some(&tree), &id, &id, None, &[])
    });
    assert!(joined.is_err());
    Ok(())
}

pub(crate) fn text(
    from: &mut Member,
    gid: &[u8],
    body: &[u8],
) -> Result<Vec<u8>> {
    let id = from.id.clone();
    from.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        seal(conn, gid, &signer, body)
    })
}

fn open(to: &mut Member, gid: &[u8], bytes: &[u8]) -> Result<Opened> {
    to.vault.transaction(|conn| open_group(conn, gid, bytes, true))
}

fn epoch(member: &mut Member, gid: &[u8]) -> Result<u64> {
    member.vault.transaction(|conn| {
        Ok(crate::chat_crypto::load(conn, gid)?.epoch().as_u64())
    })
}

fn make_commit(
    from: &mut Member,
    gid: &[u8],
    plan: Plan,
) -> Result<Vec<u8>> {
    let id = from.id.clone();
    from.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let commit = commit(conn, gid, &signer, plan, usize::MAX)?.commit;
        crate::chat_crypto::merge_pending(conn, gid)?;
        Ok(commit)
    })
}

fn current(member: &mut Member, gid: &[u8]) -> Result<GroupState> {
    member.vault.transaction(|conn| crate::chat_crypto::state(conn, gid))
}

#[test]
fn a_group_of_three_exchanges_text() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let hello = text(&mut t.a, &gid, b"hello")?;
    for member in [&mut t.b, &mut t.c] {
        match open(member, &gid, &hello)? {
            Opened::Text(body, from, _) => {
                assert_eq!(body, b"hello");
                assert!(from == t.a.id);
            }
            _ => panic!("expected text"),
        }
    }
    let reply = text(&mut t.b, &gid, b"hi")?;
    for member in [&mut t.a, &mut t.c] {
        let Opened::Text(body, from, _) = open(member, &gid, &reply)?
        else {
            panic!("expected text");
        };
        assert_eq!(body, b"hi");
        assert!(from == t.b.id);
    }
    Ok(())
}

#[test]
fn a_rename_by_a_member_is_merged_by_all() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let plan = Plan {
        adds: Vec::new(),
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: None,
        own_name: Some(Some("anna".into())),
    };
    let commit = make_commit(&mut t.c, &gid, plan)?;
    assert!(matches!(open(&mut t.a, &gid, &commit)?, Opened::Commit(_)));
    let names = t.a.vault.transaction(|conn| own_names(conn, &gid))?;
    assert_eq!(names, [(t.c.id.clone(), "anna".to_owned())]);
    Ok(())
}

#[test]
fn an_update_that_changes_the_signature_key_is_refused() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let forged = t.b.vault.transaction(|conn| {
        let (signer, credential, _) = new_identity(conn)?;
        let provider = Provider::new(conn);
        let mut group = crate::chat_crypto::load(conn, &gid)?;
        let parameters = LeafNodeParameters::builder()
            .with_credential_with_key(credential)
            .build();
        let bundle = group
            .commit_builder()
            .force_self_update(true)
            .leaf_node_parameters(parameters)
            .load_psks(provider.storage())
            .map_err(|_| invalid())?
            .build(provider.rand(), provider.crypto(), &signer, |_| true)
            .map_err(|_| invalid())?
            .stage_commit(&provider)
            .map_err(|_| invalid())?;
        Ok(bundle.into_messages().0.to_bytes()?)
    })?;
    let before = epoch(&mut t.a, &gid)?;
    assert!(open(&mut t.a, &gid, &forged).is_err());
    assert_eq!(epoch(&mut t.a, &gid)?, before);
    Ok(())
}

#[test]
fn a_commit_that_breaks_a_rule_is_not_merged() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let mut bad = current(&mut t.b, &gid)?;
    bad.roles.insert(t.c.id.clone(), Role::Admin);
    let id = t.b.id.clone();
    let forged =
        t.b.vault
            .transaction(|conn| {
                let signer = load_signer(conn, &id)?;
                // A modified client skips its own check.
                unchecked_commit(
                    conn,
                    &gid,
                    &signer,
                    Vec::new(),
                    extension::context_extensions(&bad, false)?,
                )
            })?
            .0;
    let before = epoch(&mut t.a, &gid)?;
    assert!(open(&mut t.a, &gid, &forged).is_err());
    assert!(open(&mut t.c, &gid, &forged).is_err());
    assert_eq!(epoch(&mut t.a, &gid)?, before);
    assert_eq!(epoch(&mut t.c, &gid)?, before);

    let mut good = current(&mut t.a, &gid)?;
    good.roles.insert(t.c.id.clone(), Role::Reader);
    let plan = Plan {
        adds: Vec::new(),
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: Some(good),
        own_name: None,
    };
    let valid = make_commit(&mut t.a, &gid, plan)?;
    let Opened::Commit(info) = open(&mut t.c, &gid, &valid)? else {
        panic!("expected commit");
    };
    assert!(info.committer == t.a.id);
    assert_eq!(info.new_state.roles.get(&t.c.id), Some(&Role::Reader));
    assert_eq!(epoch(&mut t.c, &gid)?, before + 1);
    let after = text(&mut t.a, &gid, b"after")?;
    assert!(matches!(open(&mut t.c, &gid, &after)?, Opened::Text(..)));
    Ok(())
}

#[test]
fn a_commit_that_breaks_a_rule_is_refused_by_its_author() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let mut bad = current(&mut t.b, &gid)?;
    bad.roles.insert(t.c.id.clone(), Role::Admin);
    let plan = Plan {
        adds: Vec::new(),
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: Some(bad),
        own_name: None,
    };
    assert!(make_commit(&mut t.b, &gid, plan).is_err());
    Ok(())
}

#[test]
fn a_leave_proposal_is_committed_by_another_member() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let id = t.c.id.clone();
    let proposal = t.c.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        leave(conn, &gid, &signer)
    })?;
    for member in [&mut t.a, &mut t.b] {
        let Opened::Leaving(who) = open(member, &gid, &proposal)? else {
            panic!("expected leaving");
        };
        assert!(who == t.c.id);
    }
    let id = t.b.id.clone();
    let committed = t.b.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let found = commit_proposals(conn, &gid, &signer)?;
        crate::chat_crypto::merge_pending(conn, &gid)?;
        Ok(found.expect("a commit"))
    })?;
    assert!(committed.leaving.contains(&t.c.id));
    let Opened::Commit(info) = open(&mut t.a, &gid, &committed.commit)?
    else {
        panic!("expected commit");
    };
    assert_eq!(info.leaving, vec![t.c.id.clone()]);
    assert!(info.removed.is_empty());
    assert!(info.added.is_empty());
    assert!(!info.new_state.roles.contains_key(&t.c.id));
    let after = text(&mut t.a, &gid, b"after")?;
    assert!(matches!(open(&mut t.b, &gid, &after)?, Opened::Text(..)));
    Ok(())
}

#[test]
fn a_leave_proposal_read_twice_is_committed_once() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let id = t.c.id.clone();
    let proposal = t.c.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        leave(conn, &gid, &signer)
    })?;
    // The same bytes are in the log two times; the second copy is
    // refused or ignored, and the store keeps one proposal.
    for member in [&mut t.a, &mut t.b] {
        assert!(matches!(
            open(member, &gid, &proposal)?,
            Opened::Leaving(_)
        ));
        let _ = open(member, &gid, &proposal);
        let count = member.vault.transaction(|conn| {
            let group = crate::chat_crypto::load(conn, &gid)?;
            Ok(group.pending_proposals().count())
        })?;
        assert_eq!(count, 1);
    }
    let id = t.b.id.clone();
    let committed = t.b.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let found = commit_proposals(conn, &gid, &signer)?;
        crate::chat_crypto::merge_pending(conn, &gid)?;
        Ok(found.expect("a commit"))
    })?;
    let Opened::Commit(info) = open(&mut t.a, &gid, &committed.commit)?
    else {
        panic!("expected commit");
    };
    assert_eq!(info.leaving, vec![t.c.id.clone()]);
    // The leaver holds the same reference, so it reads the commit.
    assert!(matches!(
        open(&mut t.c, &gid, &committed.commit)?,
        Opened::Commit(_)
    ));
    let after = text(&mut t.a, &gid, b"after")?;
    assert!(matches!(open(&mut t.b, &gid, &after)?, Opened::Text(..)));
    Ok(())
}

#[test]
fn a_removed_member_cannot_read_the_next_text() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let mut next = current(&mut t.a, &gid)?;
    next.roles.remove(&t.c.id);
    next.read = Fixed([9; 32]);
    let plan = Plan {
        adds: Vec::new(),
        removes: vec![t.c.id.clone()],
        remove_leaves: Vec::new(),
        state: Some(next),
        own_name: None,
    };
    let removal = make_commit(&mut t.a, &gid, plan)?;
    let Opened::Commit(info) = open(&mut t.b, &gid, &removal)? else {
        panic!("expected commit");
    };
    assert_eq!(info.removed, vec![t.c.id.clone()]);
    let _ = open(&mut t.c, &gid, &removal);
    let secret = text(&mut t.a, &gid, b"secret")?;
    assert!(matches!(open(&mut t.b, &gid, &secret)?, Opened::Text(..)));
    assert!(open(&mut t.c, &gid, &secret).is_err());
    Ok(())
}

#[test]
fn a_record_sealed_to_one_member_opens_only_for_it() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let to = t.b.id.clone();
    let sealed = t
        .a
        .vault
        .transaction(|conn| seal_to_member(conn, &gid, &to, b"token"))?;
    let id = t.b.id.clone();
    let opened = t.b.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        open_from_group(conn, &gid, &signer, &sealed)
    })?;
    assert_eq!(opened, b"token");
    let id = t.c.id.clone();
    let refused = t.c.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        Ok(open_from_group(conn, &gid, &signer, &sealed).is_err())
    })?;
    assert!(refused);
    let mut changed = sealed.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    let id = t.b.id.clone();
    let refused = t.b.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        Ok(open_from_group(conn, &gid, &signer, &changed).is_err())
    })?;
    assert!(refused);
    Ok(())
}

#[test]
fn the_leaver_cannot_commit_its_own_leave() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let id = t.c.id.clone();
    let found = t.c.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        leave(conn, &gid, &signer)?;
        commit_proposals(conn, &gid, &signer)
    })?;
    assert!(found.is_none());
    Ok(())
}

#[test]
fn a_commit_must_keep_the_context_extensions() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let same = current(&mut t.b, &gid)?;
    let id = t.b.id.clone();
    let forged =
        t.b.vault
            .transaction(|conn| {
                let signer = load_signer(conn, &id)?;
                let mut list: Vec<Extension> =
                    extension::context_extensions(&same, false)?
                        .iter()
                        .cloned()
                        .collect();
                list.push(Extension::ExternalSenders(Vec::new()));
                let extra = Extensions::from_vec(list)
                    .map_err(|_| anyhow::anyhow!("extensions"))?;
                unchecked_commit(conn, &gid, &signer, Vec::new(), extra)
            })?
            .0;
    assert!(open(&mut t.a, &gid, &forged).is_err());
    Ok(())
}

#[test]
fn a_welcome_with_a_bad_title_is_refused() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut a = Vault::create(&directory.path().join("a"), PASSWORD)?;
    let mut b = Vault::create(&directory.path().join("b"), PASSWORD)?;
    let (package, b_id) = b.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        Ok((
            key_package(conn, &signer, credential, Extensions::empty())?,
            id,
        ))
    })?;
    let welcome = a.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        let mut state = invited(&id);
        state.title = "bad\u{1b}[2J".into();
        let gid = create_group(conn, &signer, credential, &state)?;
        let mut next = state.clone();
        next.roles.insert(b_id.clone(), Role::Member);
        next.invites[0].uses_left = 4;
        let provider = crate::mls::Provider::new(conn);
        let mut group = crate::chat_crypto::load(conn, &gid)?;
        let bundle = group
            .commit_builder()
            .propose_adds(vec![package.clone()])
            .propose_group_context_extensions(
                extension::context_extensions(&next, false)?,
            )
            .map_err(|_| anyhow::anyhow!("proposal"))?
            .load_psks(provider.storage())
            .map_err(|_| anyhow::anyhow!("psks"))?
            .build(provider.rand(), provider.crypto(), &signer, |_| true)
            .map_err(|_| anyhow::anyhow!("build"))?
            .stage_commit(&provider)
            .map_err(|_| anyhow::anyhow!("stage"))?;
        Ok(bundle.into_messages().1.expect("welcome").to_bytes()?)
    })?;
    let joined = b.transaction(|conn| {
        Ok(join_group(conn, &welcome, None, &b_id, &b_id, None, &[])
            .is_err())
    })?;
    assert!(joined);
    Ok(())
}

#[test]
fn a_welcome_for_another_group_keeps_the_stored_group() -> Result<()> {
    let mut t = trio()?;
    let (gid, welcome, id) =
        (t.gid.clone(), t.welcome.clone(), t.b.id.clone());
    let other = Fixed([1; 32]);
    t.b.vault.transaction(|conn| {
        let refused =
            join_group(conn, &welcome, None, &id, &id, Some(&other), &[]);
        assert!(refused.is_err());
        // The group of b is still there and works.
        crate::chat_crypto::load(conn, &gid)?;
        Ok(())
    })?;
    let body = text(&mut t.b, &gid, b"still here")?;
    assert!(matches!(open(&mut t.a, &gid, &body)?, Opened::Text(..)));
    Ok(())
}

#[test]
fn a_text_from_the_last_epoch_opens_after_a_commit() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let early = text(&mut t.b, &gid, b"early")?;
    let mut next = current(&mut t.a, &gid)?;
    next.title = "renamed".into();
    let plan = Plan {
        adds: Vec::new(),
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: Some(next),
        own_name: None,
    };
    let change = make_commit(&mut t.a, &gid, plan)?;
    assert!(matches!(open(&mut t.c, &gid, &change)?, Opened::Commit(_)));
    assert!(matches!(open(&mut t.c, &gid, &early)?, Opened::Text(..)));
    Ok(())
}

fn empty() -> Plan {
    Plan {
        adds: Vec::new(),
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: None,
        own_name: None,
    }
}

/// A new vault with a leaf key and a key package that `root` links
/// to itself in the group. With `bad`, the link signature is wrong.
fn new_device(
    root: &mut Member,
    gid: &[u8],
    bad: bool,
) -> Result<(Member, KeyPackage)> {
    new_device_named(root, gid, bad, None)
}

fn new_device_named(
    root: &mut Member,
    gid: &[u8],
    bad: bool,
    name: Option<&str>,
) -> Result<(Member, KeyPackage)> {
    let home = tempfile::tempdir()?;
    let mut vault = Vault::create(&home.path().join("d"), PASSWORD)?;
    let root_id = root.id.clone();
    let root_signer =
        root.vault.transaction(|conn| load_signer(conn, &root_id))?;
    let (id, package) = vault.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        let mut link = sign_link(&root_signer, gid, &id)?;
        if bad {
            let mut bytes = link.signature.data().to_vec();
            bytes[0] ^= 1;
            link.signature = Blob::new(bytes)?;
        }
        let extensions = extension::member_extensions(name, Some(&link))?;
        let package = key_package(conn, &signer, credential, extensions)?;
        Ok((id, package))
    })?;
    Ok((Member { vault, id, _home: Some(home) }, package))
}

/// Adds a device of `member` and joins it. Also returns the commit
/// that the other leaves must open.
pub(crate) fn device_of(
    member: &mut Member,
    gid: &[u8],
) -> Result<(Member, Vec<u8>)> {
    device_of_named(member, gid, None)
}

fn device_of_named(
    member: &mut Member,
    gid: &[u8],
    name: Option<&str>,
) -> Result<(Member, Vec<u8>)> {
    let (mut device, package) =
        new_device_named(member, gid, false, name)?;
    let id = member.id.clone();
    let committed = member.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let plan = Plan { adds: vec![package], ..empty() };
        let committed = commit(conn, gid, &signer, plan, usize::MAX)?;
        crate::chat_crypto::merge_pending(conn, gid)?;
        Ok(committed)
    })?;
    let welcome = committed.welcome.expect("welcome");
    let expected = Fixed(gid.try_into()?);
    let leaf = device.id.clone();
    device.vault.transaction(|conn| {
        join_group(conn, &welcome, None, &leaf, &id, Some(&expected), &[])
    })?;
    Ok((device, committed.commit))
}

fn merge_all(
    members: Vec<&mut Member>,
    gid: &[u8],
    bytes: &[u8],
) -> Result<()> {
    for member in members {
        let opened = open(member, gid, bytes)?;
        assert!(matches!(opened, Opened::Commit(_)));
    }
    Ok(())
}

fn leaves(member: &mut Member, gid: &[u8]) -> Result<usize> {
    member.vault.transaction(|conn| {
        Ok(crate::chat_crypto::load(conn, gid)?.members().count())
    })
}

/// A key package of a new person. With `old`, it is from a client
/// from before devices: its leaf does not list `im.device.v1`.
fn new_package(
    old: bool,
) -> Result<(tempfile::TempDir, MemberId, KeyPackage)> {
    let home = tempfile::tempdir()?;
    let mut vault = Vault::create(&home.path().join("n"), PASSWORD)?;
    let (id, package) = vault.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        if !old {
            let none = Extensions::empty();
            let package = key_package(conn, &signer, credential, none)?;
            return Ok((id, package));
        }
        let capabilities = Capabilities::new(
            None,
            None,
            Some(&[
                ExtensionType::Unknown(extension::EXTENSION_TYPE),
                ExtensionType::Unknown(extension::MEMBER_EXTENSION_TYPE),
            ]),
            None,
            None,
        );
        let package = KeyPackage::builder()
            .leaf_node_capabilities(capabilities)
            .build(SUITE, &Provider::new(conn), &signer, credential)?
            .key_package()
            .clone();
        Ok((id, package))
    })?;
    Ok((home, id, package))
}

#[test]
fn a_text_from_a_device_opens_as_its_root() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let hello = text(&mut a2, &gid, b"from a2")?;
    let Opened::Text(body, from, _) = open(&mut t.b, &gid, &hello)? else {
        panic!("expected text");
    };
    assert_eq!(body, b"from a2");
    assert!(from == t.a.id);
    Ok(())
}

#[test]
fn a_device_reads_texts_of_others() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let hello = text(&mut t.b, &gid, b"from bob")?;
    let Opened::Text(body, from, _) = open(&mut a2, &gid, &hello)? else {
        panic!("expected text");
    };
    assert_eq!(body, b"from bob");
    assert!(from == t.b.id);
    Ok(())
}

#[test]
fn a_reader_adds_its_own_device() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let mut next = current(&mut t.a, &gid)?;
    next.roles.insert(t.c.id.clone(), Role::Reader);
    let plan = Plan { state: Some(next), ..empty() };
    let demoted = make_commit(&mut t.a, &gid, plan)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &demoted)?;
    let (_c2, added) = device_of(&mut t.c, &gid)?;
    for member in [&mut t.a, &mut t.b] {
        let Opened::Commit(info) = open(member, &gid, &added)? else {
            panic!("expected commit");
        };
        assert!(info.committer == t.c.id);
        assert!(info.added.is_empty());
        assert_eq!(info.devices.len(), 1);
    }
    assert_eq!(leaves(&mut t.a, &gid)?, 4);
    Ok(())
}

#[test]
fn a_device_with_a_link_to_another_root_is_refused() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (_device, package) = new_device(&mut t.a, &gid, false)?;
    let plan = Plan { adds: vec![package.clone()], ..empty() };
    assert!(make_commit(&mut t.b, &gid, plan).is_err());
    let state = current(&mut t.b, &gid)?;
    let id = t.b.id.clone();
    let forged = t.b.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        unchecked_commit(
            conn,
            &gid,
            &signer,
            vec![package],
            extension::context_extensions(&state, true)?,
        )
    })?;
    let before = epoch(&mut t.a, &gid)?;
    assert!(open(&mut t.a, &gid, &forged.0).is_err());
    assert!(open(&mut t.c, &gid, &forged.0).is_err());
    assert_eq!(epoch(&mut t.a, &gid)?, before);
    assert_eq!(epoch(&mut t.c, &gid)?, before);
    Ok(())
}

#[test]
fn a_bad_link_in_a_welcome_is_refused() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut device, package) = new_device(&mut t.a, &gid, true)?;
    let plan = Plan { adds: vec![package.clone()], ..empty() };
    assert!(make_commit(&mut t.a, &gid, plan).is_err());
    let state = current(&mut t.a, &gid)?;
    let id = t.a.id.clone();
    let (forged, welcome) = t.a.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        unchecked_commit(
            conn,
            &gid,
            &signer,
            vec![package],
            extension::context_extensions(&state, true)?,
        )
    })?;
    let before = epoch(&mut t.b, &gid)?;
    assert!(open(&mut t.b, &gid, &forged).is_err());
    assert_eq!(epoch(&mut t.b, &gid)?, before);
    let welcome = welcome.expect("welcome");
    let expected = Fixed(gid.as_slice().try_into()?);
    let leaf = device.id.clone();
    let refused = device.vault.transaction(|conn| {
        let joined = join_group(
            conn,
            &welcome,
            None,
            &leaf,
            &id,
            Some(&expected),
            &[],
        );
        let stored = MlsGroup::load(
            Provider::new(conn).storage(),
            &GroupId::from_slice(&gid),
        )?;
        Ok(joined.is_err() && stored.is_none())
    })?;
    assert!(refused);
    Ok(())
}

#[test]
fn removing_a_person_removes_all_its_leaves() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut b2, added) = device_of(&mut t.b, &gid)?;
    merge_all(vec![&mut t.a, &mut t.c], &gid, &added)?;
    let (mut b3, added) = device_of(&mut t.b, &gid)?;
    merge_all(vec![&mut t.a, &mut t.c, &mut b2], &gid, &added)?;
    assert_eq!(leaves(&mut t.a, &gid)?, 5);
    let mut next = current(&mut t.a, &gid)?;
    next.roles.remove(&t.b.id);
    let plan = Plan {
        removes: vec![t.b.id.clone()],
        state: Some(next),
        ..empty()
    };
    let removal = make_commit(&mut t.a, &gid, plan)?;
    let Opened::Commit(info) = open(&mut t.c, &gid, &removal)? else {
        panic!("expected commit");
    };
    assert_eq!(info.removed, vec![t.b.id.clone()]);
    assert!(info.devices.is_empty());
    assert!(!info.new_state.roles.contains_key(&t.b.id));
    assert_eq!(leaves(&mut t.c, &gid)?, 2);
    let _ = open(&mut b3, &gid, &removal);
    let secret = text(&mut t.a, &gid, b"secret")?;
    assert!(open(&mut b3, &gid, &secret).is_err());
    Ok(())
}

#[test]
fn a_device_removes_another_own_device() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let (a3, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c, &mut a2], &gid, &added)?;
    let plan = Plan { remove_leaves: vec![a3.id.clone()], ..empty() };
    let removal = make_commit(&mut a2, &gid, plan)?;
    let Opened::Commit(info) = open(&mut t.b, &gid, &removal)? else {
        panic!("expected commit");
    };
    assert!(info.committer == t.a.id);
    assert!(info.removed.is_empty() && info.leaving.is_empty());
    assert_eq!(
        info.devices,
        vec![DeviceChange {
            root: t.a.id.clone(),
            added: false,
            own_proposal: false,
        }]
    );
    merge_all(vec![&mut t.a, &mut t.c], &gid, &removal)?;
    assert_eq!(leaves(&mut t.b, &gid)?, 4);
    Ok(())
}

fn rename(member: &mut Member, gid: &[u8], name: &str) -> Result<Vec<u8>> {
    let plan = Plan { own_name: Some(Some(name.into())), ..empty() };
    make_commit(member, gid, plan)
}

#[test]
fn a_legacy_peer_reads_the_new_nonempty_name() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (_a2, added) =
        device_of_named(&mut t.a, &gid, Some("First name"))?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let named = rename(&mut t.a, &gid, "Latest name")?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &named)?;
    let seen = t.b.vault.transaction(|conn| {
        #[derive(serde::Deserialize)]
        struct LegacyName {
            version: u16,
            name: String,
        }
        let group = load(conn, &gid)?;
        let roots = leaf_roots(&group)?;
        for member in group.members() {
            if roots.get(&member_id(&member)?) != Some(&t.a.id) {
                continue;
            }
            let Some(bytes) = group
                .public_group()
                .leaf(member.index)
                .and_then(extension::member_bytes)
            else {
                continue;
            };
            let info: LegacyName = serde_json::from_slice(&bytes)?;
            if info.version == 1 && extension::valid_own_name(&info.name) {
                return Ok(Some(info.name));
            }
        }
        Ok(None)
    })?;
    assert_eq!(seen.as_deref(), Some("Latest name"));
    Ok(())
}

#[test]
fn removing_the_name_editing_device_keeps_the_removal() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) =
        device_of_named(&mut t.a, &gid, Some("First name"))?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let named = rename(&mut t.a, &gid, "Latest name")?;
    merge_all(vec![&mut a2, &mut t.b, &mut t.c], &gid, &named)?;
    let cleared = make_commit(
        &mut t.a,
        &gid,
        Plan { own_name: Some(None), ..empty() },
    )?;
    merge_all(vec![&mut a2, &mut t.b, &mut t.c], &gid, &cleared)?;
    let removed = make_commit(
        &mut a2,
        &gid,
        Plan { remove_leaves: vec![t.a.id.clone()], ..empty() },
    )?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &removed)?;
    assert!(t
        .b
        .vault
        .transaction(|conn| own_names(conn, &gid))?
        .is_empty());
    Ok(())
}

/// Alice with the name "anna" on her root leaf and on a2; then a2
/// removes the root leaf. All have merged; returns a2.
fn root_leaf_gone(t: &mut Trio) -> Result<Member> {
    let gid = t.gid.clone();
    let (mut a2, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let named = rename(&mut t.a, &gid, "anna")?;
    merge_all(vec![&mut t.b, &mut t.c, &mut a2], &gid, &named)?;
    let named = rename(&mut a2, &gid, "anna")?;
    merge_all(vec![&mut t.a, &mut t.b, &mut t.c], &gid, &named)?;
    let names = t.b.vault.transaction(|conn| own_names(conn, &gid))?;
    assert_eq!(names, [(t.a.id.clone(), "anna".to_owned())]);
    let plan = Plan { remove_leaves: vec![t.a.id.clone()], ..empty() };
    let removal = make_commit(&mut a2, &gid, plan)?;
    let Opened::Commit(info) = open(&mut t.b, &gid, &removal)? else {
        panic!("expected commit");
    };
    assert_eq!(info.new_state.roles.get(&t.a.id), Some(&Role::Owner));
    assert!(info.removed.is_empty());
    merge_all(vec![&mut t.c], &gid, &removal)?;
    Ok(a2)
}

#[test]
fn a_device_stays_when_its_root_leaf_goes() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let mut a2 = root_leaf_gone(&mut t)?;
    let hello = text(&mut a2, &gid, b"still alice")?;
    let Opened::Text(_, from, _) = open(&mut t.b, &gid, &hello)? else {
        panic!("expected text");
    };
    assert!(from == t.a.id);
    let names = t.b.vault.transaction(|conn| own_names(conn, &gid))?;
    assert_eq!(names, [(t.a.id.clone(), "anna".to_owned())]);
    Ok(())
}

/// The leaf keys of one root.
fn leaves_of(
    conn: &Connection,
    gid: &[u8],
    root: &MemberId,
) -> Result<Vec<MemberId>> {
    Ok(leaf_map(conn, gid)?
        .into_iter()
        .filter(|(_, found)| found == root)
        .map(|(leaf, _)| leaf)
        .collect())
}

#[test]
fn a_record_does_not_seal_to_a_root_whose_leaf_went() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let a2 = root_leaf_gone(&mut t)?;
    let to = t.a.id.clone();
    let sealed =
        t.b.vault
            .transaction(|conn| seal_to_member(conn, &gid, &to, b"token"));
    assert!(sealed.is_err());
    let to = a2.id.clone();
    let sealed =
        t.b.vault
            .transaction(|conn| seal_to_member(conn, &gid, &to, b"token"));
    assert!(sealed.is_ok());
    Ok(())
}

#[test]
fn leaves_of_a_root_are_its_leaf_keys() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (a2, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let root = t.a.id.clone();
    let mut found =
        t.b.vault.transaction(|conn| leaves_of(conn, &gid, &root))?;
    found.sort();
    let mut expected = vec![t.a.id.clone(), a2.id.clone()];
    expected.sort();
    assert_eq!(found, expected);
    let root = t.b.id.clone();
    let found =
        t.b.vault.transaction(|conn| leaves_of(conn, &gid, &root))?;
    assert_eq!(found, vec![t.b.id.clone()]);
    Ok(())
}

#[test]
fn access_goes_to_each_leaf_of_a_person() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let root = t.a.id.clone();
    let leaves =
        t.b.vault.transaction(|conn| leaves_of(conn, &gid, &root))?;
    assert_eq!(leaves.len(), 2);
    for leaf in &leaves {
        let sealed = t.b.vault.transaction(|conn| {
            seal_to_member(conn, &gid, leaf, b"token")
        })?;
        for member in [&mut t.a, &mut a2] {
            let id = member.id.clone();
            let opened = member.vault.transaction(|conn| {
                let signer = load_signer(conn, &id)?;
                Ok(open_from_group(conn, &gid, &signer, &sealed).ok())
            })?;
            assert_eq!(opened.is_some(), id == *leaf);
        }
    }
    Ok(())
}

#[test]
fn a_leave_of_one_device_keeps_the_person() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let id = a2.id.clone();
    let proposal = a2.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        leave(conn, &gid, &signer)
    })?;
    let alice = t.a.id.clone();
    for member in [&mut t.a, &mut t.b, &mut t.c] {
        let Opened::Leaving(who) = open(member, &gid, &proposal)? else {
            panic!("expected leaving");
        };
        assert!(who == alice);
    }
    let id = t.b.id.clone();
    let committed = t.b.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let found = commit_proposals(conn, &gid, &signer)?;
        crate::chat_crypto::merge_pending(conn, &gid)?;
        Ok(found.expect("a commit"))
    })?;
    assert!(committed.leaving.is_empty());
    for member in [&mut t.a, &mut t.c] {
        let Opened::Commit(info) = open(member, &gid, &committed.commit)?
        else {
            panic!("expected commit");
        };
        assert!(info.leaving.is_empty() && info.removed.is_empty());
        assert_eq!(
            info.devices,
            vec![DeviceChange {
                root: alice.clone(),
                added: false,
                own_proposal: true,
            }]
        );
        assert_eq!(info.new_state.roles.get(&alice), Some(&Role::Owner));
    }
    assert_eq!(leaves(&mut t.c, &gid)?, 3);
    let hello = text(&mut t.a, &gid, b"still here")?;
    assert!(matches!(open(&mut t.b, &gid, &hello)?, Opened::Text(..)));
    Ok(())
}

#[test]
fn a_sixth_device_is_refused_by_its_author() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let mut devices = Vec::new();
    let mut packages = Vec::new();
    for _ in 0..4 {
        let (device, package) = new_device(&mut t.a, &gid, false)?;
        devices.push(device);
        packages.push(package);
    }
    let plan = Plan { adds: packages, ..empty() };
    make_commit(&mut t.a, &gid, plan)?;
    assert_eq!(leaves(&mut t.a, &gid)?, 7);
    let (_sixth, package) = new_device(&mut t.a, &gid, false)?;
    let plan = Plan { adds: vec![package], ..empty() };
    let error = make_commit(&mut t.a, &gid, plan).expect_err("err");
    assert!(matches!(
        error.downcast_ref::<RuleBroken>(),
        Some(RuleBroken(RuleError::Devices))
    ));
    Ok(())
}

#[test]
fn an_old_key_package_is_refused_after_the_first_device() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let invite = |t: &mut Trio, id: &MemberId| -> Result<GroupState> {
        let mut next = current(&mut t.a, &gid)?;
        next.roles.insert(id.clone(), Role::Member);
        next.invites[0].uses_left -= 1;
        Ok(next)
    };
    let (_a2, _) = device_of(&mut t.a, &gid)?;
    let (_old_home, old_id, old) = new_package(true)?;
    let next = invite(&mut t, &old_id)?;
    let plan = Plan { adds: vec![old], state: Some(next), ..empty() };
    let error = make_commit(&mut t.a, &gid, plan).expect_err("err");
    assert!(error.downcast_ref::<RuleBroken>().is_none());
    // The same add with a package of a current client works.
    let (_new_home, new_id, new) = new_package(false)?;
    let next = invite(&mut t, &new_id)?;
    let plan = Plan { adds: vec![new], state: Some(next), ..empty() };
    make_commit(&mut t.a, &gid, plan)?;
    Ok(())
}

#[test]
fn a_text_checks_only_the_link_of_its_sender() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) = device_of(&mut t.a, &gid)?;
    merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
    let mut packets = Vec::new();
    for _ in 0..10 {
        packets.push(text(&mut a2, &gid, b"hi")?);
    }
    let before = device::root_checks();
    for packet in &packets {
        let Opened::Text(..) = open(&mut t.b, &gid, packet)? else {
            panic!("expected text");
        };
    }
    assert_eq!(device::root_checks() - before, 10);
    Ok(())
}

fn update_caps(member: &mut Member, gid: &[u8]) -> Result<Vec<u8>> {
    let id = member.id.clone();
    member.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let commit = update_group_capabilities(conn, gid, &signer)?;
        crate::chat_crypto::merge_pending(conn, gid)?;
        Ok(commit)
    })
}

fn ready(member: &mut Member, gid: &[u8]) -> Result<bool> {
    member
        .vault
        .transaction(|conn| crate::chat_crypto::leaves_ready(conn, gid))
}

#[test]
fn a_capabilities_update_of_the_own_leaf_is_accepted() -> Result<()> {
    crate::chat_crypto::make_old_leaves(true);
    let made = trio();
    crate::chat_crypto::make_old_leaves(false);
    let mut t = made?;
    let gid = t.gid.clone();
    assert!(!ready(&mut t.a, &gid)?);
    // A plain member has no right to change the group, but it may
    // update the capabilities of its own leaf.
    let commit = update_caps(&mut t.b, &gid)?;
    assert!(matches!(open(&mut t.a, &gid, &commit)?, Opened::Commit(_)));
    assert!(matches!(open(&mut t.c, &gid, &commit)?, Opened::Commit(_)));
    let commit = update_caps(&mut t.c, &gid)?;
    open(&mut t.a, &gid, &commit)?;
    open(&mut t.b, &gid, &commit)?;
    assert!(!ready(&mut t.a, &gid)?);
    let commit = update_caps(&mut t.a, &gid)?;
    open(&mut t.b, &gid, &commit)?;
    open(&mut t.c, &gid, &commit)?;
    for member in [&mut t.a, &mut t.b, &mut t.c] {
        assert!(ready(member, &gid)?);
    }
    assert_eq!(current(&mut t.b, &gid)?, current(&mut t.a, &gid)?);
    let packet = text(&mut t.c, &gid, b"after the update")?;
    assert!(matches!(open(&mut t.a, &gid, &packet)?, Opened::Text(..)));
    Ok(())
}

fn leave_all_of(member: &mut Member, gid: &[u8]) -> Result<Vec<Vec<u8>>> {
    let id = member.id.clone();
    member.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        leave_all(conn, gid, &signer)
    })
}

fn commit_waiting(member: &mut Member, gid: &[u8]) -> Result<Committed> {
    let id = member.id.clone();
    member.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let found = commit_proposals(conn, gid, &signer)?;
        crate::chat_crypto::merge_pending(conn, gid)?;
        Ok(found.expect("a commit"))
    })
}

#[test]
fn a_remove_from_a_sibling_leaf_counts_as_own() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut c2, added) = device_of(&mut t.c, &gid)?;
    merge_all(vec![&mut t.a, &mut t.b], &gid, &added)?;
    // The leaf c2 proposes the removal of both leaves of carol.
    let proposals = leave_all_of(&mut c2, &gid)?;
    let carol = t.c.id.clone();
    assert_eq!(proposals.len(), 2);
    for proposal in &proposals {
        for member in [&mut t.a, &mut t.b, &mut t.c] {
            let Opened::Leaving(who) = open(member, &gid, proposal)?
            else {
                panic!("expected leaving");
            };
            assert!(who == carol);
        }
    }
    let committed = commit_waiting(&mut t.b, &gid)?;
    assert_eq!(committed.leaving, vec![t.c.id.clone()]);
    let Opened::Commit(info) = open(&mut t.a, &gid, &committed.commit)?
    else {
        panic!("expected commit");
    };
    assert_eq!(info.leaving, vec![t.c.id.clone()]);
    assert!(info.removed.is_empty() && info.devices.is_empty());
    assert!(!info.new_state.roles.contains_key(&t.c.id));
    assert_eq!(leaves(&mut t.a, &gid)?, 2);
    Ok(())
}

#[test]
fn a_duplicate_remove_of_one_leaf_is_committed_once() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut c2, added) = device_of(&mut t.c, &gid)?;
    merge_all(vec![&mut t.a, &mut t.b], &gid, &added)?;
    let mut proposals = leave_all_of(&mut c2, &gid)?;
    // The second device also proposes its own leave.
    let id = c2.id.clone();
    proposals.push(c2.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        leave(conn, &gid, &signer)
    })?);
    for proposal in &proposals {
        for member in [&mut t.a, &mut t.b] {
            open(member, &gid, proposal)?;
        }
    }
    let committed = commit_waiting(&mut t.b, &gid)?;
    let Opened::Commit(info) = open(&mut t.a, &gid, &committed.commit)?
    else {
        panic!("expected commit");
    };
    assert_eq!(info.leaving, vec![t.c.id.clone()]);
    assert_eq!(leaves(&mut t.a, &gid)?, 2);
    Ok(())
}

#[test]
fn a_remove_from_a_foreign_leaf_needs_rights() -> Result<()> {
    let mut t = trio()?;
    let gid = t.gid.clone();
    let target = t.c.id.clone();
    let id = t.b.id.clone();
    // Bob proposes the removal of the leaf of carol.
    let proposal = t.b.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let provider = Provider::new(conn);
        let mut group = load(conn, &gid)?;
        let index = group
            .members()
            .find(|member| {
                member_id(member).is_ok_and(|found| found == target)
            })
            .expect("carol")
            .index;
        let (message, _) =
            group.propose_remove_member(&provider, &signer, index)?;
        Ok(message.to_bytes()?)
    })?;
    assert!(open(&mut t.a, &gid, &proposal).is_err());
    assert!(open(&mut t.c, &gid, &proposal).is_err());
    Ok(())
}
