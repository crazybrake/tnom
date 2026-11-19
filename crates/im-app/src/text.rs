use im_core::client::{unsafe_display_char, GatewayView, Snapshot};

/// Replaces characters that could change how a terminal shows nearby text.
pub fn clean_text(input: &str) -> String {
    input
        .chars()
        .map(|c| if unsafe_display_char(c) { ' ' } else { c })
        .collect()
}

/// The grey hint after a sender or member name: the own name that the
/// member set, and a mark "!" when another member uses the same one.
pub fn member_hint(own_name: Option<&str>, clash: bool) -> Option<String> {
    own_name.map(|own| {
        let mark = if clash { "!" } else { "" };
        format!("({}{mark})", clean_text(own))
    })
}

/// The invitation balance of a gateway for a status line: "invitations:
/// N", or "invite from DATE" while the delay of an invited person
/// runs. None while the balance is unknown.
pub fn balance_text(balance: Option<(u32, u64)>) -> Option<String> {
    let (invite, next_at) = balance?;
    Some(if invite == 0 && next_at > 0 {
        format!("invite from {}", crate::time::day(next_at))
    } else {
        format!("invitations: {invite}")
    })
}

/// The name of the home gateway, where new chats and invitations are
/// made. None while no gateway is known.
pub fn home_server(gateways: &[GatewayView]) -> Option<String> {
    gateways
        .iter()
        .find(|gateway| gateway.home)
        .map(|gateway| clean_text(&gateway.name))
}

/// One line for each registered gateway: its name and its balance.
pub fn gateway_lines(snapshot: &Snapshot) -> Vec<(String, String)> {
    snapshot
        .gateways
        .iter()
        .filter(|gateway| gateway.registered)
        .map(|gateway| {
            let balance = balance_text(gateway.invite_balance)
                .unwrap_or_else(|| {
                    "invitations: not known yet".to_owned()
                });
            (clean_text(&gateway.name), balance)
        })
        .collect()
}
