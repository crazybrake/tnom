//! The server choice belongs to this form, never to the profile.
use super::*;
use im_core::client::GatewayId;

impl NewChat {
    pub(super) fn reset_server(&mut self, cx: &App) {
        self.choosing_server = false;
        self.server = im_app::servers::choose(
            &self.bridge.read(cx).session.state.snapshot.gateways,
            None,
        )
        .ok()
        .map(|server| server.id);
    }

    pub(super) fn creation_server(
        &self,
        cx: &App,
    ) -> Result<GatewayId, &'static str> {
        let server = im_app::servers::choose(
            &self.bridge.read(cx).session.state.snapshot.gateways,
            self.server,
        )?;
        let problem = if self.chatting && self.with_access {
            im_app::servers::invitation_problem(server)
        } else {
            im_app::servers::creation_problem(server)
        };
        if let Some(problem) = problem {
            return Err(problem);
        }
        Ok(server.id)
    }

    pub(super) fn server_picker(
        &self,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut gateways: Vec<_> = self
            .bridge
            .read(cx)
            .session
            .state
            .snapshot
            .gateways
            .iter()
            .collect();
        gateways.sort_by_key(|g| !g.can_create);
        let selected = im_app::servers::choose(
            &self.bridge.read(cx).session.state.snapshot.gateways,
            self.server,
        )
        .ok();
        let selected_id = selected.map(|g| g.id);
        let label = selected
            .map(|g| im_app::text::clean_text(g.display_name()))
            .unwrap_or_else(|| "Choose a server…".into());
        let label: String = if label.chars().count() > 28 {
            format!("{}…", label.chars().take(27).collect::<String>())
        } else {
            label
        };
        let mut section = div()
            .flex()
            .flex_col()
            .gap_2()
            .debug_selector(|| "creation-server-picker".into())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().child("Server"))
                    .child(
                        form_button("creation-server-open", cx)
                            .debug_selector(|| {
                                "creation-server-open".into()
                            })
                            .flex_1()
                            .min_w_0()
                            .label(label)
                            .disabled(self.group_pending)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.choosing_server =
                                        !this.choosing_server;
                                    if this.choosing_server {
                                        window.dismiss_virtual_keyboard();
                                    } else {
                                        this.focus_creation_input(
                                            window, cx,
                                        );
                                    }
                                    cx.notify();
                                },
                            )),
                    ),
            );
        if self.choosing_server {
            let mut rows = div()
                .id("creation-servers")
                .flex()
                .flex_col()
                .gap_2()
                .max_h(px(if compact { 180. } else { 240. }))
                .overflow_y_scroll();
            for server in gateways {
                let id = server.id;
                let name = im_app::text::clean_text(server.display_name());
                let name = if name.chars().count() > 30 {
                    format!(
                        "{}…",
                        name.chars().take(29).collect::<String>()
                    )
                } else {
                    name
                };
                let mut button = form_button(("creation-server", id), cx)
                    .debug_selector(move || {
                        format!("creation-server-{id}")
                    })
                    .w_full()
                    .label(name)
                    .selected(selected_id == Some(id))
                    .disabled(!server.can_create || self.group_pending)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.server = Some(id);
                        this.choosing_server = false;
                        this.title_error = None;
                        this.focus_creation_input(window, cx);
                        cx.notify();
                    }));
                if selected_id == Some(id) {
                    button = button.primary();
                }
                let problem = if self.chatting && self.with_access {
                    im_app::servers::invitation_problem(server)
                } else {
                    im_app::servers::creation_problem(server)
                };
                let endpoint = im_app::text::clean_text(&server.endpoint);
                let chars: Vec<_> = endpoint.chars().collect();
                rows = rows.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(button)
                        .children(chars.chunks(32).map(|line| {
                            div()
                                .text_xs()
                                .child(line.iter().collect::<String>())
                        }))
                        .children(problem.map(|text| {
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(text)
                        })),
                );
            }
            section = section.child(rows);
        }
        if let Err(text) = self.creation_server(cx) {
            if text != im_core::client::CHOOSE_SERVER_TEXT {
                section = section.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .debug_selector(|| "creation-server-reason".into())
                        .child(text),
                );
            }
        }
        section
    }

    fn focus_creation_input(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field =
            if self.chatting { &self.chat_name } else { &self.title };
        field.update(cx, |f, cx| f.focus(window, cx));
        if crate::mobile::is_phone(cx) {
            window.request_virtual_keyboard();
        }
    }

    pub(super) fn group_sync(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.group_pending {
            let result = self
                .bridge
                .read(cx)
                .session
                .state
                .view_in(self.view)
                .group_creation_result
                .clone();
            match result {
                Some(Ok(_)) => self.cancel_group(window, cx),
                Some(Err(message)) => {
                    self.group_pending = false;
                    self.title_error = Some(message);
                }
                None => {}
            }
        }
        cx.notify();
    }
}
