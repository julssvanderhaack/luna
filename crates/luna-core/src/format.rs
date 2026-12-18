//! The texts of the Size and Modified columns (MOD-30 to MOD-32).

use crate::i18n::{tr, Lang};
use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};

/// A file's size (MOD-31). Base 1000, or 1024 with `iec`; one decimal below
/// 10, none from there; the decimal mark of the language.
pub fn size(bytes: u64, iec: bool, lang: Lang) -> String {
    const SI: [&str; 6] = ["B", "kB", "MB", "GB", "TB", "PB"];
    const IEC: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let base = if iec { 1024.0 } else { 1000.0 };
    let units = if iec { IEC } else { SI };
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= base && u < 5 {
        v /= base;
        u += 1;
    }
    if u == 0 {
        return format!("{bytes} B");
    }
    let number = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    let number = if lang == Lang::Es { number.replace('.', ",") } else { number };
    format!("{number} {}", units[u])
}

/// A folder's size: how many items it has (MOD-30). Empty while unknown.
pub fn item_count(count: Option<u64>, lang: Lang) -> String {
    match count {
        None => String::new(),
        Some(1) => tr(lang, "1 elemento").to_string(),
        Some(n) => format!("{n} {}", tr(lang, "elementos")),
    }
}

/// Permissions as Luna shows them (MOD-34): `l`, `d` or `-`, then `rwx`
/// three times, with `s`/`S` and `t`/`T` for setuid, setgid and sticky.
/// Empty where the system has no such bits.
pub fn permissions(mode: u32, is_link: bool, is_dir: bool) -> String {
    if mode == 0 {
        return String::new();
    }
    let mut s = String::with_capacity(10);
    s.push(if is_link {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    });
    for (shift, special, low, up) in [(6, 0o4000, 's', 'S'), (3, 0o2000, 's', 'S'), (0, 0o1000, 't', 'T')] {
        let bits = mode >> shift;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        let x = bits & 1 != 0;
        s.push(match (mode & special != 0, x) {
            (true, true) => low,
            (true, false) => up,
            (false, true) => 'x',
            (false, false) => '-',
        });
    }
    s
}

/// `view/dateFormat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateStyle {
    Relative,
    Local,
    Iso,
}

impl DateStyle {
    pub fn from_setting(v: i64) -> DateStyle {
        match v {
            1 => DateStyle::Local,
            2 => DateStyle::Iso,
            _ => DateStyle::Relative,
        }
    }
}

const MONTHS_ES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
const MONTHS_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAYS_ES: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const DAYS_EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// A modification date (MOD-32), in the local time zone.
pub fn date(secs: i64, style: DateStyle, lang: Lang) -> String {
    if secs <= 0 {
        return String::new();
    }
    match Local.timestamp_opt(secs, 0).single() {
        Some(when) => date_at(when, Local::now(), style, lang),
        None => String::new(),
    }
}

/// OPS-23: `d MMM yyyy HH:mm`, with the month in Luna's language.
pub fn date_full(secs: i64, lang: Lang) -> String {
    match Local.timestamp_opt(secs, 0).single() {
        Some(when) if secs > 0 => date_full_at(when, lang),
        _ => String::new(),
    }
}

pub fn date_full_at<Tz: TimeZone>(when: DateTime<Tz>, lang: Lang) -> String {
    let month = if lang == Lang::Es { MONTHS_ES } else { MONTHS_EN }[when.month0() as usize];
    format!("{} {month} {} {:02}:{:02}", when.day(), when.year(), when.hour(), when.minute())
}

/// PRO-09: `dddd, d 'de' MMMM 'de' yyyy, HH:mm:ss` (in English `dddd,
/// MMMM d, yyyy, h:mm:ss AP`), in the local time zone; empty when unknown.
pub fn date_long(secs: i64, lang: Lang) -> String {
    match Local.timestamp_opt(secs, 0).single() {
        Some(when) if secs > 0 => date_long_at(when, lang),
        _ => String::new(),
    }
}

pub fn date_long_at<Tz: TimeZone>(when: DateTime<Tz>, lang: Lang) -> String {
    let day = when.weekday().num_days_from_monday() as usize;
    let month = when.month0() as usize;
    if lang == Lang::Es {
        format!(
            "{}, {} de {} de {}, {:02}:{:02}:{:02}",
            DAYS_ES[day],
            when.day(),
            LONG_MONTHS_ES[month],
            when.year(),
            when.hour(),
            when.minute(),
            when.second()
        )
    } else {
        let (pm, h) = when.hour12();
        format!(
            "{}, {} {}, {}, {h}:{:02}:{:02} {}",
            DAYS_EN[day],
            LONG_MONTHS_EN[month],
            when.day(),
            when.year(),
            when.minute(),
            when.second(),
            if pm { "PM" } else { "AM" }
        )
    }
}

