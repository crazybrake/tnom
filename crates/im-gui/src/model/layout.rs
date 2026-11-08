//! Which panels a window shows at a width.

/// The smallest width of the chat panel next to the list.
pub const CHAT_MIN: f32 = 380.0;
pub const LIST_MIN: f32 = 240.0;
pub const LIST_MAX: f32 = 420.0;
pub const LIST_DEFAULT: f32 = 300.0;
/// From this window width the info panel is a column.
pub const INFO_COLUMN_AT: f32 = 1000.0;
pub const INFO_WIDTH: f32 = 300.0;

/// The panel of a narrow window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Narrow {
    List,
    Chat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Info {
    Closed,
    /// A column at the right of the chat.
    Column,
    /// A layer over the feed, with a back button.
    Over,
}

/// The visible parts. `back` is the button at the left of the header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub list: bool,
    pub chat: bool,
    pub back: bool,
    pub info: Info,
}

#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub width: f32,
    pub list_width: f32,
    pub has_chat: bool,
    pub narrow: Narrow,
    pub info_open: bool,
    /// A window for one chat, with no list.
    pub secondary: bool,
}

pub fn layout(input: &Input) -> Layout {
    let (list, chat, back) = if input.secondary {
        (false, true, false)
    } else if !input.has_chat {
        (true, false, false)
    } else if input.width >= input.list_width + CHAT_MIN {
        (true, true, false)
    } else {
        match input.narrow {
            Narrow::List => (true, false, false),
            Narrow::Chat => (false, true, true),
        }
    };
    let info = if !input.info_open || !chat {
        Info::Closed
    } else if input.width >= INFO_COLUMN_AT {
        Info::Column
    } else {
        Info::Over
    };
    Layout { list, chat, back, info }
}

pub fn clamp_list(width: f32) -> f32 {
    width.clamp(LIST_MIN, LIST_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(width: f32, narrow: Narrow) -> Input {
        Input {
            width,
            list_width: LIST_DEFAULT,
            has_chat: true,
            narrow,
            info_open: false,
            secondary: false,
        }
    }

    #[test]
    fn no_chat_shows_only_the_list() {
        let mut value = input(1400.0, Narrow::Chat);
        value.has_chat = false;
        let shown = layout(&value);
        assert!(shown.list && !shown.chat && !shown.back);
    }

    #[test]
    fn wide_with_a_chat_shows_two_panels() {
        let shown = layout(&input(680.0, Narrow::Chat));
        assert!(shown.list && shown.chat && !shown.back);
    }

    #[test]
    fn narrow_shows_the_narrow_panel() {
        let shown = layout(&input(679.0, Narrow::Chat));
        assert!(!shown.list && shown.chat && shown.back);
        let shown = layout(&input(679.0, Narrow::List));
        assert!(shown.list && !shown.chat);
    }

    #[test]
    fn a_small_list_gives_two_panels_earlier() {
        let mut value = input(620.0, Narrow::Chat);
        value.list_width = 240.0;
        let shown = layout(&value);
        assert!(shown.list && shown.chat);
    }

    #[test]
    fn info_is_a_column_at_1000() {
        let mut value = input(1000.0, Narrow::Chat);
        value.info_open = true;
        assert_eq!(layout(&value).info, Info::Column);
        value.width = 999.0;
        assert_eq!(layout(&value).info, Info::Over);
        value.info_open = false;
        assert_eq!(layout(&value).info, Info::Closed);
    }

    #[test]
    fn a_secondary_window_has_no_list() {
        let mut value = input(1400.0, Narrow::List);
        value.secondary = true;
        let shown = layout(&value);
        assert!(!shown.list && shown.chat && !shown.back);
    }

    #[test]
    fn width_changes_keep_the_chat() {
        for width in [900.0, 500.0, 900.0] {
            assert!(layout(&input(width, Narrow::Chat)).chat);
        }
    }

    #[test]
    fn clamp_list_keeps_240_to_420() {
        assert_eq!(clamp_list(100.0), 240.0);
        assert_eq!(clamp_list(500.0), 420.0);
        assert_eq!(clamp_list(300.0), 300.0);
    }
}
