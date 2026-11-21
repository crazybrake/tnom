//! Local date and time of a timestamp in seconds, for the texts of the
//! core and of the clients, so both show the same date.

pub fn local_time(timestamp: u64) -> libc::tm {
    let time = timestamp as libc::time_t;
    // SAFETY: an all-zero tm is valid, and both pointers stay valid here.
    unsafe {
        let mut output: libc::tm = std::mem::zeroed();
        libc::localtime_r(&time, &mut output);
        output
    }
}

/// The local date as `YYYY-MM-DD`.
pub fn day(timestamp: u64) -> String {
    let time = local_time(timestamp);
    format!(
        "{:04}-{:02}-{:02}",
        time.tm_year + 1900,
        time.tm_mon + 1,
        time.tm_mday
    )
}

/// The local time as `HH:MM`.
pub fn clock(timestamp: u64) -> String {
    let time = local_time(timestamp);
    format!("{:02}:{:02}", time.tm_hour, time.tm_min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_has_the_iso_form() {
        let text = day(1_700_000_000);
        let parts: Vec<&str> = text.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [4, 2, 2]
        );
        assert!(text.starts_with("2023-11-1"));
    }

    #[test]
    fn clock_has_hours_and_minutes() {
        let text = clock(1_700_000_000);
        assert_eq!(text.len(), 5);
        assert_eq!(&text[2..3], ":");
        assert!(text.ends_with(":13") || text.ends_with(":43"));
    }
}