const LONG_MONTHS_ES: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
const LONG_MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The same, with «now» given: what the tests use.
pub fn date_at<Tz: TimeZone>(when: DateTime<Tz>, now: DateTime<Tz>, style: DateStyle, lang: Lang) -> String {
    let es = lang == Lang::Es;
    let month = if es { MONTHS_ES } else { MONTHS_EN }[when.month0() as usize];
    let clock = if es {
        format!("{:02}:{:02}", when.hour(), when.minute())
    } else {
        let (pm, h) = when.hour12();
        format!("{h}:{:02} {}", when.minute(), if pm { "PM" } else { "AM" })
    };
    let (d, y) = (when.day(), when.year());
    match style {
        DateStyle::Iso => return format!("{y:04}-{:02}-{d:02} {:02}:{:02}", when.month(), when.hour(), when.minute()),
        DateStyle::Local => {
            return if es {
                format!("{d} {month} {y}, {clock}")
            } else {
                format!("{month} {d}, {y}, {clock}")
            };
        }
        DateStyle::Relative => {}
    }
    let days_ago = now.date_naive().signed_duration_since(when.date_naive()).num_days();
    if days_ago == 0 {
        format!("{}, {clock}", tr(lang, "hoy"))
    } else if days_ago == 1 {
        format!("{}, {clock}", tr(lang, "ayer"))
    } else if (2..7).contains(&days_ago) {
        let day = if es { DAYS_ES } else { DAYS_EN }[when.weekday().num_days_from_monday() as usize];
        format!("{day}, {clock}")
    } else if y == now.year() {
        if es {
            format!("{d} {month}")
        } else {
            format!("{month} {d}")
        }
    } else if es {
        format!("{d} {month} {y}")
    } else {
        format!("{month} {d}, {y}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn mod_31_sizes() {
        assert_eq!(size(0, false, Lang::Es), "0 B");
        assert_eq!(size(999, false, Lang::Es), "999 B");
        assert_eq!(size(1000, false, Lang::Es), "1,0 kB");
        assert_eq!(size(9_960, false, Lang::Es), "10,0 kB");
        assert_eq!(size(999_600, false, Lang::Es), "1000 kB");
        assert_eq!(size(1_500_000, false, Lang::En), "1.5 MB");
        assert_eq!(size(1023, true, Lang::Es), "1023 B");
        assert_eq!(size(1024, true, Lang::Es), "1,0 KiB");
        assert_eq!(size(25 * 1024 * 1024, true, Lang::Es), "25 MiB");
        // Beyond PB it stays in PB.
        assert_eq!(size(5_000_000_000_000_000_000, false, Lang::Es), "5000 PB");
    }

    #[test]
    fn mod_34_permissions() {
        assert_eq!(permissions(0o100644, false, false), "-rw-r--r--");
        assert_eq!(permissions(0o040755, false, true), "drwxr-xr-x");
        assert_eq!(permissions(0o040755, true, true), "lrwxr-xr-x");
        assert_eq!(permissions(0o104755, false, false), "-rwsr-xr-x");
        assert_eq!(permissions(0o102644, false, false), "-rw-r-Sr--");
        assert_eq!(permissions(0o041777, false, true), "drwxrwxrwt");
        assert_eq!(permissions(0o041776, false, true), "drwxrwxrwT");
        assert_eq!(permissions(0, false, false), "");
    }

    #[test]
    fn mod_30_item_counts() {
        assert_eq!(item_count(None, Lang::Es), "");
        assert_eq!(item_count(Some(0), Lang::Es), "0 elementos");
        assert_eq!(item_count(Some(1), Lang::Es), "1 elemento");
        assert_eq!(item_count(Some(12), Lang::En), "12 items");
    }

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    #[test]
    fn mod_32_relative_dates() {
        let now = at(2026, 12, 18, 12, 0); // a Friday
        let rel = |when, lang| date_at(when, now, DateStyle::Relative, lang);
        assert_eq!(rel(at(2026, 12, 18, 9, 5), Lang::Es), "hoy, 09:05");
        assert_eq!(rel(at(2026, 12, 18, 23, 0), Lang::Es), "hoy, 23:00"); // later today
        assert_eq!(rel(at(2026, 12, 17, 21, 30), Lang::Es), "ayer, 21:30");
        assert_eq!(rel(at(2026, 12, 11, 9, 5), Lang::Es), "11 dic"); // 7 days ago: no longer a weekday
        assert_eq!(rel(at(2026, 12, 12, 9, 5), Lang::Es), "sábado, 09:05");
        assert_eq!(rel(at(2026, 9, 4, 9, 5), Lang::Es), "4 sept");
        assert_eq!(rel(at(2025, 9, 4, 9, 5), Lang::Es), "4 sept 2025");
        assert_eq!(rel(at(2026, 12, 25, 9, 5), Lang::Es), "25 dic"); // in the future
        assert_eq!(rel(at(2026, 12, 18, 9, 5), Lang::En), "today, 9:05 AM");
        assert_eq!(rel(at(2026, 12, 12, 15, 5), Lang::En), "Saturday, 3:05 PM");
        assert_eq!(rel(at(2026, 9, 4, 9, 5), Lang::En), "Sep 4");
        assert_eq!(rel(at(2025, 9, 4, 9, 5), Lang::En), "Sep 4, 2025");
    }

    #[test]
    fn mod_32_fixed_dates() {
        let now = at(2026, 12, 18, 12, 0);
        let when = at(2026, 9, 4, 9, 5);
        assert_eq!(date_at(when, now, DateStyle::Local, Lang::Es), "4 sept 2026, 09:05");
        assert_eq!(date_at(when, now, DateStyle::Local, Lang::En), "Sep 4, 2026, 9:05 AM");
        assert_eq!(date_at(when, now, DateStyle::Iso, Lang::Es), "2026-09-04 09:05");
        assert_eq!(date(0, DateStyle::Iso, Lang::Es), "");
    }

    #[test]
    fn pro_09_long_dates() {
        let when = at(2026, 12, 18, 14, 3);
        assert_eq!(date_long_at(when, Lang::Es), "viernes, 18 de diciembre de 2026, 14:03:00");
        assert_eq!(date_long_at(when, Lang::En), "Friday, December 18, 2026, 2:03:00 PM");
        assert_eq!(date_long(0, Lang::Es), "");
    }
}
