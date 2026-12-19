//! Properties (PRO): a window of its own for each time it is asked for,
//! not modal, with the tabs General, Permisos, Metadatos and Abrir con.
//! What takes time (the size of folders, the metadata, the free space) is
//! read in threads and arrives through `Props::rx`.

use super::*;
use luna_media::{meta, Section};
use luna_platform::perms;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tab {
    General,
    Permissions,
    Metadata,
    OpenWith,
}

/// What the threads of a window send.
pub(super) enum Found {
    /// PRO-08: bytes, files and folders.
    Size(u64, u64, u64),
    /// PRO-07: free, total, the volume's name.
    Space(Option<(u64, u64, String)>),
    Dims(String),
    Meta(Vec<Section>),
    /// A change inside a folder (PRO-15) is over.
    Changed,
}

/// One Properties window.
pub(super) struct Props {
    id: u64,
    pub(super) paths: Vec<PathBuf>,
    pub(super) first: Entry,
    mime: String,
    desc: String,
    /// The name field (PRO-06).
    pub(super) name: String,
    pub(super) tab: Tab,
    pub(super) size: Option<(u64, u64, u64)>,
    space: Option<(u64, u64, String)>,
    dims: Option<String>,
    pub(super) meta: Option<Vec<Section>>,
    tx: Sender<Found>,
    rx: Receiver<Found>,
    /// The size stops being counted when the window closes.
    stop: Arc<AtomicBool>,
    meta_cancel: luna_media::Cancel,
    pub(super) owner: Option<perms::Owner>,
    pub(super) octal: String,
    /// PRO-15: what is changed from now on goes inside the folder too.
    pub(super) recursive: bool,
    /// Created, modified, last access; 0 when unknown.
    times: [i64; 3],
    groups: Vec<(u32, String)>,
    /// The application chosen in the «Abrir con» tab.
    app_choice: Option<String>,
}

/// What a window asks for while it is drawn, done right after.
enum Do {
    Rename(String),
    Go(PathBuf),
    Bits { set: u32, clear: u32 },
    Group(u32),
    SetDefault(String),
    OtherApp,
}

fn secs(t: std::io::Result<std::time::SystemTime>) -> i64 {
    t.ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `3412345` as `3.412.345` (or `3,412,345` in English).
fn grouped(n: u64, lang: Lang) -> String {
    let digits = n.to_string();
    let mark = if lang == Lang::Es { '.' } else { ',' };
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(mark);
        }
        out.push(d);
    }
    out
}

/// PRO-08: every file under `paths`, hidden ones too; a link is a file of
/// 0 bytes and is not followed. With one folder alone, the folder itself
/// is not counted among the folders.
fn count(paths: &[PathBuf], stop: &AtomicBool) -> (u64, u64, u64) {
    let (mut bytes, mut files, mut dirs) = (0, 0, 0);
    let mut stack: Vec<PathBuf> = Vec::new();
    for path in paths {
        let Ok(meta) = std::fs::symlink_metadata(path) else { continue };
        if meta.is_dir() {
            if paths.len() > 1 {
                dirs += 1;
            }
            stack.push(path.clone());
        } else {
            files += 1;
            if meta.is_file() {
                bytes += meta.len();
            }
        }
    }
    while let Some(dir) = stack.pop() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(items) = std::fs::read_dir(&dir) else { continue };
        for item in items.flatten() {
            let Ok(meta) = item.metadata() else { continue }; // DirEntry's does not follow links
            if meta.is_dir() {
                dirs += 1;
                stack.push(item.path());
            } else {
                files += 1;
                if meta.is_file() {
                    bytes += meta.len();
                }
            }
        }
    }
    (bytes, files, dirs)
}

