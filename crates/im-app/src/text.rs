use im_core::client::{
    unsafe_display_char, AccessProblem, ChatView, GatewayView, Problem,
    RequestView, Snapshot,
};
use im_core::identity::SYMBOLS;

/// Replaces characters that could change how a terminal shows nearby text.
pub fn clean_text(input: &str) -> String {
    input
        .chars()
        .map(|c| if unsafe_display_char(c) { ' ' } else { c })
        .collect()
}

/// Why a typed name, title, or note cannot be used; None when it can, or
/// when it is empty. `what` names the field, for example "note".
pub fn typed_problem(what: &str, text: &str) -> Option<String> {
    use im_core::group::{extension::MAX_TITLE, valid_title};
    let text = text.trim();
    if text.is_empty() || valid_title(text) {
        return None;
    }
    let length = text.len();
    Some(if length > MAX_TITLE {
        format!("The {what} is too long: {length} of {MAX_TITLE} bytes")
    } else {
        format!("The {what} has a character that is not allowed")
    })
}

/// The problem of the name or the note of a new direct chat.
pub fn new_direct_problem(
    new: &im_core::client::NewDirect,
) -> Option<String> {
    typed_problem("chat name", &new.name)
        .or_else(|| typed_problem("note", new.note.as_deref()?))
}

/// The own name to show after the name `shown`. The same name a second
/// time tells nothing, so it is left out, but not when another member
/// uses it too: that warning must stay.
pub fn own_name_beside<'a>(
    shown: &str,
    own_name: Option<&'a str>,
    clash: bool,
) -> Option<&'a str> {
    own_name.filter(|own| {
        clash || clean_text(own).trim() != clean_text(shown).trim()
    })
}

/// The own name of a member after the local name in the terminal:
/// `~Ann`, and `~Ann!` when another member uses the same one. The `~`
/// keeps it apart from the local name and the text with no colors too.
pub fn member_hint(own_name: Option<&str>, clash: bool) -> Option<String> {
    own_name.map(|own| {
        let mark = if clash { "!" } else { "" };
        format!("~{}{mark}", clean_text(own))
    })
}

/// The twelve symbols of a join request, as emoji with one space
/// between them: the form that the verification screen shows first.
pub fn request_symbols(code: &[usize; 12]) -> String {
    code.iter()
        .map(|index| SYMBOLS[*index % SYMBOLS.len()].0)
        .collect::<Vec<_>>()
        .join(" ")
}

/// One row of the list of join requests: `N. NAME  note: TEXT  code:
/// SYMBOLS`. A request with no note has no note part.
pub fn request_line(number: usize, request: &RequestView) -> String {
    let mut line = format!("{number}. {}", clean_text(&request.name));
    if let Some(note) = &request.note {
        line.push_str(&format!("  note: {}", clean_text(note)));
    }
    line.push_str(&format!("  code: {}", request_symbols(&request.code)));
    line
}

/// The line under the code field of a join form: what the code names,
/// or why it fails. None for an empty code.
pub fn preview_line(code: &str) -> Option<String> {
    use im_core::client::{preview_code, CodePreview};
    if code.is_empty() {
        return None;
    }
    Some(match preview_code(code) {
        Ok(CodePreview::Direct { note: Some(note), .. }) => {
            format!("A direct chat, note: {}", clean_text(&note))
        }
        Ok(CodePreview::Direct { note: None, .. }) => {
            "A direct chat".to_owned()
        }
        Ok(CodePreview::Group { title, .. }) => {
            format!("Group: {}", clean_text(&title))
        }
        Ok(CodePreview::Voucher { server }) => {
            format!("A voucher for {}", clean_text(&server))
        }
        Err(problem) => problem.description().to_owned(),
    })
}

/// The invitation balance of a gateway for a status line: "N left",
/// "0 left, next on DATE" while the next one is still to come, and "0
/// left, you can invite from DATE" in the delay of a new member. None
/// while the balance is unknown.
pub fn balance_text(
    balance: Option<(u32, u64)>,
    delayed: bool,
) -> Option<String> {
    let (invite, next_at) = balance?;
    Some(if invite == 0 && next_at > 0 && delayed {
        format!(
            "0 left, you can invite from {}",
            crate::time::day(next_at)
        )
    } else if invite == 0 && next_at > 0 {
        format!("0 left, next on {}", crate::time::day(next_at))
    } else {
        format!("{invite} left")
    })
}

