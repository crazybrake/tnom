//! The search bar above the feed. Enter searches, Up and Down go to
//! the older and newer hit, Esc closes the bar.
use super::perform_in;
use crate::bridge::Bridge;
use gpui::{
    div, AppContext, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, ParentElement, Render, Styled, Subscription, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{
    Escape, Input, InputEvent, InputState, MoveDown, MoveUp,
};
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_app::view::ViewId;

/// The bar closed; the chat screen gives the focus to the composer.
pub struct Closed;

pub struct SearchBar {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) open: bool,
    pub(crate) input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Closed> for SearchBar {}

impl SearchBar {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search in the chat")
        });
        let subscriptions = vec![
            cx.observe(&bridge, |_, _, cx| cx.notify()),
            cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.enter(cx)
                }
            }),
        ];
        Self {
            bridge,
            view,
            open: false,
            input,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn show(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = true;
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    // The first Enter searches; Enter for the same text goes to the
    // next older hit, as Up does.
    pub(crate) fn enter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        if query.trim().is_empty() {
            return;
        }
        let state = &self.bridge.read(cx).session.state;
        let same = state
            .view_in(self.view)
            .search
            .as_ref()
            .is_some_and(|s| s.query == query);
        let action = if same {
            Action::SearchPrevious
        } else {
            Action::Search(query)
        };
        perform_in(&self.bridge, self.view, action, cx);
    }

    fn step(&mut self, older: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self
            .bridge
            .read(cx)
            .session
            .state
            .view_in(self.view)
            .search
            .is_none()
        {
            return;
        }
        let action = if older {
            Action::SearchPrevious
        } else {
            Action::SearchNext
        };
        perform_in(&self.bridge, self.view, action, cx);
    }

    pub(crate) fn close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.open = false;
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        perform_in(&self.bridge, self.view, Action::ClosePanel, cx);
        cx.emit(Closed);
        cx.notify();
    }
}

impl Render for SearchBar {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let state = &self.bridge.read(cx).session.state;
        let count = match &state.view_in(self.view).search {
            Some(found) => {
                format!("{} of {}", found.current + 1, found.hits.len())
            }
            None => String::new(),
        };
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .py_1()
            .border_b_1()
            .border_color(border)
            .capture_action(
                cx.listener(|this, _: &MoveUp, _, cx| this.step(true, cx)),
            )
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.step(false, cx)
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close(window, cx)
            }))
            .child(div().flex_1().child(Input::new(&self.input)))
            .child(div().text_sm().text_color(muted).child(count))
            .child(
                Button::new("close-search")
                    .ghost()
                    .label("Done")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close(window, cx)
                    })),
            )
            .into_any_element()
    }
}
