//! Local-time formatting shared by the board file recovery stamp and the text renderings.

pub(crate) fn now_unix() -> i64 {
    // SAFETY: `time` with a null pointer only returns the value.
    unsafe { libc::time(std::ptr::null_mut()) as i64 }
}

fn local_tm(ts: i64) -> libc::tm {
    // SAFETY: `localtime_r` only writes to the locals passed; tm is zero-initialised plain data.
    unsafe {
        let t = ts as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

/// `YYYYmmdd-HHMMSS`
pub(crate) fn local_compact(ts: i64) -> String {
    let tm = local_tm(ts);
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// `YYYY-mm-ddTHH:MM`
pub(crate) fn local_iso_minute(ts: i64) -> String {
    let tm = local_tm(ts);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}
