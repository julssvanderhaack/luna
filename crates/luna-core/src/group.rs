//! Grouping the icon view (GRP-01 to 04, GRP-10): the items of a folder
//! split into groups by kind of file or by date, each with its title, in
//! the order the view shows them. Laying them out and drawing the headers
//! (GRP-05 on) is the window's.

use crate::i18n::{tr, Lang};
use crate::sort::{sort, NameOrder, Order};
use crate::Entry;
use chrono::{DateTime, Datelike, Days, Local, MappedLocalTime, NaiveDate, TimeZone};

/// GRP-01: `view/groupBy`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupBy {
    #[default]
    Nothing,
    Kind,
    Date,
}

impl GroupBy {
    pub const KEY: &'static str = "view/groupBy";

    pub fn from_setting(v: i64) -> GroupBy {
        match v {
            1 => GroupBy::Kind,
            2 => GroupBy::Date,
            _ => GroupBy::Nothing,
        }
    }

    pub fn setting(self) -> i64 {
        match self {
            GroupBy::Nothing => 0,
            GroupBy::Kind => 1,
            GroupBy::Date => 2,
        }
    }

    /// What the «Agrupar por» menu calls it.
    pub fn name(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                GroupBy::Nothing => "Sin agrupar",
                GroupBy::Kind => "Tipo",
                GroupBy::Date => "Fecha de modificación",
            },
        )
    }
}

/// GRP-02: the kinds of file, in the order their groups come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    Folders,
    Pictures,
    Videos,
    Music,
    Documents,
    Spreadsheets,
    Presentations,
    Code,
    Archives,
    DiskImages,
    Packages,
    Programs,
    Fonts,
    Databases,
    Other,
}

