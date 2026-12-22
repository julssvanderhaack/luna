//! Orden, filtros y grupos de lo que se ve (MOD-42…49, GRP-01…04).

use crate::collate::fold;
use crate::entry::Entry;
use crate::mime::{class_of, FileClass};
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortColumn {
    #[default]
    Name = 0,
    Size = 1,
    Type = 2,
    Modified = 3,
    /// En Windows: atributos.
    Attributes = 4,
    Location = 5,
}

impl SortColumn {
    pub fn from_index(i: i64) -> SortColumn {
        match i {
            1 => SortColumn::Size,
            2 => SortColumn::Type,
            3 => SortColumn::Modified,
            4 => SortColumn::Attributes,
            5 => SortColumn::Location,
            _ => SortColumn::Name,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GroupBy {
    #[default]
    None = 0,
    Type = 1,
    Date = 2,
}

impl GroupBy {
    pub fn from_index(i: i64) -> GroupBy {
        match i {
            1 => GroupBy::Type,
            2 => GroupBy::Date,
            _ => GroupBy::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortSpec {
    pub column: SortColumn,
    pub descending: bool,
    pub folders_first: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        SortSpec { column: SortColumn::Name, descending: false, folders_first: true }
    }
}

/// Grupo de un elemento: (orden del grupo, nombre del grupo). El nombre está en español.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupKey {
    pub order: i64,
    pub label: String,
}

/// Límites de fecha del agrupado por fecha, calculados una vez (GRP-03).
#[derive(Debug, Clone, Copy)]
pub struct DateBounds {
    today: i64,
    yesterday: i64,
    week: i64,
    month: i64,
    year: i64,
}

fn local_midnight(d: NaiveDate) -> i64 {
    Local
        .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
        .earliest()
        .map(|t| t.timestamp())
        .unwrap_or(0)
}

impl DateBounds {
    pub fn now() -> DateBounds {
        let today = Local::now().date_naive();
        // Por días del calendario, no restando 86 400 s (corrige el desvío con cambio de hora).
        DateBounds {
            today: local_midnight(today),
            yesterday: local_midnight(today.pred_opt().unwrap_or(today)),
            week: local_midnight(today - chrono::Days::new(6)),
            month: local_midnight(today.with_day(1).unwrap_or(today)),
            year: local_midnight(NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(today)),
        }
    }
}

pub fn group_of(e: &Entry, by: GroupBy, b: &DateBounds) -> GroupKey {
    match by {
        GroupBy::None => GroupKey { order: 0, label: String::new() },
        GroupBy::Type => {
            let c = if e.is_dir { FileClass::Folder } else { class_of(e.mime) };
            GroupKey { order: c as i64, label: c.label().to_string() }
        }
        GroupBy::Date => {
            let t = e.mtime;
            let (order, label) = if t >= b.today {
                (0, "Hoy".to_string())
            } else if t >= b.yesterday {
                (1, "Ayer".to_string())
            } else if t >= b.week {
                (2, "Esta semana".to_string())
            } else if t >= b.month {
                (3, "Este mes".to_string())
            } else if t >= b.year {
                (4, "Este año".to_string())
            } else if t > 0 {
                let y = Local.timestamp_opt(t, 0).earliest().map(|d| d.year()).unwrap_or(1970);
                if y >= 1970 {
                    (10_000 - y as i64 + 10, y.to_string())
                } else {
                    (20_000, "Sin fecha".to_string())
                }
            } else {
                (20_000, "Sin fecha".to_string())
            };
            GroupKey { order, label }
        }
    }
}

/// Compara dos elementos (MOD-42, MOD-43). `type_desc` da la descripción del tipo.
pub fn compare(a: &Entry, b: &Entry, spec: &SortSpec, type_desc: &dyn Fn(&Entry) -> String) -> Ordering {
    if spec.folders_first && a.is_dir != b.is_dir {
        return if a.is_dir { Ordering::Less } else { Ordering::Greater };
    }
    let col = match spec.column {
        SortColumn::Name => Ordering::Equal,
        SortColumn::Size => {
            let bytes = |e: &Entry| e.occupied.map_or(e.size, |b| i64::try_from(b).unwrap_or(i64::MAX));
            bytes(a).cmp(&bytes(b))
        }
        SortColumn::Modified => a.mtime.cmp(&b.mtime),
        SortColumn::Type => {
            let (x, y) = (type_desc(a), type_desc(b));
            crate::collate::sort_key(&x, crate::i18n::is_spanish()).cmp(&crate::collate::sort_key(&y, crate::i18n::is_spanish()))
        }
        SortColumn::Attributes => attr_rank(a).cmp(&attr_rank(b)),
        SortColumn::Location => {
            let x = a.location.as_ref().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
            let y = b.location.as_ref().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
            x.cmp(&y)
        }
    };
    let o = col.then_with(|| a.key.cmp(&b.key));
    if spec.descending {
        o.reverse()
    } else {
        o
    }
}

fn attr_rank(e: &Entry) -> u8 {
    (e.readonly as u8) | ((e.hidden as u8) << 1) | ((e.system as u8) << 2)
}

/// Límite de fecha (MOD-47): 0 cualquiera, 1 hoy, 2 7 días, 3 30 días, 4 este año.
/// Los días son de calendario a la misma hora (como en `luna-rust`), no 7×24 h:
/// el cambio de hora no mueve el corte.
pub fn date_limit(kind: u8, now: i64) -> Option<i64> {
    let today = Local::now().date_naive();
    let back = |days: u64| {
        Local
            .timestamp_opt(now, 0)
            .single()
            .and_then(|t| t.checked_sub_days(chrono::Days::new(days)))
            .map(|t| t.timestamp())
            .unwrap_or(now - (days as i64) * 86_400)
    };
    match kind {
        1 => Some(local_midnight(today)),
        2 => Some(back(7)),
        3 => Some(back(30)),
        4 => Some(local_midnight(NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(today))),
        _ => None,
    }
}

/// Límite de tamaño (MOD-48): 1 < 1 MB, 2 > 1 MB, 3 > 100 MB, 4 > 1 GB.
pub fn size_ok(kind: u8, e: &Entry) -> bool {
    size_accepts(kind, e.is_dir, e.size)
}

/// Lo mismo, para lo que no es un `Entry` (los resultados del panel Buscar).
pub fn size_accepts(kind: u8, is_dir: bool, size: i64) -> bool {
    const MB: i64 = 1_048_576;
    match kind {
        0 => true,
        _ if is_dir => false,
        1 => size < MB,
        2 => size > MB,
        3 => size > 100 * MB,
        4 => size > 1024 * MB,
        _ => true,
    }
}

/// Qué se muestra (MOD-45…49).
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub show_hidden: bool,
    pub show_system: bool,
    /// Filtro rápido, ya plegado (sin mayúsculas ni tildes, FALLO-40).
    pub text_folded: String,
    pub date_kind: u8,
    pub size_kind: u8,
}

impl Filter {
    pub fn set_text(&mut self, t: &str) {
        self.text_folded = fold(t);
    }

    pub fn accepts(&self, e: &Entry, date_min: Option<i64>) -> bool {
        if e.hidden && !self.show_hidden {
            return false;
        }
        if e.hidden && e.system && !self.show_system {
            return false;
        }
        if !self.text_folded.is_empty() && !fold(&e.display).contains(&self.text_folded) {
            return false;
        }
        if let Some(min) = date_min {
            if e.mtime < min {
                return false;
            }
        }
        size_ok(self.size_kind, e)
    }

    pub fn is_narrowing(&self) -> bool {
        !self.text_folded.is_empty() || self.date_kind != 0 || self.size_kind != 0
    }
}

/// Índices de `entries` visibles, ordenados, con su grupo.
pub fn arrange(
    entries: &[Entry],
    filter: &Filter,
    spec: &SortSpec,
    group: GroupBy,
    type_desc: &dyn Fn(&Entry) -> String,
) -> Vec<(usize, GroupKey)> {
    let now = chrono::Utc::now().timestamp();
    let date_min = date_limit(filter.date_kind, now);
    let bounds = DateBounds::now();
    let mut v: Vec<(usize, GroupKey)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| filter.accepts(e, date_min))
        .map(|(i, e)| (i, group_of(e, group, &bounds)))
        .collect();
    // Los grupos no se invierten en descendente (MOD-42, GRP-04). Orden estable (MOD-41).
    v.sort_by(|(ia, ga), (ib, gb)| ga.order.cmp(&gb.order).then_with(|| compare(&entries[*ia], &entries[*ib], spec, type_desc)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn e(name: &str, dir: bool, size: i64, mtime: i64) -> Entry {
        let mut x = Entry::broken(name.into(), PathBuf::from(name));
        x.broken = false;
        x.is_dir = dir;
        x.size = size;
        x.mtime = mtime;
        x.mime = if dir { crate::mime::DIRECTORY } else { crate::mime::from_name(name) };
        x
    }

    #[test]
    fn mod_42_carpetas_arriba_en_descendente() {
        let v = vec![e("b.txt", false, 5, 0), e("z", true, 1, 0), e("a.txt", false, 9, 0)];
        let spec = SortSpec { column: SortColumn::Name, descending: true, folders_first: true };
        let r = arrange(&v, &Filter::default(), &spec, GroupBy::None, &|_| String::new());
        let names: Vec<&str> = r.iter().map(|(i, _)| v[*i].display.as_str()).collect();
        assert_eq!(names, ["z", "b.txt", "a.txt"]);
    }

    #[test]
    fn mod_47_los_dias_son_de_calendario() {
        let now = Local.with_ymd_and_hms(2024, 4, 1, 12, 0, 0).earliest().unwrap().timestamp();
        let cut = date_limit(2, now).unwrap();
        let got = Local.timestamp_opt(cut, 0).single().unwrap().naive_local();
        let want = NaiveDate::from_ymd_opt(2024, 3, 25).unwrap().and_hms_opt(12, 0, 0).unwrap();
        assert_eq!(got, want);
    }

    #[test]
    fn fallo_40_filtro_sin_tildes() {
        let mut f = Filter::default();
        f.set_text("musica");
        assert!(f.accepts(&e("Música", true, 0, 0), None));
        f.set_text("MÚSICA");
        assert!(f.accepts(&e("musica.mp3", false, 0, 0), None));
    }

    #[test]
    fn mod_48_limite_tamano_oculta_carpetas() {
        assert!(!size_ok(1, &e("c", true, 0, 0)));
        assert!(size_ok(2, &e("x", false, 2_000_000, 0)));
        assert!(!size_ok(2, &e("x", false, 1_048_576, 0)));
    }

    #[test]
    fn grp_10_grupos() {
        let now = chrono::Utc::now().timestamp();
        let y2001 = chrono::Utc.with_ymd_and_hms(2001, 6, 1, 12, 0, 0).unwrap().timestamp();
        let v = vec![e("c", true, 0, now), e("a.png", false, 1, now), e("n.txt", false, 1, now), e("v.txt", false, 1, y2001)];
        let s = SortSpec::default();
        let by_type = arrange(&v, &Filter::default(), &s, GroupBy::Type, &|_| String::new());
        let mut g: Vec<_> = by_type.iter().map(|(_, g)| g.label.clone()).collect();
        g.dedup();
        assert_eq!(g.len(), 3);
        let by_date = arrange(&v, &Filter::default(), &s, GroupBy::Date, &|_| String::new());
        let mut g: Vec<_> = by_date.iter().map(|(_, g)| g.label.clone()).collect();
        g.dedup();
        assert_eq!(g, ["Hoy", "2001"]);
    }
}
