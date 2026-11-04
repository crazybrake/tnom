use anyhow::Result;
use crossterm::{
    cursor::Show,
    event::{
        DisableBracketedPaste, EnableBracketedPaste,
        KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
        PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::{
        disable_raw_mode, enable_raw_mode, supports_keyboard_enhancement,
        EnterAlternateScreen, LeaveAlternateScreen,
    },
};
use std::io::{stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static KEYBOARD: AtomicBool = AtomicBool::new(false);

/// Restores the terminal when it is dropped.
pub struct TerminalGuard;

impl TerminalGuard {
    pub fn start() -> Result<Self> {
        enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        let mut out = stdout();
        execute!(out, EnterAlternateScreen, EnableBracketedPaste)?;
        if supports_keyboard_enhancement().unwrap_or(false) {
            execute!(
                out,
                PushKeyboardEnhancementFlags(
                    KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                )
            )?;
            KEYBOARD.store(true, Ordering::SeqCst);
        }
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

/// Safe to call more than once, and from a panic hook.
pub fn restore_terminal() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut out = stdout();
    if KEYBOARD.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    let _ =
        execute!(out, DisableBracketedPaste, LeaveAlternateScreen, Show);
    let _ = disable_raw_mode();
    let _ = out.flush();
}

/// A report for `--check-terminal`. It starts no screen mode that stays.
pub fn report() -> Result<String> {
    enable_raw_mode()?;
    let keyboard = supports_keyboard_enhancement().unwrap_or(false);
    disable_raw_mode()?;
    let (columns, rows) = crossterm::terminal::size()?;
    let term = std::env::var("TERM").unwrap_or_default();
    let truecolor = std::env::var("COLORTERM").unwrap_or_default();
    let term = im_app::text::clean_text(&term);
    let truecolor = im_app::text::clean_text(&truecolor);
    Ok(format!(
        "kitty-keyboard: {}\n\
         bracketed-paste: requested at start\n\
         color: TERM={term} COLORTERM={truecolor}\n\
         size: {columns}x{rows}\n\
         verification: {}\n",
        if keyboard { "yes" } else { "no; use Ctrl-J for a new line" },
        crate::view::start_view_here().name(),
    ))
}
