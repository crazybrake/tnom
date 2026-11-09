//! Opens the real im-gui window (Root, Shell, all views) on a live
//! profile in a headless GPUI app with the Metal renderer, drives it
//! with keys, and saves a PNG of each step.
use gpui::{
    px, size, AnyWindowHandle, AppContext, HeadlessAppContext, Keystroke,
};
use im_app::action::Action;
use im_app::state::Phase;
use im_gui::bridge::Bridge;
use im_gui::platform::{fake::FakePlatform, Platform};
use im_gui::views::{windows, OpenWindow, Root};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use zeroize::Zeroizing;

const PASSWORD: &str = "demo password for im-gui";

struct Run {
    cx: HeadlessAppContext,
    bridge: gpui::Entity<Bridge>,
    out: PathBuf,
}

impl Run {
    fn settle(&mut self, ms: u64) {
        let steps = ms / 20;
        for _ in 0..steps.max(1) {
            let bridge = self.bridge.clone();
            self.cx.update(|cx| {
                bridge.update(cx, |b, cx| {
                    if b.pump() {
                        cx.notify();
                    }
                })
            });
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn keys(&mut self, window: AnyWindowHandle, text: &'static str) {
        for stroke in text.split(' ') {
            let stroke = Keystroke::parse(stroke).unwrap();
            let _ = self.cx.update_window(window, move |_, window, cx| {
                window.dispatch_keystroke(stroke, cx)
            });
            self.settle(100);
        }
    }

    fn click(&mut self, window: AnyWindowHandle, x: f32, y: f32) {
        use gpui::{
            Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
            PlatformInput,
        };
        let at = gpui::point(px(x), px(y));
        let down = PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        let up = PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        for event in [down, up] {
            let _ = self.cx.update_window(window, move |_, window, cx| {
                window.dispatch_event(event, cx)
            });
            self.settle(100);
        }
    }

    fn resize(&mut self, window: AnyWindowHandle, width: f32) {
        let _ = self.cx.update_window(window, |_, window, _| {
            window.resize(size(px(width), px(700.)))
        });
        self.settle(300);
    }

    fn shot(&mut self, window: AnyWindowHandle, name: &str) {
        self.settle(200);
        let path = self.out.join(format!("{name}.png"));
        match self.cx.capture_screenshot(window) {
            Ok(image) => match image.save(&path) {
                Ok(()) => println!("shot {}", path.display()),
                Err(e) => println!("save failed {name}: {e}"),
            },
            Err(e) => println!("render failed {name}: {e}"),
        }
    }

    fn windows(&mut self) -> Vec<AnyWindowHandle> {
        self.cx.update(|cx| cx.windows())
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let profile = PathBuf::from(args.next().expect("profile"));
    let out = PathBuf::from(args.next().expect("out dir"));
    std::fs::create_dir_all(&out).unwrap();
    let text = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text, Arc::new(im_gui::assets::assets()), || {
        gpui_platform::current_headless_renderer()
    });
    let mut bridge = Bridge::new(profile, false).unwrap();
    bridge.session.perform(Action::Unlock {
        password: Zeroizing::new(PASSWORD.to_owned()),
        setup: None,
    });
    let bridge = cx.update(|cx| {
        gpui_component::init(cx);
        im_gui::views::bind_keys(cx);
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        cx.set_global(OpenWindow(Rc::new(move |chat, cx| {
            windows::open_chat_window(&shared, chat, cx)
        })));
        bridge
    });
    let mut run = Run { cx, bridge: bridge.clone(), out };
    for _ in 0..300 {
        run.settle(40);
        let open = run.cx.update(|cx| {
            matches!(bridge.read(cx).session.state.phase, Phase::Open)
        });
        if open {
            break;
        }
    }
    let platform: Arc<dyn Platform> = Arc::new(FakePlatform::new());
    let shared = bridge.clone();
    let main: AnyWindowHandle = run
        .cx
        .open_window(size(px(1100.), px(1000.)), move |window, cx| {
            let root = cx.new(|cx| Root::new(shared, platform, window, cx));
            cx.new(|cx| gpui_component::Root::new(root, window, cx))
        })
        .unwrap()
        .into();
    run.settle(2500);
    run.keys(main, "cmd-3 cmd-i");
    run.shot(main, "group-info-owner");
    run.cx.update(|cx| bridge.update(cx, |b, _| b.session.perform(Action::Quit)));
    run.settle(1500);
}
