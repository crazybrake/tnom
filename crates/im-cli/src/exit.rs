/// Exit codes from `sysexits.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Ok = 0,
    Usage = 64,
    Unavailable = 69,
    Internal = 70,
    NoPermission = 77,
    Config = 78,
    /// Ctrl-C, as a shell reports SIGINT.
    Interrupted = 130,
}

impl Exit {
    pub fn exit(self) -> ! {
        std::process::exit(self as i32)
    }
}
