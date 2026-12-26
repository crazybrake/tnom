//! The rows of the message feed.
use super::chats::DELETED;
use super::members::sender_member;
use super::members::{own_hint, NameHint};
use im_app::state::LocalSend;
use im_app::time::{clock, day};
use im_core::client::{
    unsafe_display_char, ChatView, Delivery, MessageId, MessageView,
};
use im_core::group::MemberId;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    None,
    Pending,
    Clock,
    One,
    Two,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bubble {
    pub id: MessageId,
    pub outgoing: bool,
    pub text: String,
    pub sender: Option<String>,
    pub hint: Option<NameHint>,
    /// The member who wrote it, when the sender name finds one member.
    pub member: Option<MemberId>,
    pub status: Status,
    pub deleted: bool,
    pub can_delete: bool,
    /// The local time `HH:MM`.
    pub time: String,
    /// The first message of a group shows the sender name.
    pub first_of_group: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedRow {
    Message(Bubble),
    NewMessages,
    /// A date separator, `YYYY-MM-DD`.
    Day(String),
    /// A system line of a group change, as a grey line in the center.
    Event(String),
}

/// Messages of one sender closer than this stay in one group.
pub const GROUP_SECONDS: u64 = 300;

/// The rows with the "new messages" line before `first_unread`.
pub fn feed_rows(chat: &ChatView) -> Vec<FeedRow> {
    feed_rows_at(chat, chat.first_unread, &[], &[])
}

/// The same as `feed_rows`, with the line at `marker`. The view keeps
/// the marker of the open chat after the messages are read.
pub fn feed_rows_at(
    chat: &ChatView,
    marker: Option<usize>,
    previews: &[LocalSend],
    failed: &[LocalSend],
) -> Vec<FeedRow> {
    feed_rows_impl(chat, marker, previews, failed, false)
}

/// The iOS feed omits deleted messages but keeps the stored tombstones.
pub fn phone_feed_rows_at(
    chat: &ChatView,
    marker: Option<usize>,
    previews: &[LocalSend],
    failed: &[LocalSend],
) -> Vec<FeedRow> {
    feed_rows_impl(chat, marker, previews, failed, true)
}

fn feed_rows_impl(
    chat: &ChatView,
    marker: Option<usize>,
    previews: &[LocalSend],
    failed: &[LocalSend],
    hide_deleted: bool,
) -> Vec<FeedRow> {
    let mut messages: Vec<_> = chat
        .messages
        .iter()
        .enumerate()
        .map(|(index, message)| (Some(index), message))
        .collect();
    for send in failed.iter().rev() {
        let at = send.after.as_ref().and_then(|id| {
            messages.iter().position(|(_, message)| &message.id == id)
        });
        messages.insert(at.map_or(0, |at| at + 1), (None, &send.message));
    }
    let mut rows = Vec::with_capacity(messages.len() + previews.len() + 2);
    let mut last_day: Option<String> = None;
    let mut marked_before = false;
    // the message before, for a group of bubbles.
    let mut last: Option<&MessageView> = None;
    for (index, message) in messages
        .into_iter()
        .chain(previews.iter().map(|send| (None, &send.message)))
    {
        if hide_deleted && message.deleted {
            continue;
        }
        let date = day(message.timestamp);
        let new_day = last_day.as_ref() != Some(&date);
        if new_day {
            rows.push(FeedRow::Day(date.clone()));
        }
        last_day = Some(date);
        let marked = if hide_deleted {
            !marked_before
                && index
                    .zip(marker)
                    .is_some_and(|(index, marker)| index >= marker)
        } else {
            index.is_some() && marker == index
        };
        marked_before |= marked;
        if marked {
            rows.push(FeedRow::NewMessages);
        }
        // a system line is not a bubble, and the next bubble starts a
        // new group.
        if let Some(event) = &message.event {
            rows.push(FeedRow::Event(show_text(event)));
            last = None;
            continue;
        }
        let joined = !new_day
            && !marked
            && last.is_some_and(|before| same_group(before, message));
        let mut shown = bubble(chat, message);
        if index.is_none() && message.delivery == Delivery::Queued {
            shown.status = Status::Pending;
        }
        shown.first_of_group = !joined;
        rows.push(FeedRow::Message(shown));
        last = Some(message);
    }
    rows
}

fn same_group(before: &MessageView, message: &MessageView) -> bool {
    before.outgoing == message.outgoing
        && before.sender == message.sender
        && message.timestamp.saturating_sub(before.timestamp)
            < GROUP_SECONDS
}

fn bubble(chat: &ChatView, message: &MessageView) -> Bubble {
    let status = match (message.outgoing, message.delivery) {
        (false, _) => Status::None,
        (true, Delivery::Queued) => Status::Clock,
        (true, Delivery::ServerAccepted) => Status::One,
        (true, Delivery::PeerReceived) => Status::Two,
        (true, Delivery::Failed) => Status::Failed,
    };
    let sender = message.sender.as_deref().map(show_text);
    let hint = sender.as_ref().and_then(|shown| {
        own_hint(
            shown,
            message.sender_own_name.as_deref(),
            message.sender_clash,
        )
    });
    let text = if message.deleted {
        DELETED.to_owned()
    } else {
        show_text(&message.text)
    };
    Bubble {
        id: message.id.clone(),
        outgoing: message.outgoing,
        text,
        member: message
            .sender_id
            .as_ref()
            .and_then(|id| sender_member(chat, id))
            .map(|member| member.id.clone()),
        sender,
        hint,
        status,
        deleted: message.deleted,
        can_delete: message.can_delete,
        time: clock(message.timestamp),
        first_of_group: true,
    }
}

/// The date of the row at `top`: the nearest day row at or above it.
/// The feed shows it in a pill while a person scrolls.
pub fn top_date(rows: &[FeedRow], top: usize) -> Option<String> {
    let end = top.saturating_add(1).min(rows.len());
    rows[..end].iter().rev().find_map(|row| match row {
        FeedRow::Day(date) => Some(date.clone()),
        _ => None,
    })
}

/// The rows that changed between two lists: the old range and the
/// new count of rows in its place. The same rows at the start and at
/// the end stay, so that the view keeps their sizes and place.
pub fn changed_range<T: PartialEq>(
    old: &[T],
    new: &[T],
) -> Option<(Range<usize>, usize)> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if start == old.len() && start == new.len() {
        return None;
    }
    let most = old.len().min(new.len()) - start;
    let end = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(most)
        .take_while(|(a, b)| a == b)
        .count();
    Some((start..old.len() - end, new.len() - start - end))
}

