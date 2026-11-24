#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("tnom-gui needs macOS");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() {
    mac::run().exit();
}

#[cfg(target_os = "macos")]
mod mac {
    use clap::{Command, CommandFactory, Parser};
    use gpui::{
        actions, point, px, size, App, AppContext, Bounds, Entity, Global,
        KeyBinding, QuitMode, WindowBounds, WindowOptions,
    };
    use im_cli::{
        init_logs, parse_args, print_meta, CommonArgs, Exit, VERSION,
    };
    use im_core::paths::{
        client_profile, ensure_parent, Env, ProfileError,
    };
    use im_core::{brand, vault::harden_process};
    use im_gui::model::settings::{
        place_on_screen, GuiSettings, WindowPlace, MIN_HEIGHT, MIN_WIDTH,
    };
    use im_gui::platform::{app_name, macos::MacPlatform, Platform};
    use im_gui::views::{windows, OpenWindow};
    use im_gui::{bridge::Bridge, views::Root};
    use std::ffi::OsString;
    use std::io::IsTerminal;
    use std::rc::Rc;
    use std::sync::Arc;

    const PUMP: std::time::Duration = std::time::Duration::from_millis(16);

    actions!(im_gui, [Quit]);

    /// Trust No One Messenger: the graphical client
    #[derive(Parser, Debug)]
    #[command(name = brand::GUI_NAME, version = VERSION)]
    struct Cli {
        /// Profile name or path
        #[arg(
            short,
            long,
            env = brand::PROFILE_ENV,
            value_name = "NAME-OR-PATH",
            hide_env_values = true
        )]
        profile: Option<OsString>,
        /// Enable debug mode
        #[arg(long)]
        debug: bool,
        /// Print the number of fonts and exit
        #[arg(long, hide = true)]
        check_fonts: bool,
        #[command(flatten)]
        common: CommonArgs,
    }

    const NO_FONTS: &str =
        "tnom-gui cannot find any font; it was built without font support";

    /// Returns the font count, or an error text when there is no font.
    /// Without the `font-kit` feature GPUI draws no text at all.
    fn font_count(cx: &App) -> Result<usize, &'static str> {
        match cx.text_system().all_font_names().len() {
            0 => Err(NO_FONTS),
            count => Ok(count),
        }
    }

    // runs the real macOS text system, without a window.
    fn check_fonts() -> Exit {
        let app = gpui_platform::headless();
        app.run(|cx: &mut App| match font_count(cx) {
            Ok(count) => {
                println!("fonts: {count}");
                cx.quit();
            }
            Err(text) => {
                eprintln!("{text}");
                std::process::exit(Exit::Internal as i32);
            }
        });
        Exit::Ok
    }

    fn command() -> Command {
        Cli::command()
    }

    pub fn run() -> Exit {
        let env = Env::current();
        let cli: Cli = parse_args(command());
        if print_meta(&cli.common, command()) {
            return Exit::Ok;
        }
        if cli.check_fonts {
            return check_fonts();
        }
        let profile = match client_profile(cli.profile.as_deref(), &env) {
            Ok(profile) => profile,
            Err(ProfileError::MissingHome) => {
                eprintln!(
                    "HOME is not set; set HOME or use --profile PATH"
                );
                return Exit::Config;
            }
            Err(ProfileError::BadName) => {
                eprintln!("Invalid profile name");
                return Exit::Usage;
            }
        };
        let stderr_free = !std::io::stderr().is_terminal();
        let _logs =
            match init_logs(&cli.common, brand::LOG_ENV, stderr_free) {
                Ok(guard) => guard,
                Err(exit) => {
                    eprintln!("The log file could not open");
                    return exit;
                }
            };
        // GPUI writes its warnings with the log crate
        let _ = tracing_log::LogTracer::init();
        if harden_process().is_err() {
            eprintln!("Process protection could not start");
            return Exit::Internal;
        }
        if ensure_parent(&profile).is_err() {
            eprintln!("The profile directory could not be created");
            return Exit::NoPermission;
        }
        let bridge = match Bridge::new(profile, cli.debug) {
            Ok(bridge) => bridge,
            Err(_) => {
                eprintln!("Client failed; check the profile");
                return Exit::Internal;
            }
        };
        start(bridge);
        Exit::Ok
    }

    // the bridge entity lives at app level, so a closed window does
    // not stop the session; the Dock click opens a new window.
    struct SharedBridge(Entity<Bridge>, Arc<dyn Platform>);
    impl Global for SharedBridge {}

    fn open_main_window(cx: &mut App) {
        let shared = cx.global::<SharedBridge>();
        let (bridge, platform) = (shared.0.clone(), shared.1.clone());
        let profile = bridge.read(cx).session.state.path.clone();
        let saved = GuiSettings::load(&profile).window;
        let screens: Vec<WindowPlace> = cx
            .displays()
            .iter()
            .map(|display| {
                let b = display.bounds();
                WindowPlace {
                    x: f32::from(b.origin.x),
                    y: f32::from(b.origin.y),
                    width: f32::from(b.size.width),
                    height: f32::from(b.size.height),
                }
            })
            .collect();
        let bounds = match saved.and_then(|p| place_on_screen(p, &screens))
        {
            Some(p) => Bounds::new(
                point(px(p.x), px(p.y)),
                size(px(p.width), px(p.height)),
            ),
            None => Bounds::centered(None, size(px(900.), px(600.)), cx),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some(app_name(&profile).into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let root =
                cx.new(|cx| Root::new(bridge, platform, window, cx));
            cx.new(|cx| gpui_component::Root::new(root, window, cx))
        });
        if opened.is_err() {
            eprintln!("The window could not open");
        }
        cx.activate(true);
    }

    fn start(bridge: Bridge) {
        let app = gpui_platform::application()
            .with_assets(im_gui::assets::assets())
            .with_quit_mode(QuitMode::Explicit);
        // the Dock click opens the main window when only chat windows
        // or no windows are open.
        app.on_reopen(|cx| {
            if cx.windows().len() <= windows::count(cx) {
                open_main_window(cx);
            }
        });
        app.run(move |cx: &mut App| {
            if let Err(text) = font_count(cx) {
                eprintln!("{text}");
                tracing::error!("{text}");
                std::process::exit(Exit::Internal as i32);
            }
            gpui_component::init(cx);
            im_gui::views::bind_keys(cx);
            let name = app_name(&bridge.session.state.path);
            im_gui::platform::macos::set_identity(&name);
            im_gui::platform::macos::set_menus(
                cx,
                &name,
                &im_gui::views::about_title(),
                im_gui::views::ShowAbout,
                im_gui::views::ShowDevices,
                im_gui::views::ShowEmoji,
                Quit,
            );
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
            let bridge = cx.new(|_| bridge);
            let platform: Arc<dyn Platform> = Arc::new(MacPlatform);
            cx.set_global(SharedBridge(bridge.clone(), platform));
            let shared = bridge.clone();
            cx.set_global(OpenWindow(Rc::new(move |chat, cx| {
                windows::open_chat_window(&shared, chat, cx)
            })));
            cx.spawn(async move |cx| loop {
                cx.background_executor().timer(PUMP).await;
                bridge.update(cx, |bridge, cx| {
                    if bridge.pump() {
                        cx.notify();
                    }
                });
            })
            .detach();
            open_main_window(cx);
        });
    }
}
