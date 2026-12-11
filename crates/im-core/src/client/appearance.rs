//! Device-local colors in the encrypted profile.
use super::{state::State, ChatId, Client};
use crate::vault::{record_get, record_put};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The number of default chat-circle colors supported by the GUI.
pub const CHAT_CIRCLE_COUNT: usize = 8;

const RECORD: &str = "gui-appearance-v1";

#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize,
)]
pub struct Colors {
    pub background: Option<u32>,
    pub circle: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppearanceField {
    Background,
    Circle,
}

impl Colors {
    pub fn get(self, field: AppearanceField) -> Option<u32> {
        match field {
            AppearanceField::Background => self.background,
            AppearanceField::Circle => self.circle,
        }
    }

    fn set(&mut self, field: AppearanceField, color: Option<u32>) {
        match field {
            AppearanceField::Background => self.background = color,
            AppearanceField::Circle => self.circle = color,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Appearance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_group_server: Option<super::ServerKey>,
    app: Colors,
    chats: BTreeMap<ChatId, Colors>,
    #[serde(
        default,
        alias = "group_circles",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    chat_circles: BTreeMap<ChatId, usize>,
}

impl Appearance {
    pub fn last_group_server(&self) -> Option<super::ServerKey> {
        self.last_group_server
    }

    /// The automatic circle color assigned to this chat on this device.
    pub fn chat_circle(&self, chat: &str) -> Option<usize> {
        self.chat_circles.get(chat).copied()
    }

    fn assign_chat_circle(&mut self, chat: &str) {
        if self.chat_circles.contains_key(chat) {
            return;
        }
        let mut counts = [0; CHAT_CIRCLE_COUNT];
        for color in self.chat_circles.values() {
            if let Some(count) = counts.get_mut(*color) {
                *count += 1;
            }
        }
        let color = (0..CHAT_CIRCLE_COUNT)
            .min_by_key(|&index| counts[index])
            .expect("the default palette is nonempty");
        self.chat_circles.insert(chat.to_owned(), color);
    }

    pub fn chosen(&self, chat: Option<&str>) -> Colors {
        match chat {
            Some(chat) => {
                self.chats.get(chat).copied().unwrap_or_default()
            }
            None => self.app,
        }
    }

    pub fn set(
        &mut self,
        chat: Option<&str>,
        field: AppearanceField,
        color: Option<u32>,
    ) {
        if let Some(chat) = chat {
            let mut colors = self.chosen(Some(chat));
            colors.set(field, color);
            if colors == Colors::default() {
                self.chats.remove(chat);
            } else {
                self.chats.insert(chat.to_owned(), colors);
            }
        } else {
            self.app.set(field, color);
        }
    }

    pub fn effective(
        &self,
        chat: Option<&str>,
        field: AppearanceField,
    ) -> Option<u32> {
        self.chosen(chat).get(field).or(self.app.get(field))
    }
}

pub(super) fn save_new_chat_circle(
    conn: &rusqlite::Connection,
    state: &State,
    chat: &str,
) -> Result<()> {
    let mut appearance: Appearance =
        record_get(conn, RECORD)?.unwrap_or_default();
    appearance.chat_circles.retain(|id, _| state.chat_index(id).is_ok());
    appearance.assign_chat_circle(chat);
    record_put(conn, RECORD, &appearance)
}

pub(super) fn forget_gateway(
    conn: &rusqlite::Connection,
    key: super::ServerKey,
) -> Result<()> {
    if let Some(mut current) = record_get::<Appearance>(conn, RECORD)? {
        if current.last_group_server == Some(key) {
            current.last_group_server = None;
            record_put(conn, RECORD, &current)?;
        }
    }
    Ok(())
}

impl Client {
    pub fn remember_group_server(
        &mut self,
        key: super::ServerKey,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let state = State::load(conn)?;
            let id = state.id_for_key(key)?;
            state.access(id)?;
            let mut current: Appearance =
                record_get(conn, RECORD)?.unwrap_or_default();
            current.last_group_server = Some(key);
            record_put(conn, RECORD, &current)
        })
    }
    pub fn appearance(&self) -> Result<Appearance> {
        Ok(self.vault.get(RECORD)?.unwrap_or_default())
    }

    /// Loads local colors and assigns defaults to chats missing one.
    pub fn appearance_for_chats(&mut self) -> Result<Appearance> {
        self.vault.transaction(|conn| {
            let mut current: Appearance =
                record_get(conn, RECORD)?.unwrap_or_default();
            let state = State::load(conn)?;
            let old_count = current.chat_circles.len();
            current
                .chat_circles
                .retain(|id, _| state.chat_index(id).is_ok());
            let changed = current.chat_circles.len() != old_count;
            let kept = current.chat_circles.len();
            for chat in &state.chats {
                current.assign_chat_circle(&chat.id);
            }
            if changed || current.chat_circles.len() != kept {
                record_put(conn, RECORD, &current)?;
            }
            Ok(current)
        })
    }

    pub fn set_appearance(
        &mut self,
        chat: Option<ChatId>,
        field: AppearanceField,
        color: Option<u32>,
    ) -> Result<Appearance> {
        ensure!(color.is_none_or(|value| value <= 0xffffff), "RGB color");
        self.vault.transaction(|conn| {
            let mut current: Appearance =
                record_get(conn, RECORD)?.unwrap_or_default();
            if let Some(chat) = &chat {
                let state = State::load(conn)?;
                state.chat_index(chat)?;
                current.chats.retain(|id, _| state.chat_index(id).is_ok());
            }
            current.set(chat.as_deref(), field, color);
            record_put(conn, RECORD, &current)?;
            Ok(current)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_group_circle_assignments_are_kept() {
        let record = r#"{"app":{},"chats":{},"group_circles":{"a":3}}"#;
        let appearance: Appearance = serde_json::from_str(record).unwrap();
        assert_eq!(appearance.chat_circle("a"), Some(3));
    }

    #[test]
    fn chat_circle_defaults_survive_reload_and_skip_used_colors() {
        let mut appearance = Appearance::default();
        appearance.assign_chat_circle("first");
        appearance.assign_chat_circle("second");
        let first = appearance.chat_circle("first").unwrap();
        let second = appearance.chat_circle("second").unwrap();
        assert_ne!(first, second);

        let stored = serde_json::to_vec(&appearance).unwrap();
        let mut loaded: Appearance =
            serde_json::from_slice(&stored).unwrap();
        loaded.assign_chat_circle("third");
        loaded.assign_chat_circle("second");
        assert_eq!(loaded.chat_circle("first"), Some(first));
        assert_eq!(loaded.chat_circle("second"), Some(second));
        assert_ne!(loaded.chat_circle("third"), Some(first));
        assert_ne!(loaded.chat_circle("third"), Some(second));
        assert_eq!(
            loaded.effective(Some("third"), AppearanceField::Circle),
            None
        );
    }
}
