//! Local time.

/// (year, month, day, hour, minute, second) in the user's time zone.
pub fn local_now() -> (u16, u16, u16, u16, u16, u16) {
    // SAFETY: time(NULL) has no pointer argument; localtime_r writes into the zeroed local struct and is thread-safe.
    let tm = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return (1970, 1, 1, 0, 0, 0);
        }
        tm
    };
    (
        (tm.tm_year + 1900) as u16,
        (tm.tm_mon + 1) as u16,
        tm.tm_mday as u16,
        tm.tm_hour as u16,
        tm.tm_min as u16,
        tm.tm_sec as u16,
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_time_is_plausible() {
        let (y, mo, d, h, mi, s) = super::local_now();
        assert!(y >= 2026 && (1..=12).contains(&mo) && (1..=31).contains(&d));
        assert!(h < 24 && mi < 60 && s < 61);
    }
}
