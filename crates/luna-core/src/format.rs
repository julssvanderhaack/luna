//! Textos de tamaños y fechas (MOD-30…33).

use crate::i18n::{is_spanish, tr, trf};
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};

/// Formato de fecha (`view/dateFormat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateStyle {
    #[default]
    Relative = 0,
    Local = 1,
    Iso = 2,
}

impl DateStyle {
    pub fn from_index(i: i64) -> DateStyle {
        match i {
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

fn decimal_sep() -> char {
    if is_spanish() {
        ','
    } else {
        '.'
    }
}

/// Tamaño de archivo (MOD-31): «9,96 → 10,0», «999,6 → 1000».
pub fn size(bytes: i64, iec: bool) -> String {
    if bytes < 0 {
        return String::new();
    }
    let base = if iec { 1024.0 } else { 1000.0 };
    let units: [&str; 6] = if iec { ["B", "KiB", "MiB", "GiB", "TiB", "PiB"] } else { ["B", "kB", "MB", "GB", "TB", "PB"] };
    if (bytes as f64) < base {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= base && u < units.len() - 1 {
        v /= base;
        u += 1;
    }
    let s = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    format!("{} {}", s.replace('.', &decimal_sep().to_string()), units[u])
}

/// Tamaño de una carpeta (MOD-30): vacío si se desconoce.
pub fn item_count(n: i64) -> String {
    match n {
        n if n < 0 => String::new(),
        1 => tr("1 elemento"),
        n => trf("%1 elementos", &[&n.to_string()]),
    }
}

fn month(m: u32) -> &'static str {
    let i = (m as usize).saturating_sub(1).min(11);
    if is_spanish() {
        MONTHS_ES[i]
    } else {
        MONTHS_EN[i]
    }
}

fn hm(d: &DateTime<Local>) -> String {
    if is_spanish() {
        format!("{:02}:{:02}", d.hour(), d.minute())
    } else {
        let (pm, h) = d.hour12();
        format!("{}:{:02} {}", h, d.minute(), if pm { "PM" } else { "AM" })
    }
}

/// Fecha de un elemento (MOD-32). `now` se pasa para poder probarlo.
pub fn date_at(secs: i64, style: DateStyle, now: DateTime<Local>) -> String {
    if secs <= 0 {
        return String::new();
    }
    let Some(d) = Local.timestamp_opt(secs, 0).earliest() else { return String::new() };
    match style {
        DateStyle::Iso => d.format("%Y-%m-%d %H:%M").to_string(),
        DateStyle::Local => {
            if is_spanish() {
                format!("{} {} {}, {}", d.day(), month(d.month()), d.year(), hm(&d))
            } else {
                format!("{} {}, {}, {}", month(d.month()), d.day(), d.year(), hm(&d))
            }
        }
        DateStyle::Relative => {
            let today = now.date_naive();
            let day = d.date_naive();
            let diff = (today - day).num_days();
            if diff == 0 {
                trf("hoy, %1", &[&hm(&d)])
            } else if diff == 1 {
                trf("ayer, %1", &[&hm(&d)])
            } else if (2..=6).contains(&diff) {
                let wd = d.weekday().num_days_from_monday() as usize;
                let name = if is_spanish() { DAYS_ES[wd] } else { DAYS_EN[wd] };
                format!("{}, {}", name, hm(&d))
            } else if d.year() == now.year() {
                if is_spanish() {
                    format!("{} {}", d.day(), month(d.month()))
                } else {
                    format!("{} {}", month(d.month()), d.day())
                }
            } else if is_spanish() {
                format!("{} {} {}", d.day(), month(d.month()), d.year())
            } else {
                format!("{} {}, {}", month(d.month()), d.day(), d.year())
            }
        }
    }
}

pub fn date(secs: i64, style: DateStyle) -> String {
    date_at(secs, style, Local::now())
}

/// Cuándo, siempre con la hora: «hoy, 14:05», «ayer, 09:30», «3 mar 2024, 14:05» (STA-06).
pub fn when(secs: i64) -> String {
    when_at(secs, Local::now())
}

fn when_at(secs: i64, now: DateTime<Local>) -> String {
    let day = Local.timestamp_opt(secs, 0).earliest().map(|d| d.date_naive());
    let near = day.is_some_and(|d| (0..=1).contains(&(now.date_naive() - d).num_days()));
    date_at(secs, if near { DateStyle::Relative } else { DateStyle::Local }, now)
}

/// Fecha corta de las tarjetas (`dd/MM/yy`, TIL-03).
pub fn short_date(secs: i64) -> String {
    Local
        .timestamp_opt(secs, 0)
        .earliest()
        .map(|d| d.format("%d/%m/%y").to_string())
        .unwrap_or_default()
}

/// Fecha completa del diálogo de conflicto (`d MMM yyyy HH:mm`, OPS-23).
pub fn long_date(secs: i64) -> String {
    match Local.timestamp_opt(secs, 0).earliest() {
        Some(d) => format!("{} {} {} {:02}:{:02}", d.day(), month(d.month()), d.year(), d.hour(), d.minute()),
        None => String::new(),
    }
}

const LONG_MONTHS_ES: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
const LONG_MONTHS_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Un día, sin la hora: «3 mar 2024».
pub fn day(d: NaiveDate) -> String {
    if is_spanish() {
        format!("{} {} {}", d.day(), month(d.month()), d.year())
    } else {
        format!("{} {}, {}", month(d.month()), d.day(), d.year())
    }
}

/// Con todas sus letras: «jueves, 3 de marzo de 2024, 14:05:09» (PRO-09, PRO-22).
pub fn moment(d: NaiveDateTime, weekday: bool) -> String {
    let (wd, m) = (d.weekday().num_days_from_monday() as usize, d.month0() as usize);
    let (es, (pm, h)) = (is_spanish(), d.hour12());
    let mut out = match (weekday, es) {
        (false, _) => String::new(),
        (true, true) => format!("{}, ", DAYS_ES[wd]),
        (true, false) => format!("{}, ", DAYS_EN[wd]),
    };
    out += &if es {
        format!("{} de {} de {}, {:02}:{:02}:{:02}", d.day(), LONG_MONTHS_ES[m], d.year(), d.hour(), d.minute(), d.second())
    } else {
        format!("{} {}, {}, {}:{:02}:{:02} {}", LONG_MONTHS_EN[m], d.day(), d.year(), h, d.minute(), d.second(), if pm { "PM" } else { "AM" })
    };
    out
}

/// Lo mismo, de una fecha en segundos Unix; vacío si no se sabe.
pub fn moment_at(secs: i64, weekday: bool) -> String {
    let d = (secs > 0).then(|| Local.timestamp_opt(secs, 0).earliest()).flatten();
    d.map(|d| moment(d.naive_local(), weekday)).unwrap_or_default()
}

/// Un número entero con sus puntos: «3.412.345».
pub fn thousands(n: u64) -> String {
    let (digits, sep) = (n.to_string(), if is_spanish() { '.' } else { ',' });
    // En español, los de cuatro cifras van seguidos.
    if is_spanish() && digits.len() == 4 {
        return digits;
    }
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// «%1  ·  %2»: separador de datos (WIN, convenciones).
pub const SEP: &str = "  ·  ";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_31_tamanos() {
        crate::i18n::init("es");
        assert_eq!(size(-1, false), "");
        assert_eq!(size(999, false), "999 B");
        assert_eq!(size(9_960, false), "10,0 kB");
        assert_eq!(size(999_600, false), "1000 kB");
        assert_eq!(size(1_500_000, false), "1,5 MB");
        assert_eq!(size(1_048_576, true), "1,0 MiB");
    }

    #[test]
    fn mod_32_fecha_relativa() {
        crate::i18n::init("es");
        let now = Local.with_ymd_and_hms(2026, 10, 23, 12, 0, 0).unwrap();
        let t = |y, m, d, h, mi| Local.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap().timestamp();
        assert_eq!(date_at(t(2026, 10, 23, 9, 5), DateStyle::Relative, now), "hoy, 09:05");
        assert_eq!(date_at(t(2026, 10, 22, 9, 5), DateStyle::Relative, now), "ayer, 09:05");
        assert_eq!(date_at(t(2026, 10, 17, 9, 5), DateStyle::Relative, now), "sábado, 09:05");
        assert_eq!(date_at(t(2026, 10, 16, 9, 5), DateStyle::Relative, now), "16 oct");
        assert_eq!(date_at(t(2026, 9, 4, 9, 5), DateStyle::Relative, now), "4 sept");
        assert_eq!(date_at(t(2024, 9, 4, 9, 5), DateStyle::Relative, now), "4 sept 2024");
        assert_eq!(date_at(t(2024, 9, 4, 9, 5), DateStyle::Iso, now), "2024-09-04 09:05");
        assert_eq!(date_at(0, DateStyle::Iso, now), "");
        let when = [t(2026, 10, 23, 9, 5), t(2026, 10, 22, 9, 5), t(2026, 10, 21, 9, 5), 0].map(|s| when_at(s, now));
        assert_eq!(when, ["hoy, 09:05", "ayer, 09:05", "21 oct 2026, 09:05", ""]);
    }

    #[test]
    fn pro_09_con_todas_sus_letras() {
        crate::i18n::init("es");
        let d = NaiveDate::from_ymd_opt(2024, 3, 7).unwrap().and_hms_opt(14, 5, 9).unwrap();
        assert_eq!(moment(d, true), "jueves, 7 de marzo de 2024, 14:05:09");
        assert_eq!(moment(d, false), "7 de marzo de 2024, 14:05:09");
        assert_eq!((day(d.date()), moment_at(0, true)), ("7 mar 2024".to_string(), String::new()));
        assert_eq!([0, 999, 1234, 12345, 3412345].map(thousands), ["0", "999", "1234", "12.345", "3.412.345"]);
    }
}
