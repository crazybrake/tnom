//! The rows of the chat list.
use im_app::state::AppState;
use im_app::text::clean_text;
use im_core::client::{ChatId, ChatView, Verification};
use im_core::group::GroupKind;
use std::cmp::Reverse;

const PREVIEW_CHARS: usize = 80;
pub const DELETED: &str = "Message deleted";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowMark {
    None,
    Unverified,
    KeyChanged,
    New,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRow {
    pub id: ChatId,
    pub saved: bool,
    pub server: String,
    pub server_title: String,
    pub title: String,
    pub preview: String,
    pub unread: usize,
    pub mark: RowMark,
    pub group: bool,
}

/// Saved messages first, then newer messages. Keep equal dates stable.
pub fn ordered_chats(state: &AppState) -> Vec<&ChatView> {
    let mut chats: Vec<_> = state.snapshot.chats.iter().collect();
    chats.sort_by_cached_key(|chat| {
        (
            !chat.saved,
            Reverse(
                chat.messages
                    .iter()
                    .filter(|message| message.event.is_none())
                    .map(|message| message.timestamp)
                    .max(),
            ),
        )
    });
    chats
}

/// The rows in recency order. The filter ignores case.
pub fn chat_rows(state: &AppState, filter: &str) -> Vec<ChatRow> {
    let filter = filter.trim().to_lowercase();
    ordered_chats(state)
        .into_iter()
        .filter(|chat| chat.label.to_lowercase().contains(&filter))
        .map(|chat| ChatRow {
            id: chat.id.clone(),
            saved: chat.saved,
            server: chat.gateway.clone(),
            server_title: server_title(state, chat),
            title: clean_text(&chat.label),
            preview: preview(chat),
            unread: state.shown_unread(chat),
            mark: mark(state, chat),
            group: chat.kind == GroupKind::Group,
        })
        .collect()
}

/// Owners use the shared title; other members keep their local label.
pub fn phone_chat_name(chat: &ChatView) -> String {
    clean_text(
        if chat.kind == GroupKind::Group
            && chat.role == Some(im_core::group::Role::Owner)
        {
            &chat.title
        } else {
            &chat.label
        },
    )
}

fn server_title(state: &AppState, chat: &ChatView) -> String {
    let gateway = im_app::text::chat_gateway(&state.snapshot, chat);
    clean_text(gateway.map_or(chat.gateway.as_str(), |server| {
        server.alias.as_deref().unwrap_or(&server.name)
    }))
}

pub fn phone_chat_rows(state: &AppState, filter: &str) -> Vec<ChatRow> {
    let mut chats = ordered_chats(state);
    // Keep server sections stable as messages arrive. Recency and saved
    // priority remain unchanged inside each server.
    chats.sort_by_cached_key(|chat| {
        (
            state
                .snapshot
                .gateways
                .iter()
                .position(|server| server.name == chat.gateway)
                .unwrap_or(usize::MAX),
            chat.gateway.clone(),
        )
    });
    let filter = filter.trim().to_lowercase();
    chats
        .into_iter()
        .filter_map(|chat| {
            let title = phone_chat_name(chat);
            title.to_lowercase().contains(&filter).then(|| ChatRow {
                id: chat.id.clone(),
                saved: chat.saved,
                server: chat.gateway.clone(),
                server_title: server_title(state, chat),
                title,
                preview: preview(chat),
                unread: state.shown_unread(chat),
                mark: mark(state, chat),
                group: chat.kind == GroupKind::Group,
            })
        })
        .collect()
}

fn preview(chat: &ChatView) -> String {
    let requests = chat
        .asks
        .iter()
        .filter(|ask| !ask.offer && !ask.mine && ask.end.is_none())
        .count();
    if requests > 0 {
        let plural = if requests == 1 { "" } else { "s" };
        return format!("{requests} access request{plural}");
    }
    let Some(last) = chat.messages.last() else {
        return im_app::recovery::return_line(chat).unwrap_or_default();
    };
    if last.deleted {
        return DELETED.to_owned();
    }
    let text = last.event.as_ref().unwrap_or(&last.text);
    let line = text.lines().next().unwrap_or("");
    clean_text(line).chars().take(PREVIEW_CHARS).collect()
}

// A changed key is the most important mark; a group has no single
// verification, so only a direct chat shows "not verified".
fn mark(state: &AppState, chat: &ChatView) -> RowMark {
    if chat.verification == Verification::KeyChanged {
        RowMark::KeyChanged
    } else if state.is_new(&chat.id) {
        RowMark::New
    } else if chat.kind == GroupKind::Direct
        && !chat.saved
        && chat.verification == Verification::Unverified
    {
        RowMark::Unverified
    } else {
        RowMark::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_sections_keep_servers_separate_and_recency_inside() {
        use crate::model::fixtures::{chat, gateway, message, state};
        let mut first = chat("a", "First");
        first.gateway = "alpha".into();
        first.messages = vec![message("a1", "Old", false)];
        first.messages[0].timestamp = 1;
        let mut second = chat("b", "Second");
        second.gateway = "beta".into();
        second.messages = vec![message("b1", "New", false)];
        second.messages[0].timestamp = 10;
        let mut third = chat("c", "Third");
        third.gateway = "alpha".into();
        third.messages = vec![message("c1", "Recent", false)];
        third.messages[0].timestamp = 5;
        let mut notes = chat("s", "Saved messages");
        notes.gateway = "beta".into();
        notes.saved = true;
        let mut state = state(vec![first, second, third, notes]);
        state.snapshot.gateways =
            vec![gateway(1, "alpha"), gateway(2, "beta")];
        state.snapshot.gateways[0].alias = Some("Work".into());
        state.snapshot.gateways[1].alias = Some("Work".into());
        let rows = phone_chat_rows(&state, "");
        let ids: Vec<_> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["c", "a", "s", "b"]);
        assert_eq!(rows[0].server_title, "Work");
        assert_ne!(rows[0].server, rows[2].server);
        let filtered = phone_chat_rows(&state, "second");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].server, "beta");
        let desktop = chat_rows(&state, "");
        assert_eq!(desktop[0].id, "s");
        assert_eq!(desktop[1].id, "b");
    }

    #[test]
    fn the_saved_chat_has_no_unverified_mark() {
        let mut notes =
            crate::model::fixtures::chat("s", "Saved messages");
        notes.saved = true;
        notes.verification = Verification::Unverified;
        let state = crate::model::fixtures::state(vec![notes.clone()]);
        assert_eq!(mark(&state, &notes), RowMark::None);
    }
    use crate::model::fixtures::{chat, message, state};
    use im_core::client::Verification;

    #[test]
    fn saved_messages_stays_first_when_empty_or_older() {
        for empty in [true, false] {
            let mut notes = chat("s", "Saved messages");
            notes.saved = true;
            if !empty {
                notes.messages = vec![message("old", "Notes", true)];
                notes.messages[0].timestamp = 1;
            }
            let mut newer = chat("n", "Newer");
            newer.messages = vec![message("new", "Recent", false)];
            newer.messages[0].timestamp = 20;
            let state = state(vec![notes, newer]);
            assert_eq!(chat_rows(&state, "")[0].id, "s");
            assert_eq!(phone_chat_rows(&state, "")[0].id, "s");
        }
    }

    #[test]
    fn pending_access_requests_stay_visible_until_answered() {
        use im_core::client::{AskEnd, AskView};
        use im_core::group::MemberId;
        use im_wire::Fixed;

        let mut alpha = chat("a", "Alpha");
        alpha.asks.push(AskView {
            id: Fixed([1; 32]),
            from: MemberId(Fixed([2; 32])),
            to: MemberId(Fixed([3; 32])),
            from_name: "User".into(),
            to_name: "Me".into(),
            pin: None,
            end: None,
            mine: false,
            offer: false,
            made_at: 1,
        });
        alpha.messages = vec![message("m", "Latest message", false)];
        alpha.unread = 0;
        let mut state = state(vec![alpha]);
        assert_eq!(
            phone_chat_rows(&state, "")[0].preview,
            "1 access request"
        );
        assert_eq!(chat_rows(&state, "")[0].preview, "1 access request");
        state.snapshot.chats[0].asks[0].end = Some(AskEnd::Granted);
        assert_eq!(
            phone_chat_rows(&state, "")[0].preview,
            "Latest message"
        );
    }

    #[test]
    fn rows_filter_without_case() {
        let state = state(vec![chat("a", "Alpha"), chat("b", "Bob")]);
        let rows = chat_rows(&state, "aLP");
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["a"]);
        assert_eq!(chat_rows(&state, "").len(), 2);
    }

    #[test]
    fn newest_message_wins_and_empty_chats_follow_at_the_end() {
        let empty = chat("empty", "Empty");
        let mut old = chat("old", "Old");
        let mut first = message("m1", "old", false);
        first.timestamp = 10;
        let mut event = message("e", "", false);
        event.timestamp = 100;
        event.event = Some("A member joined".into());
        old.messages = vec![first.clone(), event];

        let mut latest = chat("latest", "Latest");
        let mut recent = message("m2", "new", false);
        recent.timestamp = 20;
        latest.messages = vec![recent, first.clone()];
        let mut same = chat("same", "Same time");
        same.messages = vec![first];

        let state = state(vec![empty, old, latest, same]);
        let ids: Vec<_> =
            chat_rows(&state, "").into_iter().map(|row| row.id).collect();
        assert_eq!(ids, ["latest", "old", "same", "empty"]);
    }

    #[test]
    fn a_deleted_last_message_has_a_fixed_preview() {
        let mut alpha = chat("a", "Alpha");
        let mut gone = message("m2", "", true);
        gone.deleted = true;
        alpha.messages = vec![message("m1", "hello", false), gone];
        let rows = chat_rows(&state(vec![alpha]), "");
        assert_eq!(rows[0].preview, "Message deleted");
    }

    #[test]
    fn the_preview_is_the_first_line_and_80_characters_at_most() {
        let mut alpha = chat("a", "Alpha");
        let long = "й".repeat(100);
        alpha.messages =
            vec![message("m1", &format!("{long}\nsecond"), false)];
        let rows = chat_rows(&state(vec![alpha]), "");
        assert_eq!(rows[0].preview.chars().count(), 80);
        assert!(!rows[0].preview.contains('\n'));
        let mut bob = chat("b", "Bob");
        bob.messages = vec![message("m1", "one\ntwo", false)];
        assert_eq!(chat_rows(&state(vec![bob]), "")[0].preview, "one");
    }

    #[test]
    fn an_event_is_the_preview() {
        let mut team = chat("a", "Team");
        let mut line = message("e", "", false);
        line.event = Some("Ann joined".into());
        team.messages = vec![message("m1", "hello", false), line];
        assert_eq!(
            chat_rows(&state(vec![team]), "")[0].preview,
            "Ann joined"
        );
    }

    #[test]
    fn a_key_change_marks_the_row() {
        let mut alpha = chat("a", "Alpha");
        alpha.verification = Verification::KeyChanged;
        let mut bob = chat("b", "Bob");
        bob.verification = Verification::Unverified;
        bob.unread = 3;
        let rows = chat_rows(&state(vec![alpha, bob]), "");
        assert_eq!(rows[0].mark, RowMark::KeyChanged);
        assert_eq!(rows[1].mark, RowMark::Unverified);
        assert_eq!(rows[1].unread, 3);
    }
}

#[cfg(test)]
mod phone_names_tests {
    use super::*;
    #[test]
    fn owner_uses_shared_title_and_member_uses_local_name() {
        let mut team = crate::model::fixtures::group(
            "g",
            "Private",
            im_core::group::Rights::ALL,
        );
        team.title = "Public".into();
        team.role = Some(im_core::group::Role::Owner);
        assert_eq!(phone_chat_name(&team), "Public");
        let state = crate::model::fixtures::state(vec![team.clone()]);
        assert!(phone_chat_rows(&state, "Private").is_empty());
        assert_eq!(phone_chat_rows(&state, "Public")[0].title, "Public");
        team.role = Some(im_core::group::Role::Admin);
        assert_eq!(phone_chat_name(&team), "Private");
    }
}