impl App {
    /// PRO-01: a new window on `paths`.
    pub(super) fn ui_open_properties(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let Some(path) = paths.first().cloned() else { return };
        let first = Entry::read(&path);
        let mime = if first.is_dir {
            luna_core::mime::DIRECTORY.to_string()
        } else {
            type_of(&path)
        };
        let desc = if first.is_dir {
            kind::description(&first, self.lang)
        } else {
            describe(&path, &mime, self.lang)
        };
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let meta_cancel = luna_media::Cancel::new();
        let single_file = paths.len() == 1 && !first.is_dir;
        {
            let (tx, ctx, paths, stop, lang) = (tx.clone(), ctx.clone(), paths.clone(), stop.clone(), self.lang);
            let image = single_file && mime.starts_with("image/");
            std::thread::spawn(move || {
                let (bytes, files, dirs) = count(&paths, &stop);
                let _ = tx.send(Found::Size(bytes, files, dirs));
                ctx.request_repaint();
                if image {
                    if let Some(dims) = luna_media::exif::dimensions_text(&paths[0], lang) {
                        let _ = tx.send(Found::Dims(dims));
                    }
                }
                let _ = tx.send(Found::Space(perms::space(&paths[0])));
                ctx.request_repaint();
            });
        }
        if single_file && meta::has_metadata(&mime) {
            let (tx, ctx, path, mime, lang, cancel) = (tx.clone(), ctx.clone(), path.clone(), mime.clone(), self.lang, meta_cancel.clone());
            std::thread::spawn(move || {
                let sections = meta::sections(&path, &mime, lang, &cancel);
                if tx.send(Found::Meta(sections)).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
        let times = match std::fs::metadata(&path) {
            Ok(m) => [secs(m.created()), secs(m.modified()), secs(m.accessed())],
            Err(_) => [0; 3],
        };
        let owner = perms::owner(&path);
        let mut groups = perms::user_groups();
        if let Some(o) = owner {
            if !groups.iter().any(|g| g.0 == o.gid) {
                let name = perms::group_name(o.gid).unwrap_or_else(|| o.gid.to_string());
                groups.insert(0, (o.gid, name));
            }
        }
        self.ui_open.serial += 1;
        self.ui_open.props.push(Props {
            id: self.ui_open.serial,
            name: first.display_name(),
            paths,
            first,
            mime,
            desc,
            tab: Tab::General,
            size: None,
            space: None,
            dims: None,
            meta: None,
            tx,
            rx,
            stop,
            meta_cancel,
            octal: owner.map(|o| format!("{:04o}", o.mode & 0o7777)).unwrap_or_default(),
            owner,
            recursive: false,
            times,
            groups,
            app_choice: None,
        });
    }

    pub(super) fn ui_open_poll_props(&mut self, _ctx: &egui::Context) {
        let mut reread = false;
        for p in &mut self.ui_open.props {
            while let Ok(found) = p.rx.try_recv() {
                match found {
                    Found::Size(b, f, d) => p.size = Some((b, f, d)),
                    Found::Space(s) => p.space = s,
                    Found::Dims(d) => p.dims = Some(d),
                    Found::Meta(m) => p.meta = Some(m),
                    Found::Changed => reread = true,
                }
            }
        }
        if reread {
            for p in &mut self.ui_open.props {
                Self::ui_open_reread(p);
            }
            self.acts.push(super::super::Act::Reload);
        }
    }

    /// PRO-17: the bits as they are now.
    fn ui_open_reread(p: &mut Props) {
        p.owner = perms::owner(&p.paths[0]);
        p.octal = p.owner.map(|o| format!("{:04o}", o.mode & 0o7777)).unwrap_or_default();
        p.first = Entry::read(&p.paths[0]);
    }

    /// The title: «Propiedades de «X»» or «Propiedades de N elementos».
    fn ui_open_props_title(&self, p: &Props) -> String {
        match p.paths.as_slice() {
            [one] => fill(self.t("Propiedades de «%1»"), &[&file_name(one)]),
            many => fill(self.t("Propiedades de %1 elementos"), &[&many.len().to_string()]),
        }
    }

    /// PRO-07: the rows of General, each with where its value leads.
    pub(super) fn ui_open_general_rows(&self, p: &Props) -> Vec<(String, String, Option<PathBuf>)> {
        let mut rows = Vec::new();
        let size = match p.size {
            None => self.t("calculando…").to_string(),
            Some((bytes, files, dirs)) => {
                let mut s = format!("{}  ({} bytes)", format::size(bytes, self.size_iec, self.lang), grouped(bytes, self.lang));
                if p.paths.iter().any(|path| path.is_dir()) {
                    s.push_str(&fill(self.t("\n%1 archivos, %2 carpetas"), &[&files.to_string(), &dirs.to_string()]));
                }
                s
            }
        };
        rows.push((self.t("Tamaño:").to_string(), size, None));
        if let [path] = p.paths.as_slice() {
            if let Some(parent) = path.parent() {
                rows.push((self.t("Ubicación:").to_string(), parent.to_string_lossy().into_owned(), Some(parent.to_owned())));
            }
            if let Some(target) = &p.first.link_target {
                rows.push((self.t("Enlace a:").to_string(), target.to_string_lossy().into_owned(), None));
            }
            if let Some(original) = self.ui_places_original(path) {
                rows.push((self.t("Ubicación original:").to_string(), original.to_string_lossy().into_owned(), None));
            }
            let date = |secs: i64| {
                let text = format::date_long(secs, self.lang);
                if text.is_empty() {
                    self.t("desconocida").to_string()
                } else {
                    text
                }
            };
            rows.push((self.t("Creado:").to_string(), date(p.times[0]), None));
            rows.push((self.t("Modificado:").to_string(), date(p.times[1]), None));
            rows.push((self.t("Último acceso:").to_string(), date(p.times[2]), None));
            if let Some(dims) = &p.dims {
                rows.push((self.t("Dimensiones:").to_string(), dims.clone(), None));
            }
        }
        if let Some((free, total, name)) = &p.space {
            let (free, total) = (format::size(*free, self.size_iec, self.lang), format::size(*total, self.size_iec, self.lang));
            rows.push((
                self.t("Espacio libre:").to_string(),
                fill(self.t("%1 de %2 en %3"), &[&free, &total, name]),
                None,
            ));
        }
        rows
    }

    /// The tabs a window has (PRO-03).
    fn ui_open_tabs(&self, p: &Props) -> Vec<(Tab, &'static str)> {
        let single_file = p.paths.len() == 1 && !p.first.is_dir;
        let mut tabs = vec![(Tab::General, "General")];
        if cfg!(unix) && p.owner.is_some() {
            tabs.push((Tab::Permissions, "Permisos"));
        }
        if single_file && meta::has_metadata(&p.mime) {
            tabs.push((Tab::Metadata, "Metadatos"));
        }
        if single_file && self.ui_open.env.is_some() {
            tabs.push((Tab::OpenWith, "Abrir con"));
        }
        tabs
    }

    /// Every Properties window, and what was done in them.
    pub(super) fn ui_open_props_windows(&mut self, ctx: &egui::Context) {
        let mut all = std::mem::take(&mut self.ui_open.props);
        let mut keep = Vec::with_capacity(all.len());
        for mut p in all.drain(..) {
            let mut todo = Vec::new();
            let open = self.ui_open_props_window(ctx, &mut p, &mut todo);
            for d in todo {
                self.ui_open_props_do(ctx, &mut p, d);
            }
            if open {
                keep.push(p);
            } else {
                p.stop.store(true, Ordering::Relaxed);
                p.meta_cancel.cancel();
            }
        }
        keep.append(&mut self.ui_open.props);
        self.ui_open.props = keep;
    }

    fn ui_open_props_do(&mut self, ctx: &egui::Context, p: &mut Props, d: Do) {
        match d {
            Do::Rename(name) => {
                // PRO-06: what cannot be done leaves the name as it was, silently.
                let name = name.trim().to_string();
                let old = p.first.display_name();
                if name.is_empty() || name == old || name.contains('/') {
                    p.name = old;
                    return;
                }
                match ops::rename(&p.paths[0], &name) {
                    Ok(Some(new)) => {
                        p.paths[0] = new.clone();
                        p.first = Entry::read(&new);
                        p.name = p.first.display_name();
                        self.acts.push(super::super::Act::Reload);
                    }
                    _ => p.name = old,
                }
            }
            Do::Go(folder) => {
                // The folder that holds it, with it selected.
                self.go(ctx, folder);
                self.select_after = vec![p.paths[0].clone()];
            }
            Do::Bits { set, clear } => {
                let deep = p.recursive && p.paths.len() == 1 && p.first.is_dir;
                if deep {
                    let (path, tx) = (p.paths[0].clone(), p.tx.clone());
                    std::thread::spawn(move || {
                        let _ = perms::change_mode(&path, set, clear, true);
                        let _ = tx.send(Found::Changed);
                    });
                } else {
                    for path in &p.paths {
                        let _ = perms::change_mode(path, set, clear, false);
                    }
                    Self::ui_open_reread(p);
                    self.acts.push(super::super::Act::Reload);
                }
            }
            Do::Group(gid) => {
                for path in &p.paths {
                    let _ = perms::set_group(path, gid);
                }
                Self::ui_open_reread(p);
                self.acts.push(super::super::Act::Reload);
            }
            Do::SetDefault(id) => {
                let mime = p.mime.clone();
                self.ui_open_set_default(&mime, &id);
            }
            Do::OtherApp => {
                self.acts.push(super::super::Act::UiOpen(Act::OtherApp {
                    files: vec![p.paths[0].clone()],
                    always: true,
                }));
            }
        }
    }

    /// One window; `false` once it is closed.
    fn ui_open_props_window(&self, ctx: &egui::Context, p: &mut Props, todo: &mut Vec<Do>) -> bool {
        let mut open = true;
        let mut close = false;
        let title = self.ui_open_props_title(p);
        let tabs = self.ui_open_tabs(p);
        if !tabs.iter().any(|t| t.0 == p.tab) {
            p.tab = Tab::General;
        }
        egui::Window::new(title)
            .id(egui::Id::unique(("propiedades", p.id)))
            .default_size([500.0, 600.0])
            .collapsible(false)
            .open(&mut open)
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                self.ui_open_props_header(ui, p, todo);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for (tab, label) in &tabs {
                        if ui.selectable_label(p.tab == *tab, self.t(label)).clicked() {
                            p.tab = *tab;
                        }
                    }
                });
                ui.separator();
                let height = (ui.available_height() - 40.0).max(120.0);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match p.tab {
                        Tab::General => self.ui_open_tab_general(ui, p, todo),
                        Tab::Permissions => self.ui_open_tab_permissions(ui, p, todo),
                        Tab::Metadata => self.ui_open_tab_metadata(ui, p),
                        Tab::OpenWith => self.ui_open_tab_apps(ui, p, todo),
                    });
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(self.t("Cerrar")).clicked() {
                        close = true;
                    }
                });
            });
        open && !close
    }

    /// PRO-05, PRO-06: the icon, and the name to edit or how many there are.
    fn ui_open_props_header(&self, ui: &mut egui::Ui, p: &mut Props, todo: &mut Vec<Do>) {
        ui.horizontal(|ui| {
            // A thumbnail up to 96 × 96 once there is one, else the icon at 64.
            let side = if p.paths.len() == 1 && self.ui_media_thumb_ready(&p.first) {
                96.0
            } else {
                64.0
            };
            let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            self.file_icon(ui.painter(), rect, &p.first);
            ui.vertical(|ui| {
                if p.paths.len() == 1 {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut p.name)
                            .id(egui::Id::unique(("propiedades-nombre", p.id)))
                            .font(FontId::proportional(self.ui_text() * 1.15))
                            .desired_width(f32::INFINITY),
                    );
                    let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if (entered || field.lost_focus()) && p.name != p.first.display_name() {
                        todo.push(Do::Rename(p.name.clone()));
                    }
                    let line = format!("{}  ·  {}", p.desc, p.mime);
                    ui.add(egui::Label::new(RichText::new(line).color(c(self.theme.fg_dim))).selectable(true).wrap());
                } else {
                    let many = fill(self.t("%1 elementos"), &[&p.paths.len().to_string()]);
                    ui.label(RichText::new(many).strong());
                }
            });
        });
    }

    fn ui_open_tab_general(&self, ui: &mut egui::Ui, p: &mut Props, todo: &mut Vec<Do>) {
        let rows = self.ui_open_general_rows(p);
        egui::Grid::new(("propiedades-general", p.id))
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                for (label, value, link) in rows {
                    ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                        ui.label(RichText::new(label).color(c(self.theme.fg_dim)));
                    });
                    match link {
                        Some(folder) => {
                            if ui.link(&value).clicked() {
                                todo.push(Do::Go(folder));
                            }
                        }
                        None => {
                            ui.add(egui::Label::new(value).selectable(true).wrap());
                        }
                    }
                    ui.end_row();
                }
            });
    }

    /// PRO-10 to PRO-18.
    fn ui_open_tab_permissions(&self, ui: &mut egui::Ui, p: &mut Props, todo: &mut Vec<Do>) {
        let Some(owner) = p.owner else { return };
        let me = perms::current_uid();
        let can = me == Some(owner.uid) || me == Some(0);
        let mode = owner.mode;
        let single_dir = p.paths.len() == 1 && p.first.is_dir;
        egui::Grid::new(("propiedades-dueño", p.id)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(self.t("Propietario:"));
            let name = luna_platform::user_name(owner.uid).unwrap_or_else(|| owner.uid.to_string());
            ui.add(egui::Label::new(name).selectable(true));
            ui.end_row();
            ui.label(self.t("Grupo:"));
            let current = p
                .groups
                .iter()
                .find(|g| g.0 == owner.gid)
                .map(|g| g.1.clone())
                .unwrap_or_else(|| owner.gid.to_string());
            ui.add_enabled_ui(can, |ui| {
                egui::ComboBox::from_id_salt(("propiedades-grupo", p.id))
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (gid, name) in &p.groups {
                            if ui.selectable_label(*gid == owner.gid, name).clicked() && *gid != owner.gid {
                                todo.push(Do::Group(*gid));
                            }
                        }
                    });
            });
            ui.end_row();
        });
        ui.add_space(8.0);
        let last = if single_dir { "Acceso" } else { "Ejecución" };
        egui::Grid::new(("propiedades-bits", p.id)).num_columns(4).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label("");
            for head in ["Lectura", "Escritura", last] {
                ui.label(RichText::new(self.t(head)).strong());
            }
            ui.end_row();
            for (r, who) in ["Propietario", "Grupo", "Otros"].into_iter().enumerate() {
                ui.label(self.t(who));
                for col in 0..3 {
                    let bit = 0o400 >> (3 * r + col);
                    let mut on = mode & bit != 0;
                    if ui.add_enabled(can, egui::Checkbox::without_text(&mut on)).changed() {
                        todo.push(if on {
                            Do::Bits { set: bit, clear: 0 }
                        } else {
                            Do::Bits { set: 0, clear: bit }
                        });
                    }
                }
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        ui.add_enabled_ui(can, |ui| {
            if !single_dir {
                let mut exec = mode & 0o100 != 0;
                if ui.checkbox(&mut exec, self.t("Permitir ejecutar el archivo como un programa")).changed() {
                    // PRO-12: execution where the first one can read, and always the owner's.
                    todo.push(if exec {
                        Do::Bits {
                            set: ((mode & 0o444) >> 2) | 0o100,
                            clear: 0,
                        }
                    } else {
                        Do::Bits { set: 0, clear: 0o111 }
                    });
                }
            }
            ui.add_space(4.0);
            ui.label(RichText::new(self.t("Especiales")).strong());
            for (bit, label) in [
                (0o4000, "Establecer UID (setuid)"),
                (0o2000, "Establecer GID (setgid)"),
                (0o1000, "Bit pegajoso (sticky): solo el dueño puede borrar"),
            ] {
                let mut on = mode & bit != 0;
                if ui.checkbox(&mut on, self.t(label)).changed() {
                    todo.push(if on {
                        Do::Bits { set: bit, clear: 0 }
                    } else {
                        Do::Bits { set: 0, clear: bit }
                    });
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(self.t("Valor octal:"));
                let field = ui.add(
                    egui::TextEdit::singleline(&mut p.octal)
                        .id(egui::Id::unique(("propiedades-octal", p.id)))
                        .font(egui::TextStyle::Monospace)
                        .desired_width(80.0),
                );
                // PRO-14: three or four digits, applied with Intro or on leaving.
                if field.lost_focus() {
                    let text = p.octal.trim();
                    let valid = (3..=4).contains(&text.len()) && text.chars().all(|ch| ('0'..='7').contains(&ch));
                    match u32::from_str_radix(text, 8) {
                        Ok(v) if valid && v != mode & 0o7777 => todo.push(Do::Bits { set: v, clear: 0o7777 & !v }),
                        _ => p.octal = format!("{:04o}", mode & 0o7777),
                    }
                }
            });
            if single_dir {
                ui.checkbox(
                    &mut p.recursive,
                    self.t("Aplicar también a todo lo que contiene\n(a los archivos no se les añade ejecución)"),
                );
            }
        });
        if !can {
            ui.add_space(6.0);
            ui.label(RichText::new(self.t("Solo el propietario puede cambiar los permisos.")).color(c(self.theme.fg_dim)));
        }
    }

    /// PRO-19.
    fn ui_open_tab_metadata(&self, ui: &mut egui::Ui, p: &Props) {
        let Some(sections) = &p.meta else {
            ui.label(meta::reading_text(self.lang));
            return;
        };
        if sections.is_empty() {
            ui.label(meta::nothing_text(self.lang));
            return;
        }
        for (n, section) in sections.iter().enumerate() {
            ui.add_space(4.0);
            ui.label(RichText::new(&section.title).strong());
            egui::Grid::new(("propiedades-meta", p.id, n))
                .num_columns(2)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    for row in &section.rows {
                        ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                            ui.label(RichText::new(format!("{}:", row.label)).color(c(self.theme.fg_dim)));
                        });
                        match &row.link {
                            Some(url) => {
                                ui.hyperlink_to(&row.value, url);
                            }
                            None => {
                                ui.add(egui::Label::new(&row.value).selectable(true).wrap());
                            }
                        }
                        ui.end_row();
                    }
                });
        }
    }

    /// APP-23.
    fn ui_open_tab_apps(&self, ui: &mut egui::Ui, p: &mut Props, todo: &mut Vec<Do>) {
        let Some(apps) = self.ui_open.apps.as_ref() else { return };
        let chain = chain_of(&p.mime);
        let default = apps.default_for(&chain).map(|a| a.id.clone());
        let list: Vec<(String, String, String, String)> = apps
            .recommended(&chain)
            .into_iter()
            .map(|a| (a.id.clone(), a.name.clone(), a.icon.clone(), a.comment.clone()))
            .collect();
        if p.app_choice.as_ref().is_none_or(|id| !list.iter().any(|a| &a.0 == id)) {
            p.app_choice = default.clone().or_else(|| list.first().map(|a| a.0.clone()));
        }
        ui.label(fill(self.t("Aplicación predeterminada para «%1» (%2):"), &[&p.desc, &p.mime]));
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for app in &list {
            let mut label = app.1.clone();
            if default.as_deref() == Some(app.0.as_str()) {
                label.push_str(self.t("  ✓ predeterminada"));
            }
            if self
                .ui_open_list_row(ui, app, &label, p.app_choice.as_deref() == Some(app.0.as_str()))
                .clicked()
            {
                p.app_choice = Some(app.0.clone());
            }
        }
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(self.t("Otra aplicación…")).clicked() {
                todo.push(Do::OtherApp);
            }
            let can = p.app_choice.is_some() && p.app_choice != default;
            if ui.add_enabled(can, egui::Button::new(self.t("Establecer como predeterminada"))).clicked() {
                if let Some(id) = p.app_choice.clone() {
                    todo.push(Do::SetDefault(id));
                }
            }
        });
    }
}
