//! std-only time helpers. All stored timestamps are unix seconds (UTC);
//! a fixed UTC offset (seconds) converts them to local civil time.

use anyhow::{Context, Result, bail};
use std::time::{SystemTime, UNIX_EPOCH};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Days since 1970-01-01 -> (year, month 1-12, day 1-31). Howard Hinnant's algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// (year, month 1-12, day 1-31) -> days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

struct Civil {
    y: i64,
    m: u32,
    d: u32,
    hh: i64,
    mm: i64,
}

fn to_civil(ts: i64, offset: i64) -> Civil {
    let local = ts + offset;
    let (y, m, d) = civil_from_days(local.div_euclid(86_400));
    let sod = local.rem_euclid(86_400);
    Civil { y, m, d, hh: sod / 3600, mm: (sod % 3600) / 60 }
}

/// "Dec 10 2026" — matches the old lisp sheet.
pub fn fmt_date(ts: i64, offset: i64) -> String {
    let c = to_civil(ts, offset);
    format!("{} {:02} {}", MONTHS[(c.m - 1) as usize], c.d, c.y)
}

/// "2026-12-10 14:05" — also the format `edit` accepts for `start`.
pub fn fmt_datetime(ts: i64, offset: i64) -> String {
    let c = to_civil(ts, offset);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", c.y, c.m, c.d, c.hh, c.mm)
}

/// Parse "YYYY-MM-DD HH:MM" in local time.
pub fn parse_datetime(s: &str, offset: i64) -> Result<i64> {
    let err = || format!("expected \"YYYY-MM-DD HH:MM\", got {s:?}");
    let (date, clock) = s.trim().split_once(' ').with_context(err)?;
    let mut dp = date.split('-');
    let y: i64 = dp.next().with_context(err)?.parse().with_context(err)?;
    let m: u32 = dp.next().with_context(err)?.parse().with_context(err)?;
    let d: u32 = dp.next().with_context(err)?.parse().with_context(err)?;
    let (hh, mm) = clock.split_once(':').with_context(err)?;
    let hh: i64 = hh.parse().with_context(err)?;
    let mm: i64 = mm.parse().with_context(err)?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(0..24).contains(&hh) || !(0..60).contains(&mm) {
        bail!(err());
    }
    Ok(days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60 - offset)
}

/// "YYYY-MM" -> [start, end) unix seconds in local time.
pub fn month_range(s: &str, offset: i64) -> Result<(i64, i64)> {
    let err = || format!("expected \"YYYY-MM\", got {s:?}");
    let (y, m) = s.trim().split_once('-').with_context(err)?;
    let y: i64 = y.parse().with_context(err)?;
    let m: u32 = m.parse().with_context(err)?;
    if !(1..=12).contains(&m) {
        bail!(err());
    }
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    Ok((
        days_from_civil(y, m, 1) * 86_400 - offset,
        days_from_civil(ny, nm, 1) * 86_400 - offset,
    ))
}

/// Seconds -> "HH:MM:SS".
pub fn fmt_clock(secs: i64) -> String {
    let s = secs.max(0);
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

/// Seconds -> whole minutes, rounded to nearest.
pub fn whole_minutes(secs: i64) -> i64 {
    (secs + 30).div_euclid(60)
}