/// The MIME types that belong to a class by name. `a/` stands for
/// `application/` and `t/` for `text/`.
const BY_NAME: &[(Class, &[&str])] = &[
    (
        Class::Documents,
        &[
            "a/pdf",
            "a/msword",
            "a/vnd.ms-word",
            "a/rtf",
            "a/epub+zip",
            "a/vnd.apple.pages",
            "a/x-abiword",
            "a/x-fictionbook+xml",
            "a/vnd.oasis.opendocument.text",
            "a/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "t/rtf",
            "t/markdown",
            "t/x-log",
            "t/x-readme",
            "t/x-rst",
            "t/x-authors",
            "t/x-changelog",
            "t/x-copying",
        ],
    ),
    (
        Class::Spreadsheets,
        &[
            "t/csv",
            "t/tab-separated-values",
            "a/vnd.ms-excel",
            "a/vnd.apple.numbers",
            "a/x-gnumeric",
            "a/vnd.oasis.opendocument.spreadsheet",
            "a/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ],
    ),
    (
        Class::Presentations,
        &[
            "a/vnd.ms-powerpoint",
            "a/vnd.apple.keynote",
            "a/vnd.oasis.opendocument.presentation",
            "a/vnd.openxmlformats-officedocument.presentationml.presentation",
        ],
    ),
    (
        Class::Databases,
        &[
            "a/vnd.sqlite3",
            "a/x-sqlite3",
            "a/x-sqlite2",
            "a/vnd.ms-access",
            "a/x-msaccess",
            "a/x-dbf",
            "a/x-lmdb",
        ],
    ),
    (
        Class::Packages,
        &[
            "a/x-rpm",
            "a/vnd.debian.binary-package",
            "a/x-alpm-package",
            "a/vnd.appimage",
            "a/vnd.flatpak",
            "a/vnd.flatpak.ref",
            "a/vnd.flatpak.repo",
            "a/x-msi",
            "a/vnd.snap",
        ],
    ),
    (
        Class::DiskImages,
        &[
            "a/x-iso9660-image",
            "a/x-cd-image",
            "a/vnd.efi.img",
            "a/vnd.efi.iso",
            "a/x-apple-diskimage",
            "a/x-qemu-disk",
            "a/x-vmdk-disk",
            "a/x-vhdx-disk",
            "a/x-vhd-disk",
            "a/x-nrg",
            "a/x-cue",
            "a/x-raw-disk-image",
        ],
    ),
    (
        Class::Archives,
        &[
            "a/zip",
            "a/x-tar",
            "a/gzip",
            "a/x-xz",
            "a/x-bzip2",
            "a/zstd",
            "a/x-lz4",
            "a/x-lzip",
            "a/x-lzma",
            "a/x-7z-compressed",
            "a/vnd.rar",
            "a/x-rar",
            "a/x-cpio",
            "a/x-compressed-tar",
            "a/x-xz-compressed-tar",
            "a/x-zstd-compressed-tar",
            "a/x-bzip2-compressed-tar",
            "a/x-bzip-compressed-tar",
            "a/java-archive",
        ],
    ),
    (
        Class::Programs,
        &[
            "a/x-executable",
            "a/x-pie-executable",
            "a/x-sharedlib",
            "a/x-msdownload",
            "a/x-dosexec",
            "a/x-mach-binary",
            "a/x-object",
            "a/x-shellscript",
            "a/x-desktop",
        ],
    ),
    (
        Class::Code,
        &[
            "a/json",
            "a/javascript",
            "a/xml",
            "a/x-yaml",
            "a/toml",
            "a/x-php",
            "a/sql",
            "t/html",
            "t/css",
            "t/javascript",
        ],
    ),
];

impl Class {
    pub const ALL: [Class; 15] = [
        Class::Folders,
        Class::Pictures,
        Class::Videos,
        Class::Music,
        Class::Documents,
        Class::Spreadsheets,
        Class::Presentations,
        Class::Code,
        Class::Archives,
        Class::DiskImages,
        Class::Packages,
        Class::Programs,
        Class::Fonts,
        Class::Databases,
        Class::Other,
    ];

    pub fn title(self, lang: Lang) -> &'static str {
        const TITLES: [&str; 15] = [
            "Carpetas",
            "Imágenes",
            "Vídeos",
            "Música",
            "Documentos",
            "Hojas de cálculo",
            "Presentaciones",
            "Código",
            "Comprimidos",
            "Imágenes de disco",
            "Paquetes",
            "Programas",
            "Tipos de letra",
            "Bases de datos",
            "Otros",
        ];
        tr(lang, TITLES[self as usize])
    }

    /// GRP-02: the class of a MIME type.
    pub fn of_mime(mime: &str) -> Class {
        if mime == "inode/directory" {
            return Class::Folders;
        }
        if mime.starts_with("image/") {
            return Class::Pictures;
        }
        if mime.starts_with("video/") {
            return Class::Videos;
        }
        if mime.starts_with("audio/") {
            return Class::Music;
        }
        if mime.contains("font") {
            return Class::Fonts;
        }
        let short = match mime.split_once('/') {
            Some(("application", rest)) => Some(("a/", rest)),
            Some(("text", rest)) => Some(("t/", rest)),
            _ => None,
        };
        if let Some((family, rest)) = short {
            let named = BY_NAME.iter().find(|(_, names)| names.iter().any(|n| n.strip_prefix(family) == Some(rest)));
            if let Some((class, _)) = named {
                return *class;
            }
        }
        if mime.starts_with("text/x-") || mime.starts_with("text/rust") || mime.contains("script") || mime.contains("source") {
            return Class::Code;
        }
        if mime.starts_with("text/") {
            return Class::Documents;
        }
        Class::Other
    }

    /// The class of an item. A folder, or a link to one, is always a folder.
    pub fn of(e: &Entry) -> Class {
        if e.is_dir {
            Class::Folders
        } else {
            Class::of_mime(crate::kind::mime(e))
        }
    }
}

/// One group of the view: its title, and its items in the view's order.
/// The header shows the title and how many items there are (GRP-06).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub entries: Vec<Entry>,
}

/// The first second of a day, where the clocks of `tz` have one. A day
/// that starts at one o'clock (the clocks went forward at midnight) starts
/// there.
fn day_start<Tz: TimeZone>(tz: &Tz, day: NaiveDate) -> i64 {
    let midnight = day.and_time(chrono::NaiveTime::MIN);
    for hours in 0..=3 {
        match tz.from_local_datetime(&(midnight + chrono::Duration::hours(hours))) {
            MappedLocalTime::Single(t) => return t.timestamp(),
            MappedLocalTime::Ambiguous(first, _) => return first.timestamp(),
            MappedLocalTime::None => {}
        }
    }
    midnight.and_utc().timestamp()
}

