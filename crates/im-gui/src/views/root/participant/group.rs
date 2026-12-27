//! Native group Info; existing group operations keep their guards.

use super::NativeParticipant;
use crate::model::chat_menu::{
    group_invite_block, group_title_block, phone_leave_block,
};
use crate::model::members::{member_rows, role_label, MemberRow};
use im_app::{
    action::Action,
    state::{AppState, Panel},
    view::ViewId,
};
use im_core::{
    client::Setup,
    group::{GroupKind, MemberId, Rights, Role},
};
use serde_json::{json, Value};
use std::cell::RefCell;

const PAGE: usize = 25;

pub(super) struct GroupInfo {
    pages: [usize; 3],
    rights_at: Option<u64>,
    members: RefCell<Option<(u64, Vec<MemberRow>)>>,
}

fn row(
    code: u32,
    title: &str,
    detail: &str,
    payload: &str,
    reason: Option<&str>,
) -> Value {
    json!({"code": code, "title": title, "detail": detail,
        "payload": payload, "reason": reason})
}

fn section(title: &str, rows: Vec<Value>) -> Value {
    json!({"title": title, "rows": rows})
}

fn start(page: usize, count: usize) -> usize {
    page.min(count.saturating_sub(1) / PAGE) * PAGE
}

fn paged(
    kind: usize,
    at: usize,
    count: usize,
    mut rows: Vec<Value>,
) -> Vec<Value> {
    let mut navigation = Vec::new();
    if at > 0 {
        navigation.push(row(
            67,
            "Previous page",
            "",
            &format!("{kind}:{}", at / PAGE - 1),
            None,
        ));
    }
    if at + PAGE < count {
        navigation.push(row(
            67,
            "Next page",
            "",
            &format!("{kind}:{}", at / PAGE + 1),
            None,
        ));
    }
    if rows.is_empty() {
        rows.push(row(0, "None", "", "", None));
    }
    let mut result = vec![section("", rows)];
    if !navigation.is_empty() {
        result.push(section(
            &format!("Page {} of {}", at / PAGE + 1, count.div_ceil(PAGE)),
            navigation,
        ));
    }
    result
}

impl NativeParticipant {
    pub(super) fn new_group(
        state: &AppState,
        view: ViewId,
        keyboard: bool,
    ) -> Option<Self> {
        let chat = state.active_chat_of(view)?;
        if !matches!(state.phase, im_app::state::Phase::Open)
            || chat.kind != GroupKind::Group
            || chat.saved
        {
            return None;
        }
        Some(Self {
            token: crate::mobile::native_menu_token(),
            chat: chat.id.clone(),
            member: None,
            view,
            keyboard,
            verification: None,
            creation: None,
            invitation: None,
            group: Some(GroupInfo {
                pages: [0; 3],
                rights_at: None,
                members: RefCell::new(None),
            }),
        })
    }

