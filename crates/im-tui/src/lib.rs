use unicode_width::UnicodeWidthChar;

pub fn clean_text(input: &str) -> String {
    input
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '\u{061c}'
                        | '\u{200b}'..='\u{200f}'
                        | '\u{2028}'..='\u{2029}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2060}'..='\u{206f}'
                        | '\u{feff}'
                )
            {
                ' '
            } else {
                character
            }
        })
        .collect()
}

pub fn wrap_text(input: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut columns = 0;
    for character in input.chars() {
        let mut character = character;
        let mut size = character.width().unwrap_or(0);
        if size > width {
            character = '�';
            size = 1;
        }
        if columns + size > width {
            lines.push(std::mem::take(&mut line));
            columns = 0;
        }
        line.push(character);
        columns += size;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

pub fn erase_last(input: &mut String) {
    input.pop();
}

pub fn cell_width(input: &str) -> usize {
    input.chars().filter_map(UnicodeWidthChar::width).sum()
}

pub fn verification_visible(
    code: &str,
    width: usize,
    rows: usize,
) -> bool {
    width >= 12
        && rows >= 13
        && wrap_text(code, width).len() <= rows.saturating_sub(12)
}

#[derive(Clone, Copy)]
pub struct HistoryMessage<'a> {
    pub outgoing: bool,
    pub delivery: im_core::client::Delivery,
    pub text: &'a str,
}

pub struct HistoryPage {
    pub lines: Vec<String>,
    pub offset: usize,
    pub has_older: bool,
}

pub fn message_lines(
    message: HistoryMessage<'_>,
    width: usize,
) -> Vec<String> {
    use im_core::client::Delivery;

    let origin = if message.outgoing { "You " } else { "Peer" };
    let state = match message.delivery {
        Delivery::Queued => "queued",
        Delivery::ServerAccepted => "server accepted",
        Delivery::PeerReceived => "peer received",
    };
    let full = format!(
        "{} [{}]{}| ",
        origin,
        state,
        " ".repeat(16 - state.len())
    );
    let gutter = if width >= cell_width(&full) + 4 {
        full
    } else {
        format!("{} | ", origin)
    };
    let available = width.saturating_sub(cell_width(&gutter));
    if available == 0 {
        return wrap_text(&gutter, width).into_iter().take(1).collect();
    }
    wrap_text(&clean_text(message.text), available)
        .into_iter()
        .map(|line| format!("{}{}", gutter, line))
        .collect()
}

pub fn history_page<'a, I>(
    messages: I,
    width: usize,
    height: usize,
    offset: usize,
) -> HistoryPage
where
    I: DoubleEndedIterator<Item = HistoryMessage<'a>> + Clone,
{
    let height = height.min(1024);
    if height == 0 || width == 0 {
        return HistoryPage { lines: vec![], offset: 0, has_older: false };
    }
    let original = messages.clone();
    let mut lines = Vec::with_capacity(height);
    let mut seen = 0usize;
    let mut has_older = false;
    'history: for message in messages.rev() {
        for line in message_lines(message, width).into_iter().rev() {
            if seen < offset {
                seen = seen.saturating_add(1);
                continue;
            }
            if lines.len() == height {
                has_older = true;
                break 'history;
            }
            lines.push(line);
            seen = seen.saturating_add(1);
        }
    }
    if !has_older && lines.len() < height && offset > 0 {
        let clamped = seen.saturating_sub(height);
        if clamped < offset {
            return history_page(original, width, height, clamped);
        }
    }
    lines.reverse();
    HistoryPage { lines, offset, has_older }
}

pub fn tail_text(text: &str, width: usize) -> &str {
    let mut start = text.len();
    let mut columns = 0usize;
    for (index, character) in text.char_indices().rev() {
        let size = character.width().unwrap_or(0);
        if columns.saturating_add(size) > width {
            break;
        }
        start = index;
        columns += size;
    }
    &text[start..]
}