/// GRP-03: where each group by date starts, for «now».
struct DateBounds {
    today: i64,
    yesterday: i64,
    week: i64,
    month: i64,
    /// The first second of each year, this one first, down to 1970.
    years: Vec<(i32, i64)>,
}

impl DateBounds {
    fn at<Tz: TimeZone>(now: &DateTime<Tz>) -> DateBounds {
        let tz = now.timezone();
        let today = now.date_naive();
        // Whole days of the calendar, not 86 400 s each: a change of the
        // clocks does not move «ayer» by an hour (the second doubt of GRP).
        let back = |days: u64| day_start(&tz, today.checked_sub_days(Days::new(days)).unwrap_or(today));
        DateBounds {
            today: back(0),
            yesterday: back(1),
            week: back(6),
            month: day_start(&tz, today.with_day(1).unwrap_or(today)),
            years: (1970..=today.year())
                .rev()
                .filter_map(|y| NaiveDate::from_ymd_opt(y, 1, 1).map(|d| (y, day_start(&tz, d))))
                .collect(),
        }
    }

    /// The place of the group among the groups, and its title.
    fn group(&self, mtime: i64, lang: Lang) -> (usize, String) {
        // 0 is how an item says its date is not known.
        let named = if mtime == 0 {
            None
        } else if mtime >= self.today {
            Some((0, "Hoy")) // and what is dated in the future
        } else if mtime >= self.yesterday {
            Some((1, "Ayer"))
        } else if mtime >= self.week {
            Some((2, "Esta semana"))
        } else if mtime >= self.month {
            Some((3, "Este mes"))
        } else if self.years.first().is_some_and(|(_, start)| mtime >= *start) {
            Some((4, "Este año"))
        } else {
            None
        };
        if let Some((rank, title)) = named {
            return (rank, tr(lang, title).to_string());
        }
        match self.years.iter().position(|(_, start)| mtime >= *start).filter(|_| mtime != 0) {
            Some(i) => (4 + i, self.years[i].0.to_string()),
            None => (4 + self.years.len(), tr(lang, "Sin fecha").to_string()),
        }
    }
}

/// The groups of a folder, as of now. See [`groups_at`].
pub fn groups(entries: &[Entry], by: GroupBy, order: Order, names: &NameOrder, lang: Lang) -> Vec<Group> {
    groups_at(entries, by, order, names, lang, &Local::now())
}