    pub(super) fn group_snapshot(
        &self,
        state: &AppState,
    ) -> Option<Value> {
        let chat = self.bound_chat(state)?;
        let group = self.group.as_ref()?;
        let gen = state.generation();
        let busy = state
            .action_pending()
            .then_some("Wait for the current operation to finish");
        let ready = (chat.setup != Setup::Ready)
            .then_some("The group is not ready");
        let owner = chat.role == Some(Role::Owner);
        let title_reason =
            owner.then(|| group_title_block(chat).or(busy)).flatten();
        let mut details = vec![
            row(
                if owner { 50 } else { 0 },
                "Group name",
                &im_app::text::clean_text(&chat.title),
                "",
                title_reason,
            ),
            row(
                51,
                "My name in this group",
                &im_app::text::clean_text(
                    chat.own_name.as_deref().unwrap_or(""),
                ),
                "",
                ready.or(busy),
            ),
        ];
        if chat.role != Some(Role::Owner) {
            details.push(row(
                54,
                "Chat name on this device",
                &im_app::text::clean_text(&chat.label),
                "",
                busy,
            ));
        }
        details.push(row(
            56,
            "Members",
            &chat.members.len().to_string(),
            "",
            None,
        ));
        let count = format!(
            "{} members · {}",
            chat.members.len(),
            chat.role.map(role_label).unwrap_or("member")
        );
        let line = im_app::recovery::return_line(chat);
        let detail = match &line {
            Some(line) => format!("{line}\n{count}"),
            None => count,
        };
        let mut sections = vec![
            section(
                "",
                vec![json!({
                    "code": 0,
                    "title": im_app::text::clean_text(&chat.label),
                    "detail": detail,
                    "header": true,
                })],
            ),
            section("", details),
        ];
        if chat.rights.has(Rights::INVITE) {
            let blocked = group_invite_block(chat).or(busy);
            sections.push(section(
                "Invitations",
                vec![
                    row(
                        52,
                        "Invite one person",
                        "One-time code",
                        "",
                        blocked,
                    ),
                    row(
                        53,
                        "Create group link",
                        "Each join needs approval",
                        "",
                        blocked,
                    ),
                    row(
                        57,
                        "Active invitations",
                        &chat.invites.len().to_string(),
                        "",
                        None,
                    ),
                ],
            ));
        }
        if im_app::state::approver(chat) {
            sections.push(section(
                "",
                vec![row(
                    58,
                    "Join requests",
                    &chat.requests.len().to_string(),
                    "",
                    None,
                )],
            ));
        }
        let mut rights = Vec::new();
        if chat.role == Some(Role::Owner) {
            sections.push(section(
                "",
                vec![row(
                    59,
                    "Admin rights",
                    "Permissions of the admin role",
                    "",
                    None,
                )],
            ));
            for (bit, name) in crate::views::group_info::ADMIN_RIGHTS {
                let mut item = row(
                    80,
                    name,
                    "",
                    &format!("{gen}:{bit}"),
                    ready.or(busy).or_else(|| {
                        (group.rights_at == Some(gen))
                            .then_some("Wait for the next update")
                    }),
                );
                item["on"] = json!(chat.admin_rights.has(bit));
                rights.push(item);
            }
        }
        if let Some(gateway) =
            im_app::text::chat_gateway(&state.snapshot, chat)
        {
            let (address, invitations) =
                crate::views::info::phone_server_details(gateway);
            sections.push(section(
                "",
                vec![row(
                    0,
                    "Server of this chat",
                    &format!("{address}\n{invitations}"),
                    "",
                    None,
                )],
            ));
        }
        let leave = if chat.restored {
            "Delete from this device"
        } else {
            "Leave group"
        };
        let leave_reason =
            phone_leave_block(chat).or(busy).or_else(|| {
                state
                    .leave_pending(&chat.id)
                    .then_some("Leaving the group")
            });
        sections
            .push(section("", vec![row(55, leave, "", "", leave_reason)]));
        let mut cache = group.members.borrow_mut();
        if cache.as_ref().is_none_or(|(at, _)| *at != gen) {
            *cache = Some((gen, member_rows(chat)));
        }
        let members = &cache.as_ref()?.1;
        let at = start(group.pages[0], members.len());
        let member_page = members
            .iter()
            .skip(at)
            .take(PAGE)
            .map(|m| {
                let detail = format!(
                    "{}{}{}",
                    role_label(m.role),
                    if m.own { " · you" } else { "" },
                    if m.verified { " · verified" } else { "" }
                );
                row(
                    if m.own { 0 } else { 64 },
                    &m.title,
                    &detail,
                    &serde_json::to_string(&m.id).unwrap(),
                    None,
                )
            })
            .collect();
        let members = paged(0, at, members.len(), member_page);
        let at = start(group.pages[1], chat.invites.len());
        let invites = if chat.rights.has(Rights::INVITE) {
            chat.invites
                .iter()
                .enumerate()
                .skip(at)
                .take(PAGE)
                .map(|(i, invite)| {
                    let title = match invite.kind {
                        im_core::group::InviteKind::Once => {
                            "One-time code"
                        }
                        im_core::group::InviteKind::Link => "Group link",
                    };
                    let detail = format!(
                        "{} uses left, until {}{}",
                        invite.uses_left,
                        im_app::time::day(invite.expires_at),
                        if invite.approval { ", approval" } else { "" }
                    );
                    row(
                        70,
                        title,
                        &detail,
                        &format!("{gen}:{i}"),
                        ready.or(busy),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let invites = paged(1, at, chat.invites.len(), invites);
        let at = start(group.pages[2], chat.requests.len());
        let requests = if im_app::state::approver(chat) {
            chat.requests
                .iter()
                .enumerate()
                .skip(at)
                .take(PAGE)
                .map(|(i, request)| {
                    let code =
                        im_app::text::request_symbols(&request.code);
                    let note = im_app::text::clean_text(
                        request.note.as_deref().unwrap_or(""),
                    );
                    row(
                        71,
                        &im_app::text::clean_text(&request.name),
                        &format!("{note}\nCode: {code}"),
                        &format!("{gen}:{i}"),
                        ready.or(busy),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let requests = paged(2, at, chat.requests.len(), requests);
        let invitation = match &state.view_in(self.view).panel {
            Panel::Invitation(code) => Some(code.as_str()),
            _ => None,
        };
        let data = json!({"return_line": line,
            "sections": sections, "members": members,
            "invites": invites, "requests": requests,
            "rights": [section("Admin rights", rights)],
            "title": chat.title, "own_name": chat.own_name,
            "local_name": chat.label,
            "link_uses": im_app::commands::LINK_USES,
            "link_days": im_app::commands::LINK_DAYS,
            "invitation": invitation, "busy": state.action_pending(),
            "notice": crate::views::composer::error_notice(state,
                self.view),
            "leave_title": if chat.restored { "Delete the old messages?" }
                else { "Leave group?" },
            "leave_action": if chat.restored { "Delete" }
                else { "Leave" },
            "leave_message": if chat.restored {
                im_app::state::restored_goes(chat).to_owned()
            } else {
                format!("You stop getting the messages of this group. To \
                    come back, you need a new invitation.{}",
                    im_app::onboard::all_devices_note(
                        &state.snapshot.devices))
            },
        });
        let mut result = self
            .member
            .as_ref()
            .and_then(|_| self.member_snapshot(state))
            .unwrap_or_else(|| json!({}));
        result["member_missing"] =
            json!(self.member.is_some() && self.found(state).is_none());
        result["member_selected"] = json!(self.member.is_some());
        result["group_info"] = data;
        Some(result)
    }

    pub(super) fn group_command(
        &mut self,
        code: u32,
        text: &str,
        state: &AppState,
    ) -> Option<Action> {
        let chat = self.bound_chat(state)?;
        let group = self.group.as_mut()?;
        let mutating = matches!(code, 50..=55 | 70..=72 | 80);
        let needs_ready = code != 55 && chat.setup != Setup::Ready;
        if mutating && (needs_ready || state.action_pending()) {
            return None;
        }
        Some(match code {
            50 if chat.role == Some(Role::Owner)
                && group_title_block(chat).is_none()
                && im_core::group::valid_title(text.trim()) =>
            {
                Action::Title(text.trim().into())
            }
            51 if text.trim().is_empty()
                || im_core::group::extension::valid_own_name(
                    text.trim(),
                ) =>
            {
                Action::SetName(
                    (!text.trim().is_empty())
                        .then(|| text.trim().to_owned()),
                )
            }
            52 if group_invite_block(chat).is_none() => Action::Invite,
            53 if group_invite_block(chat).is_none() => {
                let mut fields = text.split_whitespace();
                let uses = fields.next()?.parse::<u32>().ok()?;
                let days = fields.next()?.parse::<u32>().ok()?;
                if fields.next().is_some()
                    || !(1..=im_app::commands::MAX_LINK_USES)
                        .contains(&uses)
                    || !(1..=im_app::commands::MAX_LINK_DAYS)
                        .contains(&days)
                {
                    return None;
                }
                Action::Link { uses, days }
            }
            54 => Action::Rename(text.trim().into()),
            55 if phone_leave_block(chat).is_none()
                && !state.leave_pending(&chat.id) =>
            {
                Action::Leave { confirmed: true }
            }
            64 => {
                let id: MemberId = serde_json::from_str(text).ok()?;
                chat.members.iter().find(|m| m.id == id && !m.own)?;
                self.member = Some(id);
                self.verification = None;
                Action::ClosePanel
            }
            65 => {
                self.member = None;
                self.verification = None;
                Action::ClosePanel
            }
            66 => Action::ClosePanel,
            67 => {
                let (kind, page) = text.split_once(':')?;
                let kind = kind.parse::<usize>().ok()?;
                let page = page.parse::<usize>().ok()?;
                let count = match kind {
                    0 => chat.members.len(),
                    1 => chat.invites.len(),
                    2 => chat.requests.len(),
                    _ => return None,
                };
                if page > count.saturating_sub(1) / PAGE {
                    return None;
                }
                group.pages[kind] = page;
                Action::ClosePanel
            }
            70..=72 => {
                if !chat.rights.has(Rights::INVITE) {
                    return None;
                }
                let (gen, index) = text.split_once(':')?;
                if gen.parse::<u64>().ok()? != state.generation() {
                    return None;
                }
                let i = index.parse::<usize>().ok()?;
                match code {
                    70 if i < chat.invites.len() => Action::Revoke(i + 1),
                    71 if im_app::state::approver(chat)
                        && i < chat.requests.len() =>
                    {
                        Action::Approve(i + 1)
                    }
                    72 if im_app::state::approver(chat)
                        && i < chat.requests.len() =>
                    {
                        Action::Reject(i + 1)
                    }
                    _ => return None,
                }
            }
            80 if chat.role == Some(Role::Owner)
                && chat.rights.has(Rights::GRANT) =>
            {
                let mut fields = text.split(':');
                let gen = fields.next()?.parse::<u64>().ok()?;
                let bit = fields.next()?.parse::<u8>().ok()?;
                let on = match fields.next()? {
                    "0" => false,
                    "1" => true,
                    _ => return None,
                };
                if fields.next().is_some()
                    || gen != state.generation()
                    || group.rights_at == Some(gen)
                    || !crate::views::group_info::ADMIN_RIGHTS
                        .iter()
                        .any(|(right, _)| *right == bit)
                {
                    return None;
                }
                group.rights_at = Some(gen);
                Action::Rights(vec![(on, bit)])
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{group, member, request, state};
    use im_core::{client::InviteView, group::InviteKind};

    fn fixture() -> (AppState, NativeParticipant) {
        let mut chat = group("g", "Team", Rights::ALL);
        chat.role = Some(Role::Owner);
        chat.title = "Team".into();
        let mut own = member(1, "Me");
        own.own = true;
        chat.members = vec![own, member(2, "Amy")];
        chat.invites.push(InviteView {
            kind: InviteKind::Once,
            uses_left: 1,
            expires_at: 100,
            approval: false,
        });
        chat.requests.push(request("Guest"));
        let mut state = state(vec![chat]);
        state.dispatch(Action::SelectChat("g".into()));
        let target =
            NativeParticipant::new_group(&state, ViewId::MAIN, false)
                .unwrap();
        (state, target)
    }

    #[test]
    fn the_ios_pages_have_the_name_limit_of_the_core() {
        let native = |file: &str| {
            let dir = env!("CARGO_MANIFEST_DIR");
            std::fs::read_to_string(format!(
                "{dir}/../../apps/ios/native/{file}"
            ))
            .unwrap()
        };
        let limit = im_core::group::extension::MAX_OWN_NAME;
        assert!(native("LimitedField.h")
            .contains(&format!("ImOwnNameBytes = {limit};")));
        // the field and the check at Save use the same limit
        let page = native("GroupInfo.m");
        assert_eq!(page.matches("ImOwnNameBytes").count(), 2);
        assert!(!page.contains("> 32"));
        assert!(native("Participant.m").contains("ImOwnNameBytes"));
    }

    #[test]
    fn group_info_non_owner_has_read_only_title_without_permission_reason()
    {
        let (mut state, mut target) = fixture();
        state.snapshot.chats[0].role = Some(Role::Member);
        state.snapshot.chats[0].rights = Rights(0);
        let data = target.snapshot(&state).unwrap();
        let rows: Vec<_> = data["group_info"]["sections"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|section| section["rows"].as_array().unwrap())
            .collect();
        assert!(!rows.iter().any(|row| row["code"] == 50));
        let title =
            rows.iter().find(|row| row["title"] == "Group name").unwrap();
        assert_eq!(title["code"], 0);
        assert!(title["reason"].is_null());
        assert!(!rows.iter().any(|row| [52, 53, 57, 59]
            .iter()
            .any(|code| row["code"] == *code)));
        assert!(target.command(50, "Other name", &state).is_none());
        assert!(target.command(52, "", &state).is_none());
        state.snapshot.chats[0].role = Some(Role::Admin);
        state.snapshot.chats[0].rights = Rights(Rights::INVITE);
        let data = target.snapshot(&state).unwrap();
        assert!(data["group_info"]["sections"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|section| section["rows"].as_array().unwrap())
            .any(|row| row["code"] == 52));
    }

    #[test]
    fn group_info_removed_member_can_leave_and_waits_for_completion() {
        let (mut state, mut target) = fixture();
        let chat = &mut state.snapshot.chats[0];
        chat.setup = Setup::Expired;
        chat.role = None;
        chat.rights = Rights(0);
        chat.members.retain(|member| !member.own);
        let data = target.snapshot(&state).unwrap();
        let leave = data["group_info"]["sections"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|section| section["rows"].as_array().unwrap())
            .find(|row| row["code"] == 55)
            .unwrap();
        assert!(leave["reason"].is_null());
        let action = target.command(55, "", &state).unwrap();
        assert!(matches!(action, Action::Leave { confirmed: true }));
        let commands = state.dispatch(action);
        assert!(matches!(commands.as_slice(),
            [im_app::worker::Command::Leave(id)] if id == "g"));
        assert!(target.command(55, "", &state).is_none());
    }

    #[test]
    fn group_info_closed_chat_still_blocks_member_changes() {
        let (mut state, mut target) = fixture();
        state.snapshot.chats[0].setup = Setup::Expired;
        state.snapshot.chats[0].role = None;
        for (code, text) in [(51, "Name"), (52, ""), (53, "2 7")] {
            assert!(target.command(code, text, &state).is_none());
        }
    }

    #[test]
    fn group_info_preserves_forms_and_owner_leave_guard() {
        let (mut state, mut target) = fixture();
        assert!(matches!(target.command(50, " New Team ", &state),
            Some(Action::Title(text)) if text == "New Team"));
        assert!(target.command(50, " ", &state).is_none());
        assert!(matches!(
            target.command(51, "", &state),
            Some(Action::SetName(None))
        ));
        assert!(target.command(55, "", &state).is_none());
        state.snapshot.chats[0].role = Some(Role::Admin);
        assert!(target.command(50, "New", &state).is_none());
        assert!(matches!(
            target.command(55, "", &state),
            Some(Action::Leave { confirmed: true })
        ));
        assert!(target.command(40, "", &state).is_none());
        assert!(target.command(100, "", &state).is_none());
    }

    #[test]
    fn group_info_rechecks_invites_links_and_pending_writes() {
        let (mut state, mut target) = fixture();
        assert!(matches!(
            target.command(52, "", &state),
            Some(Action::Invite)
        ));
        assert!(matches!(
            target.command(53, "50 7", &state),
            Some(Action::Link { uses: 50, days: 7 })
        ));
        for invalid in ["0 7", "1001 7", "2 31", "2 7 extra"] {
            assert!(target.command(53, invalid, &state).is_none());
        }
        state.snapshot.chats[0].can_create = false;
        assert!(target.command(52, "", &state).is_none());
        state.snapshot.chats[0].can_create = true;
        state.dispatch(Action::Title("Queued".into()));
        assert!(target.command(52, "", &state).is_none());
    }

    #[test]
    fn group_info_numbered_rows_bind_the_painted_generation() {
        let (mut state, mut target) = fixture();
        let payload = format!("{}:0", state.generation());
        assert!(matches!(
            target.command(70, &payload, &state),
            Some(Action::Revoke(1))
        ));
        assert!(matches!(
            target.command(71, &payload, &state),
            Some(Action::Approve(1))
        ));
        let snapshot = state.snapshot.clone();
        state.apply(im_app::worker::Event::Update(snapshot, true));
        assert!(target.command(70, &payload, &state).is_none());
        let payload = format!("{}:0", state.generation());
        state.snapshot.chats[0].rights = Rights(0);
        assert!(target.command(71, &payload, &state).is_none());
    }

    #[test]
    fn group_info_member_child_returns_to_its_group() {
        let (mut state, mut target) = fixture();
        let id = state.snapshot.chats[0].members[1].id.clone();
        let payload = serde_json::to_string(&id).unwrap();
        assert!(target.command(64, &payload, &state).is_some());
        assert_eq!(target.member, Some(id));
        let data = target.snapshot(&state).unwrap();
        assert_eq!(data["name"], "Amy");
        assert!(data["group_info"].is_object());
        state.snapshot.chats[0].members.pop();
        assert_eq!(
            target.snapshot(&state).unwrap()["member_missing"],
            true
        );
        assert!(target.command(65, "", &state).is_some());
        assert!(target.member.is_none());
        assert!(target.snapshot(&state).is_some());
        let own =
            serde_json::to_string(&state.snapshot.chats[0].members[0].id)
                .unwrap();
        assert!(target.command(64, &own, &state).is_none());
    }

    #[test]
    fn group_info_pages_and_rights_are_bounded() {
        let (mut state, mut target) = fixture();
        state.snapshot.chats[0]
            .members
            .extend((3..=30).map(|n| member(n, &format!("Member {n}"))));
        let json = target.snapshot(&state).unwrap();
        assert_eq!(
            json["group_info"]["members"][0]["rows"]
                .as_array()
                .unwrap()
                .len(),
            PAGE
        );
        assert!(target.command(67, "0:1", &state).is_some());
        assert!(target.command(67, "0:2", &state).is_none());
        let json = target.snapshot(&state).unwrap();
        assert_eq!(
            json["group_info"]["members"][0]["rows"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        let payload = format!("{}:{}:1", state.generation(), Rights::SEND);
        assert!(matches!(
            target.command(80, &payload, &state),
            Some(Action::Rights(_))
        ));
        assert!(target.command(80, &payload, &state).is_none());
        state.snapshot.chats[0].kind = GroupKind::Direct;
        assert!(target.snapshot(&state).is_none());
    }
}