/// Removes characters that can hide or reorder the text near them,
/// but keeps line breaks.
pub fn show_text(text: &str) -> String {
    text.chars()
        .map(|c| if c != '\n' && unsafe_display_char(c) { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{chat, group, message};
    use im_core::client::{Delivery, MessageView};

    #[test]
    #[ignore = "manual synthetic UI model timing"]
    fn profile_large_history_projection() {
        use crate::model::{chats::chat_rows, fixtures::state};
        use std::{hint::black_box, time::Instant};

        fn median_ms<T>(mut run: impl FnMut() -> T) -> f64 {
            let mut samples = Vec::new();
            for _ in 0..5 {
                let started = Instant::now();
                let value = black_box(run());
                samples.push(started.elapsed());
                drop(value);
            }
            samples.sort_unstable();
            samples[2].as_secs_f64() * 1_000.
        }

        for count in [10_000, 50_000] {
            let mut selected = chat("selected", "Selected chat");
            selected.messages = (0..count)
                .map(|index| {
                    let text = if index % 250 == 0 {
                        "Synthetic match in the history"
                    } else {
                        "A synthetic row with unrelated text"
                    };
                    let mut entry =
                        message(&index.to_string(), text, true);
                    entry.timestamp = 1_750_000_000 + index;
                    entry
                })
                .collect();
            let mut chats: Vec<_> = (0..99)
                .map(|index| chat(&format!("peer-{index}"), "Other chat"))
                .collect();
            chats.push(selected);
            let state = state(chats);
            let selected = state.snapshot.chats.last().unwrap();
            eprintln!(
                "{count} rows, median ms over five runs: feed={:.2}, search={:.2}, sidebar={:.2}",
                median_ms(|| feed_rows(selected)),
                median_ms(|| im_app::search::find(&selected.messages, "match")),
                median_ms(|| chat_rows(&state, "")),
            );
        }
    }

    fn bubbles(rows: &[FeedRow]) -> Vec<&Bubble> {
        rows.iter()
            .filter_map(|row| match row {
                FeedRow::Message(bubble) => Some(bubble),
                _ => None,
            })
            .collect()
    }

    fn at(id: &str, sender: &str, timestamp: u64) -> MessageView {
        let mut m = message(id, "x", false);
        m.sender = Some(sender.into());
        m.timestamp = timestamp;
        m
    }

    fn groups(rows: &[FeedRow]) -> Vec<bool> {
        bubbles(rows).iter().map(|b| b.first_of_group).collect()
    }

    const DAY: u64 = 86_400;
    // noon UTC, so that each time zone gives one day for the hour.
    const NOON: u64 = 1_700_000_000 / DAY * DAY + DAY / 2;

    fn event(id: &str, text: &str, timestamp: u64) -> MessageView {
        let mut m = message(id, "", false);
        m.event = Some(text.into());
        m.timestamp = timestamp;
        m
    }

    fn day_rows() -> Vec<FeedRow> {
        let mut team = group("g", "Team", 1);
        team.messages = vec![
            at("1", "zed", NOON),
            event("2", "amy joined", NOON + DAY),
            at("3", "zed", NOON + DAY),
        ];
        team.first_unread = Some(2);
        feed_rows(&team)
    }

    #[test]
    fn the_top_date_is_the_day_above() {
        let rows = day_rows();
        let first = day(NOON);
        assert_eq!(top_date(&rows, 0).as_deref(), Some(first.as_str()));
        assert_eq!(top_date(&rows, 1).as_deref(), Some(first.as_str()));
    }

    #[test]
    fn an_event_or_marker_at_the_top_uses_the_day_above() {
        let rows = day_rows();
        let second = day(NOON + DAY);
        // rows: Day, bubble, Day, Event, NewMessages, bubble.
        assert!(matches!(rows[3], FeedRow::Event(_)));
        assert!(matches!(rows[4], FeedRow::NewMessages));
        assert_eq!(top_date(&rows, 3).as_deref(), Some(second.as_str()));
        assert_eq!(top_date(&rows, 4).as_deref(), Some(second.as_str()));
        assert_eq!(top_date(&rows, 99).as_deref(), Some(second.as_str()));
    }

    #[test]
    fn no_rows_give_no_date() {
        assert_eq!(top_date(&[], 0), None);
    }

    #[test]
    fn a_former_member_never_finds_a_member_of_the_same_name() {
        use crate::model::fixtures::member;
        let mut team = group("g", "Team", 1);
        // zed (2) left; amy (3) now has the alias "zed".
        let mut amy = member(3, "amy");
        amy.alias = Some("zed".into());
        team.members = vec![amy];
        let mut old = at("1", "zed", NOON);
        old.sender_id = Some(member(2, "zed").id);
        team.messages = vec![old];
        let shown = feed_rows(&team);
        assert_eq!(bubbles(&shown)[0].member, None);
    }

    #[test]
    fn a_bubble_knows_the_member_of_its_sender() {
        use crate::model::fixtures::member;
        let mut team = group("g", "Team", 1);
        team.members = vec![member(2, "zed")];
        let mut one = at("1", "zed", NOON);
        one.sender_id = Some(member(2, "zed").id);
        let mut two = at("2", "gone", NOON);
        two.sender_id = Some(member(9, "gone").id);
        team.messages = vec![one, two];
        let shown = feed_rows(&team);
        let members: Vec<_> =
            bubbles(&shown).iter().map(|b| b.member.clone()).collect();
        assert_eq!(members, [Some(team.members[0].id.clone()), None]);
    }

    #[test]
    fn an_event_is_its_own_row() {
        let mut team = group("g", "Team", 1);
        team.messages = vec![
            at("1", "Bob", NOON),
            event("e", "Ann \u{202e}joined", NOON + 10),
        ];
        let rows = feed_rows(&team);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2], FeedRow::Event("Ann  joined".into()));
        assert_eq!(bubbles(&rows).len(), 1);
    }

    #[test]
    fn an_event_breaks_a_group_of_bubbles() {
        let mut team = group("g", "Team", 1);
        team.messages = vec![
            at("1", "Bob", NOON),
            event("e", "Ann joined", NOON + 10),
            at("2", "Bob", NOON + 20),
        ];
        assert_eq!(groups(&feed_rows(&team)), [true, true]);
    }

    #[test]
    fn a_new_day_adds_a_separator() {
        let mut team = group("g", "Team", 1);
        team.messages =
            vec![at("1", "Bob", NOON), at("2", "Bob", NOON + DAY)];
        let rows = feed_rows(&team);
        assert!(matches!(rows[0], FeedRow::Day(_)));
        assert!(matches!(rows[1], FeedRow::Message(_)));
        assert!(matches!(rows[2], FeedRow::Day(_)));
        assert!(matches!(rows[3], FeedRow::Message(_)));
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn one_sender_in_five_minutes_is_one_group() {
        let mut team = group("g", "Team", 1);
        team.messages = vec![
            at("1", "Bob", NOON),
            at("2", "Bob", NOON + 60),
            at("3", "Bob", NOON + 120),
        ];
        assert_eq!(groups(&feed_rows(&team)), [true, false, false]);
    }

    #[test]
    fn a_gap_or_another_sender_starts_a_new_group() {
        let mut team = group("g", "Team", 1);
        team.messages = vec![
            at("1", "Bob", NOON),
            at("2", "Bob", NOON + 301),
            at("3", "Ann", NOON + 302),
        ];
        assert_eq!(groups(&feed_rows(&team)), [true, true, true]);
    }

    #[test]
    fn the_new_line_stays_before_its_message() {
        let mut team = group("g", "Team", 1);
        team.messages = vec![at("1", "Bob", NOON)];
        team.first_unread = Some(0);
        let rows = feed_rows(&team);
        assert!(matches!(rows[0], FeedRow::Day(_)));
        assert_eq!(rows[1], FeedRow::NewMessages);
        assert!(matches!(rows[2], FeedRow::Message(_)));
    }

    #[test]
    fn a_bubble_has_the_local_time() {
        let mut team = group("g", "Team", 1);
        team.messages = vec![at("1", "Bob", NOON)];
        let rows = feed_rows(&team);
        assert_eq!(bubbles(&rows)[0].time, im_app::time::clock(NOON));
    }

    #[test]
    fn delivery_maps_to_status() {
        let mut alpha = chat("a", "Alpha");
        let sent = |id: &str, delivery| {
            let mut m = message(id, "x", true);
            m.delivery = delivery;
            m
        };
        alpha.messages = vec![
            sent("1", Delivery::Queued),
            sent("2", Delivery::ServerAccepted),
            sent("3", Delivery::PeerReceived),
            message("4", "y", false),
        ];
        let rows = feed_rows(&alpha);
        let status: Vec<Status> =
            bubbles(&rows).iter().map(|b| b.status).collect();
        assert_eq!(
            status,
            [Status::Clock, Status::One, Status::Two, Status::None]
        );
    }

    #[test]
    fn the_new_messages_line_is_before_the_first_unread() {
        let mut alpha = chat("a", "Alpha");
        alpha.messages = vec![
            message("1", "a", true),
            message("2", "b", false),
            message("3", "c", false),
        ];
        alpha.first_unread = Some(1);
        let rows = feed_rows(&alpha);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[2], FeedRow::NewMessages);
        assert!(matches!(&rows[3], FeedRow::Message(b) if b.id == "2"));
        alpha.first_unread = None;
        assert_eq!(feed_rows(&alpha).len(), 4);
    }

    #[test]
    fn a_group_sender_has_the_member_hint() {
        let mut team = group("g", "Team", 1);
        let mut m = message("1", "hi", false);
        m.sender = Some("Ann".into());
        m.sender_own_name = Some("Ann".into());
        m.sender_clash = true;
        team.messages = vec![m];
        let rows = feed_rows(&team);
        let bubble = bubbles(&rows)[0];
        assert_eq!(bubble.sender.as_deref(), Some("Ann"));
        assert_eq!(bubble.hint, own_hint("Ann", Some("Ann"), true));
        // the same name with no clash shows once
        team.messages[0].sender_clash = false;
        assert_eq!(bubbles(&feed_rows(&team))[0].hint, None);
    }

    #[test]
    fn only_the_changed_rows_are_replaced() {
        assert_eq!(changed_range(&[1, 2], &[1, 2]), None);
        assert_eq!(changed_range(&[1, 2], &[1, 2, 3]), Some((2..2, 1)));
        assert_eq!(changed_range(&[1, 2, 3], &[1, 9, 3]), Some((1..2, 1)));
        assert_eq!(changed_range(&[1, 2, 3], &[1, 3]), Some((1..2, 0)));
        assert_eq!(changed_range(&[1, 1], &[1, 1, 1]), Some((2..2, 1)));
        assert_eq!(changed_range::<u8>(&[], &[]), None);
    }

    #[test]
    fn phone_rows_hide_deleted_messages_and_empty_days() {
        let mut alpha = chat("a", "Alpha");
        let mut first = message("1", "first", true);
        first.timestamp = 0;
        let mut gone = message("2", "secret", true);
        gone.timestamp = 86_400;
        gone.deleted = true;
        let mut last = message("3", "last", true);
        last.timestamp = 172_800;
        alpha.messages = vec![first, gone, last];
        let rows = phone_feed_rows_at(&alpha, None, &[], &[]);
        assert_eq!(bubbles(&rows).len(), 2);
        assert_eq!(
            rows.iter().filter(|r| matches!(r, FeedRow::Day(_))).count(),
            2
        );
        assert!(bubbles(&rows).iter().all(|bubble| !bubble.deleted));
        assert_eq!(alpha.messages.len(), 3);
        assert!(alpha.messages[1].deleted);
        assert_eq!(bubbles(&feed_rows(&alpha)).len(), 3);
        alpha.messages = vec![alpha.messages[1].clone()];
        assert!(phone_feed_rows_at(&alpha, Some(0), &[], &[]).is_empty());
    }

    #[test]
    fn phone_rows_move_a_deleted_unread_target_to_the_next_visible_message(
    ) {
        let mut alpha = chat("a", "Alpha");
        let mut gone = message("2", "", true);
        gone.deleted = true;
        alpha.messages = vec![
            message("1", "read", true),
            gone,
            message("3", "unread", false),
        ];
        let rows = phone_feed_rows_at(&alpha, Some(1), &[], &[]);
        let marker = rows
            .iter()
            .position(|row| *row == FeedRow::NewMessages)
            .unwrap();
        assert!(
            matches!(&rows[marker + 1], FeedRow::Message(bubble) if bubble.id == "3")
        );
        assert_eq!(
            rows.iter()
                .filter(|row| **row == FeedRow::NewMessages)
                .count(),
            1
        );
    }

    #[test]
    fn a_deleted_message_has_a_fixed_text() {
        let mut alpha = chat("a", "Alpha");
        let mut m = message("1", "", true);
        m.deleted = true;
        alpha.messages = vec![m];
        let rows = feed_rows(&alpha);
        let bubble = bubbles(&rows)[0];
        assert!(bubble.deleted);
        assert_eq!(bubble.text, "Message deleted");
    }
}