/// GRP-02 to 04: the items split into groups. Only groups with items come
/// out; their order is fixed whichever way the view sorts, and inside each
/// one the items go in the view's order (`order`, MOD-42). Without
/// grouping there is one group with no title (none for an empty folder).
/// `now` is given so that the tests can choose the day.
pub fn groups_at<Tz: TimeZone>(entries: &[Entry], by: GroupBy, order: Order, names: &NameOrder, lang: Lang, now: &DateTime<Tz>) -> Vec<Group> {
    let bounds = (by == GroupBy::Date).then(|| DateBounds::at(now));
    let mut out: Vec<(usize, Group)> = Vec::new();
    for e in entries {
        let (rank, title) = match (by, &bounds) {
            (GroupBy::Kind, _) => {
                let class = Class::of(e);
                (class as usize, class.title(lang).to_string())
            }
            (GroupBy::Date, Some(bounds)) => bounds.group(e.mtime, lang),
            _ => (0, String::new()),
        };
        match out.iter_mut().find(|(r, _)| *r == rank) {
            Some((_, group)) => group.entries.push(e.clone()),
            None => out.push((
                rank,
                Group {
                    title,
                    entries: vec![e.clone()],
                },
            )),
        }
    }
    out.sort_by_key(|(rank, _)| *rank);
    out.into_iter()
        .map(|(_, mut group)| {
            sort(&mut group.entries, order, names);
            group
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sort::Column;
    use chrono::FixedOffset;
    use std::path::PathBuf;

    fn entry(name: &str, is_dir: bool, mtime: i64) -> Entry {
        Entry {
            name: name.into(),
            path: PathBuf::from("/d").join(name),
            is_dir,
            is_link: false,
            broken: false,
            hidden: false,
            size: (!is_dir).then_some(1),
            items: None,
            mode: 0o644,
            uid: None,
            gid: None,
            mtime,
            link_target: None,
        }
    }

    /// Madrid in winter, a Friday: 18 December 2026, 12:00.
    fn now() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(3600).unwrap().with_ymd_and_hms(2026, 12, 18, 12, 0, 0).unwrap()
    }

    fn at(y: i32, m: u32, d: u32, h: u32) -> i64 {
        FixedOffset::east_opt(3600).unwrap().with_ymd_and_hms(y, m, d, h, 0, 0).unwrap().timestamp()
    }

    fn shape(groups: &[Group]) -> Vec<(String, Vec<String>)> {
        groups
            .iter()
            .map(|g| (g.title.clone(), g.entries.iter().map(Entry::display_name).collect()))
            .collect()
    }

    fn expect(groups: &[Group], wanted: &[(&str, &[&str])]) {
        let wanted: Vec<(String, Vec<String>)> = wanted.iter().map(|(t, n)| (t.to_string(), n.iter().map(|s| s.to_string()).collect())).collect();
        assert_eq!(shape(groups), wanted);
    }

    #[test]
    fn grp_01_the_setting() {
        assert_eq!(GroupBy::from_setting(0), GroupBy::Nothing);
        assert_eq!(GroupBy::from_setting(1), GroupBy::Kind);
        assert_eq!(GroupBy::from_setting(2), GroupBy::Date);
        assert_eq!(GroupBy::from_setting(7), GroupBy::default());
        for by in [GroupBy::Nothing, GroupBy::Kind, GroupBy::Date] {
            assert_eq!(GroupBy::from_setting(by.setting()), by);
        }
        assert_eq!(GroupBy::Date.name(Lang::Es), "Fecha de modificación");
        assert_eq!(GroupBy::Nothing.name(Lang::En), "Not grouped");
        // Without grouping: everything in one group with no title.
        let names = NameOrder::new(Lang::Es);
        let all = [entry("b.txt", false, 5), entry("a", true, 5)];
        expect(&groups(&all, GroupBy::Nothing, Order::default(), &names, Lang::Es), &[("", &["a", "b.txt"])]);
        assert_eq!(groups(&[], GroupBy::Kind, Order::default(), &names, Lang::Es), []);
    }

    #[test]
    fn grp_02_the_class_of_a_mime_type() {
        let cases = [
            ("inode/directory", Class::Folders),
            ("image/png", Class::Pictures),
            ("video/mp4", Class::Videos),
            ("audio/flac", Class::Music),
            ("font/ttf", Class::Fonts),
            ("application/x-font-ttf", Class::Fonts),
            ("application/pdf", Class::Documents),
            ("application/vnd.oasis.opendocument.text", Class::Documents),
            ("text/markdown", Class::Documents),
            ("text/x-readme", Class::Documents),
            ("text/csv", Class::Spreadsheets),
            ("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", Class::Spreadsheets),
            ("application/vnd.ms-powerpoint", Class::Presentations),
            ("application/vnd.sqlite3", Class::Databases),
            ("application/vnd.debian.binary-package", Class::Packages),
            ("application/x-cd-image", Class::DiskImages),
            ("application/x-compressed-tar", Class::Archives),
            ("application/java-archive", Class::Archives),
            ("application/x-shellscript", Class::Programs),
            ("application/x-desktop", Class::Programs),
            ("application/json", Class::Code),
            ("text/html", Class::Code),
            // Not in the lists.
            ("text/x-python", Class::Code),
            ("text/rust", Class::Code),
            ("application/x-perl-script", Class::Code),
            ("application/x-java-source", Class::Code),
            ("text/plain", Class::Documents),
            ("application/octet-stream", Class::Other),
            ("application/x-zerosize", Class::Other),
            // The family counts: these are in a list under the other one.
            ("text/pdf", Class::Documents),     // any other text/
            ("application/csv", Class::Other),  // not text/csv
            ("application/html", Class::Other), // not text/html
        ];
        for (mime, class) in cases {
            assert_eq!(Class::of_mime(mime), class, "{mime}");
        }
        // The order of the groups and their titles.
        let titles: Vec<&str> = Class::ALL.iter().map(|c| c.title(Lang::Es)).collect();
        assert_eq!(
            titles,
            [
                "Carpetas",
                "Imágenes",
                "Vídeos",
                "Música",
                "Documentos",
                "Hojas de cálculo",
                "Presentaciones",
                "Código",
                "Comprimidos",
                "Imágenes de disco",
                "Paquetes",
                "Programas",
                "Tipos de letra",
                "Bases de datos",
                "Otros"
            ]
        );
        assert!(Class::ALL.windows(2).all(|w| w[0] < w[1]));
        assert_eq!((Class::Archives.title(Lang::En), Class::Other.title(Lang::En)), ("Archives", "Others"));
        // Every name in the lists is spelt with one of the two families.
        assert!(BY_NAME
            .iter()
            .all(|(_, names)| names.iter().all(|n| n.starts_with("a/") || n.starts_with("t/"))));
    }

    #[test]
    fn grp_03_groups_by_date() {
        let names = NameOrder::new(Lang::Es);
        let items = [
            entry("futuro", false, at(2027, 3, 1, 0)),
            entry("hoy-00h", false, at(2026, 12, 18, 0)),
            entry("ayer-23h", false, at(2026, 12, 17, 23)),
            entry("ayer-00h", true, at(2026, 12, 17, 0)),
            entry("semana-anteayer", false, at(2026, 12, 16, 23)),
            entry("semana-hace-6", false, at(2026, 12, 12, 0)),
            entry("mes-hace-7", false, at(2026, 12, 11, 23)),
            entry("mes-dia-1", false, at(2026, 12, 1, 0)),
            entry("año-noviembre", false, at(2026, 11, 30, 23)),
            entry("año-enero", false, at(2026, 1, 1, 0)),
            entry("2025-fin", false, at(2025, 12, 31, 23)),
            entry("2001", false, at(2001, 6, 1, 0)),
            entry("1970", false, at(1970, 1, 1, 0)),
            entry("antes", false, -86_400 * 400),
            entry("desconocida", false, 0),
        ];
        let by_date = groups_at(&items, GroupBy::Date, Order::default(), &names, Lang::Es, &now());
        expect(
            &by_date,
            &[
                ("Hoy", &["futuro", "hoy-00h"]),
                ("Ayer", &["ayer-00h", "ayer-23h"]), // folders are grouped by their date too, and go first
                ("Esta semana", &["semana-anteayer", "semana-hace-6"]),
                ("Este mes", &["mes-dia-1", "mes-hace-7"]),
                ("Este año", &["año-enero", "año-noviembre"]),
                ("2025", &["2025-fin"]),
                ("2001", &["2001"]),
                ("1970", &["1970"]),
                ("Sin fecha", &["antes", "desconocida"]),
            ],
        );
        let english: Vec<String> = groups_at(&items, GroupBy::Date, Order::default(), &names, Lang::En, &now())
            .into_iter()
            .map(|g| g.title)
            .collect();
        assert_eq!(
            english,
            ["Today", "Yesterday", "This week", "This month", "This year", "2025", "2001", "1970", "No date"]
        );
        // On the first of January «este mes» and «este año» start together:
        // what is older than the week falls in last year's group.
        let new_year = FixedOffset::east_opt(3600).unwrap().with_ymd_and_hms(2027, 1, 1, 9, 0, 0).unwrap();
        let few = [entry("hoy", false, at(2027, 1, 1, 8)), entry("hace-10-dias", false, at(2026, 12, 22, 8))];
        expect(
            &groups_at(&few, GroupBy::Date, Order::default(), &names, Lang::Es, &new_year),
            &[("Hoy", &["hoy"]), ("2026", &["hace-10-dias"])],
        );
    }

    /// The second doubt of GRP: with 86 400 s per day, the night the clocks
    /// change «ayer» started an hour off.
    #[test]
    fn grp_03_days_are_calendar_days_when_the_clocks_change() {
        // A zone whose clocks went forward at 02:00 of 29 March 2026 would
        // need its rules; a fixed offset shows the bounds are whole days.
        let tz = FixedOffset::east_opt(2 * 3600).unwrap();
        let now = tz.with_ymd_and_hms(2026, 3, 30, 0, 30, 0).unwrap();
        let bounds = DateBounds::at(&now);
        assert_eq!(bounds.today, tz.with_ymd_and_hms(2026, 3, 30, 0, 0, 0).unwrap().timestamp());
        assert_eq!(bounds.yesterday, tz.with_ymd_and_hms(2026, 3, 29, 0, 0, 0).unwrap().timestamp());
        assert_eq!(bounds.week, tz.with_ymd_and_hms(2026, 3, 24, 0, 0, 0).unwrap().timestamp());
        assert_eq!(bounds.month, tz.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap().timestamp());
        assert_eq!(bounds.years.len(), 2026 - 1970 + 1);
        // In the machine's own zone, yesterday starts at a local midnight.
        let local = DateBounds::at(&Local::now());
        let start = Local.timestamp_opt(local.yesterday, 0).unwrap();
        assert!(chrono::Timelike::hour(&start) <= 3 && local.yesterday < local.today);
    }

    #[test]
    fn grp_04_groups_keep_their_order_when_sorting_backwards() {
        let names = NameOrder::new(Lang::Es);
        let items = [
            entry("b.png", false, 30),
            entry("notas.txt", false, 10),
            entry("a.png", false, 20),
            entry("zeta", true, 5),
            entry("alfa", true, 5),
            entry("c.zip", false, 1),
        ];
        let down = Order {
            column: Column::Name,
            descending: true,
            folders_first: true,
        };
        expect(
            &groups(&items, GroupBy::Kind, down, &names, Lang::Es),
            &[
                ("Carpetas", &["zeta", "alfa"]),
                ("Imágenes", &["b.png", "a.png"]),
                ("Documentos", &["notas.txt"]),
                ("Comprimidos", &["c.zip"]),
            ],
        );
        let by_date_up = Order {
            column: Column::Modified,
            descending: false,
            folders_first: true,
        };
        expect(
            &groups(&items, GroupBy::Kind, by_date_up, &names, Lang::En),
            &[
                ("Folders", &["alfa", "zeta"]),
                ("Pictures", &["a.png", "b.png"]),
                ("Documents", &["notas.txt"]),
                ("Archives", &["c.zip"]),
            ],
        );
        // By date, sorting backwards: «Hoy» still before «Ayer».
        let dated = [
            entry("vieja", false, at(2026, 12, 17, 9)),
            entry("a", false, at(2026, 12, 18, 9)),
            entry("b", false, at(2026, 12, 18, 10)),
        ];
        expect(
            &groups_at(&dated, GroupBy::Date, down, &names, Lang::Es, &now()),
            &[("Hoy", &["b", "a"]), ("Ayer", &["vieja"])],
        );
    }

    /// The test GRP-10 asks for.
    #[test]
    fn grp_10_a_folder_a_png_and_two_texts() {
        let names = NameOrder::new(Lang::Es);
        let today = at(2026, 12, 18, 9);
        let items = [
            entry("carpeta", true, today),
            entry("foto.png", false, today),
            entry("hoy.txt", false, today),
            entry("vieja.txt", false, at(2001, 5, 5, 5)),
        ];
        let by_kind = groups_at(&items, GroupBy::Kind, Order::default(), &names, Lang::Es, &now());
        expect(
            &by_kind,
            &[
                ("Carpetas", &["carpeta"]),
                ("Imágenes", &["foto.png"]),
                ("Documentos", &["hoy.txt", "vieja.txt"]),
            ],
        );
        let by_date = groups_at(&items, GroupBy::Date, Order::default(), &names, Lang::Es, &now());
        expect(&by_date, &[("Hoy", &["carpeta", "foto.png", "hoy.txt"]), ("2001", &["vieja.txt"])]);
        // What the header counts (GRP-06).
        assert_eq!((by_date[0].entries.len(), by_date[1].entries.len()), (3, 1));
    }
}
