//! What a key does in the focus zone and with the open layers.
//! Global keys such as Cmd-K are GPUI bindings and do not come here.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    List,
    Header,
    Feed,
    Composer,
}

/// A layer over the chat. Esc closes the top one first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Menu,
    Dialog,
    Search,
    Selection,
    InfoOver,
}

/// The focus state. The top layer is the last one in `layers`.
#[derive(Clone, Copy, Debug)]
pub struct Focus<'a> {
    pub zone: Zone,
    pub layers: &'a [Layer],
    pub composer_empty: bool,
    pub narrow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Esc,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Enter,
    Tab,
    ShiftTab,
    Space,
    ShiftF10,
    Letter(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Close(Layer),
    /// One panel mode: show the list in place of the chat.
    ToList,
    /// Two panel mode: move the focus to the list.
    FocusList,
    Open,
    SelectUp,
    SelectDown,
    SelectFirst,
    SelectLast,
    NextZone,
    PreviousZone,
    MessageUp,
    MessageDown,
    MessageMenu,
    ChatMenu,
    StartFilter(char),
    ToComposer,
    None,
}

pub fn resolve(key: Key, focus: &Focus) -> Move {
    let top = focus.layers.last().copied();
    if key == Key::Esc {
        if let Some(layer) = top {
            return Move::Close(layer);
        }
    }
    // a menu or a dialog takes its own keys.
    if matches!(top, Some(Layer::Menu | Layer::Dialog)) {
        return Move::None;
    }
    let back = if focus.narrow { Move::ToList } else { Move::FocusList };
    match (focus.zone, key) {
        (_, Key::Tab) => Move::NextZone,
        (_, Key::ShiftTab) => Move::PreviousZone,
        (Zone::List, Key::Up) => Move::SelectUp,
        (Zone::List, Key::Down) => Move::SelectDown,
        (Zone::List, Key::Home) => Move::SelectFirst,
        (Zone::List, Key::End) => Move::SelectLast,
        (Zone::List, Key::Enter | Key::Right) => Move::Open,
        (Zone::List, Key::Letter(letter)) => Move::StartFilter(letter),
        (Zone::List, Key::ShiftF10) => Move::ChatMenu,
        (Zone::List, _) => Move::None,
        (Zone::Feed, Key::Up) => Move::MessageUp,
        (Zone::Feed, Key::Down) => Move::MessageDown,
        (Zone::Feed, Key::Enter | Key::ShiftF10) => Move::MessageMenu,
        (Zone::Feed, Key::Esc) => Move::ToComposer,
        (_, Key::ShiftF10) => Move::ChatMenu,
        (_, Key::Esc) => back,
        (Zone::Composer, Key::Left) if !focus.composer_empty => Move::None,
        (_, Key::Left) if top.is_none() => back,
        _ => Move::None,
    }
}

const ORDER: [Zone; 4] =
    [Zone::List, Zone::Header, Zone::Feed, Zone::Composer];

fn step(zone: Zone, list_shown: bool, forward: bool) -> Zone {
    let zones: Vec<Zone> = ORDER
        .into_iter()
        .filter(|z| list_shown || *z != Zone::List)
        .collect();
    let at = zones.iter().position(|z| *z == zone).unwrap_or(0);
    let count = zones.len();
    let next = if forward { at + 1 } else { at + count - 1 };
    zones[next % count]
}

pub fn next_zone(zone: Zone, list_shown: bool) -> Zone {
    step(zone, list_shown, true)
}

pub fn previous_zone(zone: Zone, list_shown: bool) -> Zone {
    step(zone, list_shown, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn focus(zone: Zone, layers: &[Layer], narrow: bool) -> Focus<'_> {
        Focus { zone, layers, composer_empty: true, narrow }
    }

    #[test]
    fn esc_closes_the_top_layer() {
        let layers = [Layer::Search, Layer::Menu];
        let at = focus(Zone::Composer, &layers, false);
        assert_eq!(resolve(Key::Esc, &at), Move::Close(Layer::Menu));
    }

    #[test]
    fn esc_without_layers_goes_to_the_list_when_narrow() {
        let at = focus(Zone::Composer, &[], true);
        assert_eq!(resolve(Key::Esc, &at), Move::ToList);
        let at = focus(Zone::Composer, &[], false);
        assert_eq!(resolve(Key::Esc, &at), Move::FocusList);
    }

    #[test]
    fn esc_in_the_list_does_nothing() {
        let at = focus(Zone::List, &[], true);
        assert_eq!(resolve(Key::Esc, &at), Move::None);
    }

    #[test]
    fn left_in_text_stays_in_the_composer() {
        let mut at = focus(Zone::Composer, &[], true);
        at.composer_empty = false;
        assert_eq!(resolve(Key::Left, &at), Move::None);
    }

    #[test]
    fn left_in_an_empty_composer_goes_back() {
        let at = focus(Zone::Composer, &[], true);
        assert_eq!(resolve(Key::Left, &at), Move::ToList);
        let at = focus(Zone::Feed, &[], false);
        assert_eq!(resolve(Key::Left, &at), Move::FocusList);
    }

    #[test]
    fn left_with_a_layer_does_nothing() {
        let at = focus(Zone::Composer, &[Layer::Dialog], true);
        assert_eq!(resolve(Key::Left, &at), Move::None);
    }

    #[test]
    fn list_keys() {
        let at = focus(Zone::List, &[], false);
        assert_eq!(resolve(Key::Up, &at), Move::SelectUp);
        assert_eq!(resolve(Key::Down, &at), Move::SelectDown);
        assert_eq!(resolve(Key::Home, &at), Move::SelectFirst);
        assert_eq!(resolve(Key::End, &at), Move::SelectLast);
        assert_eq!(resolve(Key::Enter, &at), Move::Open);
        assert_eq!(resolve(Key::Right, &at), Move::Open);
        let letter = resolve(Key::Letter('b'), &at);
        assert_eq!(letter, Move::StartFilter('b'));
    }

    #[test]
    fn feed_keys() {
        let at = focus(Zone::Feed, &[], false);
        assert_eq!(resolve(Key::Up, &at), Move::MessageUp);
        assert_eq!(resolve(Key::Down, &at), Move::MessageDown);
        assert_eq!(resolve(Key::Enter, &at), Move::MessageMenu);
        assert_eq!(resolve(Key::ShiftF10, &at), Move::MessageMenu);
        assert_eq!(resolve(Key::Esc, &at), Move::ToComposer);
    }

    #[test]
    fn shift_f10_in_the_header_or_list_opens_the_chat_menu() {
        for zone in [Zone::Header, Zone::List] {
            let at = focus(zone, &[], false);
            assert_eq!(resolve(Key::ShiftF10, &at), Move::ChatMenu);
        }
    }

    #[test]
    fn tab_moves_between_zones() {
        let at = focus(Zone::Feed, &[], false);
        assert_eq!(resolve(Key::Tab, &at), Move::NextZone);
        assert_eq!(resolve(Key::ShiftTab, &at), Move::PreviousZone);
    }

    #[test]
    fn tab_skips_the_list_when_it_is_hidden() {
        assert_eq!(next_zone(Zone::Composer, false), Zone::Header);
        assert_eq!(next_zone(Zone::Composer, true), Zone::List);
        assert_eq!(previous_zone(Zone::Header, false), Zone::Composer);
        assert_eq!(previous_zone(Zone::Header, true), Zone::List);
        assert_eq!(next_zone(Zone::List, true), Zone::Header);
    }
}
