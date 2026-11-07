#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("im-gui needs macOS");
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
        actions, px, size, App, AppContext, Bounds, Entity, Global,
        KeyBinding, QuitMode, WindowBounds, WindowOptions,
    };
    use im_cli::{
        init_logs, parse_args, print_meta, CommonArgs, Exit, VERSION,
    };
    use im_core::paths::{
        client_profile, ensure_parent, Env, ProfileError,
    };
    use im_core::{brand, vault::harden_process};
    use im_gui::platform::{macos::MacPlatform, Platform};
    use im_gui::{bridge::Bridge, views::Root};
    use std::ffi::OsString;
    use std::io::IsTerminal;
    use std::sync::Arc;

    const PUMP: std::time::Duration = std::time::Duration::from_millis(16);

    actions!(im_gui, [Quit]);

    /// Private messenger graphical client
    #[derive(Parser, Debug)]
    #[command(name = "im-gui", version = VERSION)]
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
        #[command(flatten)]
        common: CommonArgs,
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
        let bounds = Bounds::centered(None, size(px(900.), px(600.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("im".into()),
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
            .with_quit_mode(QuitMode::Explicit);
        app.on_reopen(|cx| {
            if cx.windows().is_empty() {
                open_main_window(cx);
            }
        });
        app.run(move |cx: &mut App| {
            gpui_component::init(cx);
            im_gui::views::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
            let bridge = cx.new(|_| bridge);
            let platform: Arc<dyn Platform> = Arc::new(MacPlatform);
            cx.set_global(SharedBridge(bridge.clone(), platform));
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