/// The only eligible server; multiple servers require a choice.
pub fn only_creation_server(gateways: &[GatewayView]) -> Option<String> {
    crate::servers::choose(gateways, None)
        .ok()
        .map(|gateway| clean_text(&gateway.name))
}

/// One line for each registered gateway: its name and its balance.
pub fn gateway_lines(snapshot: &Snapshot) -> Vec<(String, String)> {
    snapshot
        .gateways
        .iter()
        .filter(|gateway| gateway.registered)
        .map(gateway_line)
        .collect()
}

/// The gateway of a chat, by the shown name that the chat keeps.
pub fn chat_gateway<'a>(
    snapshot: &'a Snapshot,
    chat: &ChatView,
) -> Option<&'a GatewayView> {
    snapshot.gateways.iter().find(|gateway| gateway.name == chat.gateway)
}

/// The line of `gateway_lines` for the gateway of one chat only. None
/// when the gateway is not known or has no registration.
pub fn chat_gateway_line(
    snapshot: &Snapshot,
    chat: &ChatView,
) -> Option<(String, String)> {
    chat_gateway(snapshot, chat)
        .filter(|gateway| gateway.registered)
        .map(gateway_line)
}

/// Why this person cannot invite on a server with no invitation left,
/// and when the next one comes. None while the balance is not known.
pub fn budget_problem(gateway: &GatewayView) -> Option<String> {
    let (0, next_at) = gateway.invite_balance? else { return None };
    let none_left = AccessProblem::NoBudget.description();
    Some(if next_at == 0 {
        none_left.to_owned()
    } else if gateway.invite_delayed {
        format!(
            "A new member can invite from {}",
            crate::time::day(next_at)
        )
    } else {
        format!(
            "{none_left}; the next one comes on {}",
            crate::time::day(next_at)
        )
    })
}

/// Why a yes to an ask in this chat cannot work now.
pub fn accept_problem(
    snapshot: &Snapshot,
    chat: &ChatView,
) -> Option<String> {
    let gateway = chat_gateway(snapshot, chat)?;
    if !gateway.registered {
        let text = AccessProblem::NoRegistration.description();
        return Some(text.to_owned());
    }
    budget_problem(gateway)
}

pub fn gateway_line(gateway: &GatewayView) -> (String, String) {
    // the path and the state come first: a narrow panel cuts the end
    let mut parts = Vec::new();
    if gateway.via_tor() {
        parts.push("via Tor".to_owned());
    }
    match gateway.problem {
        Some(Problem::WaitingForTor) => {
            parts.push("waiting for Tor".into())
        }
        Some(Problem::Connecting) => parts.push("connecting".into()),
        Some(_) => parts.push("offline".into()),
        None => {}
    }
    parts.push(
        balance_text(gateway.invite_balance, gateway.invite_delayed)
            .unwrap_or_else(|| "invitations not known yet".to_owned()),
    );
    (clean_text(gateway.display_name()), parts.join(", "))
}

/// A display-only invitation label. Never use it for copy, Share, or QR.
pub fn invitation_summary(code: &str) -> String {
    let payload = code.strip_prefix("tnom:").unwrap_or(code);
    let chars: Vec<_> = payload.chars().collect();
    if chars.len() <= 24 {
        return code.to_owned();
    }
    format!(
        "tnom:{}...{}",
        chars[..12].iter().collect::<String>(),
        chars[chars.len() - 12..].iter().collect::<String>()
    )
}

#[cfg(test)]
mod invitation_summary_tests {
    #[test]
    fn a_summary_keeps_twelve_payload_characters_at_each_end() {
        let code = "tnom:abcdefghijkl0123456789mnopqrstuvwx";
        assert_eq!(
            super::invitation_summary(code),
            "tnom:abcdefghijkl...mnopqrstuvwx"
        );
        assert_eq!(code, "tnom:abcdefghijkl0123456789mnopqrstuvwx");
        assert_eq!(super::invitation_summary("tnom:short"), "tnom:short");
    }
}
