//! Per-operation server selection, independent of the self-group log.
use im_core::client::{
    AccessProblem, GatewayId, GatewayView, CHOOSE_SERVER_TEXT,
};

pub fn choose(
    gateways: &[GatewayView],
    selected: Option<GatewayId>,
) -> Result<&GatewayView, &'static str> {
    if let Some(id) = selected {
        let server = gateways
            .iter()
            .find(|g| g.id == id)
            .ok_or("The selected server is no longer available")?;
        if !server.can_create {
            return Err(AccessProblem::NoAccess.description());
        }
        return Ok(server);
    }
    let mut eligible = gateways.iter().filter(|g| g.can_create);
    let first =
        eligible.next().ok_or(AccessProblem::NoAccess.description())?;
    if eligible.next().is_some() {
        return Err(CHOOSE_SERVER_TEXT);
    }
    Ok(first)
}

pub fn creation_problem(server: &GatewayView) -> Option<&'static str> {
    if !server.can_create {
        return Some(AccessProblem::NoAccess.description());
    }
    if let Some(halted) = server.halted {
        return Some(halted.description());
    }
    server.problem.map(|problem| problem.description())
}

pub fn invitation_problem(server: &GatewayView) -> Option<&'static str> {
    creation_problem(server).or_else(|| {
        if !server.registered {
            Some(AccessProblem::NoRegistration.description())
        } else if matches!(server.invite_balance, Some((0, _))) {
            Some(AccessProblem::NoBudget.description())
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn server(id: GatewayId) -> GatewayView {
        GatewayView {
            confirmed: true,
            key: im_core::client::ServerKey([id as u8; 32]),
            alias: None,
            remove_problem: None,
            id,
            name: format!("Server {id}"),
            endpoint: String::new(),
            registered: true,
            can_create: true,
            chat_tokens: 0,
            problem: None,
            halted: None,
            halted_chat: None,
            invite_balance: Some((2, 0)),
            invite_delayed: false,
            self_group: id == 1,
        }
    }

    #[test]
    fn multiple_servers_require_a_choice_despite_the_self_group_marker() {
        let servers = [server(1), server(7)];
        assert_eq!(
            choose(&servers, None).unwrap_err(),
            CHOOSE_SERVER_TEXT
        );
        assert_eq!(choose(&servers, Some(7)).unwrap().id, 7);
    }

    #[test]
    fn a_missing_or_ineligible_choice_never_changes_servers() {
        let mut servers = [server(1), server(7)];
        servers[1].can_create = false;
        assert!(choose(&servers, Some(7)).is_err());
        assert!(choose(&servers, Some(99)).is_err());
        assert_eq!(choose(&servers, None).unwrap().id, 1);
    }

    #[test]
    fn offline_is_a_problem_of_the_selected_server() {
        let mut servers = [server(1), server(7)];
        servers[1].problem = Some(im_core::client::Problem::Unavailable);
        let selected = choose(&servers, Some(7)).unwrap();
        assert_eq!(selected.id, 7);
        assert!(creation_problem(selected).is_some());
    }

    #[test]
    fn enrollment_allows_groups_but_not_server_access_invitations() {
        let mut enrolled = server(7);
        enrolled.registered = false;
        assert_eq!(creation_problem(&enrolled), None);
        assert_eq!(
            invitation_problem(&enrolled),
            Some(AccessProblem::NoRegistration.description())
        );
    }
}
