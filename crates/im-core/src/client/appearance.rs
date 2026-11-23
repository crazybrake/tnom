//! Device-local colors in the encrypted profile.
use super::{state::State, ChatId, Client};
use crate::vault::{record_get, record_put};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    app: Colors,
    chats: BTreeMap<ChatId, Colors>,
}

impl Appearance {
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

impl Client {
    pub fn appearance(&self) -> Result<Appearance> {
        Ok(self.vault.get(RECORD)?.unwrap_or_default())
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
