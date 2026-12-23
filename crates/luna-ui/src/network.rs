//! Conectar a un servidor y mostrar los recursos de red de Windows.

use crate::app::{Action, Dialog, LunaApp, Msg};
use crate::menus;
use crate::widgets::{self, Part};
use egui::{Context, Id, Key, Popup, RichText};
use luna_core::i18n::{tr, trf};
use luna_core::places::{is_inside, same_path};
use crate::servers::ServerCommand;
use luna_core::remote::{self, Protocol, RemoteLocation, Server, SmbAddress};
use luna_core::Location;
use luna_platform::NetworkShare;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Network {
    pub shares: Vec<NetworkShare>,
    pub busy: bool,
    generation: u64,
}

#[cfg(test)]
mod smb_dialog_tests {
    use super::*;
    use crate::keys_tests::{Win, CTRL};
    use egui::{vec2, Modifiers};

    #[test]
    fn red_abre_el_dialogo_y_ofrece_servidores_recientes() {
        let mut w = Win::new(&["a.txt"]);
        w.size = vec2(1100.0, 1150.0);
        let address = SmbAddress::parse(r"\\nas\documentos").unwrap();
        remote::remember(&w.app.cfg_dir, &address).unwrap();
        w.pick("Conectar a un servidor…");
        assert!(matches!(&w.app.dialog, Some(Dialog::Connect(form)) if form.recent == [address.path().display().to_string()]));
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
    }

    #[test]
    fn la_barra_de_ruta_rechaza_credenciales_sin_mostrarlas() {
        let mut w = Win::new(&["a.txt"]);
        w.press(Key::L, CTRL);
        w.write("smb://usuario:clave@nas/recurso");
        w.press(Key::Enter, Modifiers::NONE);
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { items, .. })
            if items == &["Escribe un servidor y un recurso compartido sin credenciales en la dirección."]));
        assert!(!w.app.network.busy);
    }
}

pub struct ConnectDialog {
    kind: Kind,
    /// En SMB, la ruta `\\servidor\recurso`; en los demás, el equipo (o una dirección entera).
    address: String,
    port: String,
    user: String,
    folder: String,
    recent: Vec<String>,
    focus: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Smb,
    Server(Protocol),
}

/// Adónde lleva lo escrito en el diálogo.
enum Target {
    Share(SmbAddress),
    Server(RemoteLocation),
}

impl ConnectDialog {
    fn new(config: &Path) -> ConnectDialog {
        let shares = remote::recent(config).into_iter().map(|a| a.path().to_string_lossy().into_owned());
        let recent = remote::recent_servers(config).into_iter().map(|a| a.uri()).chain(shares).collect();
        ConnectDialog { kind: Kind::Smb, address: String::new(), port: String::new(), user: String::new(), folder: String::new(), recent, focus: true }
    }

    /// Una dirección entera manda sobre el tipo elegido.
    fn target(&self) -> Option<Target> {
        let text = self.address.trim();
        if text.starts_with(r"\\") || text.starts_with("//") {
            return SmbAddress::parse(text).map(Target::Share);
        }
        if text.contains("://") {
            return match RemoteLocation::parse(text) {
                Some(at) => Some(Target::Server(at)),
                None => SmbAddress::parse(text).map(Target::Share),
            };
        }
        let Kind::Server(protocol) = self.kind else { return SmbAddress::parse(text).map(Target::Share) };
        let (host, inside) = text.split_once('/').map_or((text, ""), |(h, rest)| (h, rest));
        let port = match self.port.trim() {
            "" => None,
            p => Some(p.parse().ok()?),
        };
        let server = Server::new(protocol, self.user.trim(), host, port)?;
        let folder = self.folder.trim();
        let path = match (inside, folder) {
            ("", "") => String::new(),
            (a, "") => format!("/{a}"),
            (_, b) => format!("/{}", b.trim_start_matches('/')),
        };
        Some(Target::Server(RemoteLocation::new(server, &path)))
    }
}

#[derive(Clone, Debug)]
pub enum Command {
    Dialog,
    Connect { address: SmbAddress, new_tab: bool },
    Disconnect(NetworkShare),
    Refresh,
    Invalid,
    BadServer,
    Nfs,
}

pub fn from_uri(uri: &str) -> Command {
    match uri.split_once("://").map(|(scheme, _)| scheme.to_ascii_lowercase()).as_deref() {
        Some("smb") => SmbAddress::parse(uri).map_or(Command::Invalid, |address| Command::Connect { address, new_tab: false }),
        Some("nfs") => Command::Nfs,
        _ => Command::BadServer,
    }
}

pub struct Opened {
    directory: PathBuf,
    selected_file: Option<PathBuf>,
    recent_error: Option<String>,
}

pub enum Reply {
    Listed { generation: u64, shares: Vec<NetworkShare> },
    Connected {
        origin: (u64, Location),
        new_tab: bool,
        result: Result<Option<Opened>, String>,
    },
    Disconnected { share: NetworkShare, result: Result<(), String> },
}

fn open_share(address: &SmbAddress, config: &Path) -> Result<Option<Opened>, String> {
    if !luna_platform::connect_share(address.share())? {
        return Ok(None);
    }
    let path = address.path();
    let meta = std::fs::metadata(luna_platform::long_path(path)).map_err(|e| luna_platform::io_error_text(&e))?;
    let (directory, selected_file) = if meta.is_dir() {
        (path.to_path_buf(), None)
    } else {
        (path.parent().unwrap_or(address.share()).to_path_buf(), Some(path.to_path_buf()))
    };
    let recent_error = remote::remember(config, address).err().map(|e| luna_platform::io_error_text(&e));
    Ok(Some(Opened { directory, selected_file, recent_error }))
}

impl LunaApp {
    pub fn network_command(&mut self, command: Command) {
        match command {
            Command::Dialog => {
                let form = ConnectDialog::new(&self.cfg_dir);
                self.open_dialog(Dialog::Connect(form));
            }
            Command::Connect { address, new_tab } => self.connect_network(address, new_tab),
            Command::Disconnect(share) => self.disconnect_network(share),
            Command::Refresh => self.refresh_network(),
            Command::Invalid => self.errors(tr("Conectar a un servidor…"), vec![tr("Escribe un servidor y un recurso compartido sin credenciales en la dirección.")]),
            Command::BadServer => self.errors(tr("Conectar a un servidor…"), vec![tr("Escribe un nombre de equipo o una dirección válidos, sin contraseña.")]),
            Command::Nfs => self.errors(tr("Conectar a un servidor…"), vec![tr(if cfg!(windows) { "Luna no se conecta por NFS. Con «Cliente para NFS» activado en las características de Windows, escribe la ruta como \\\\servidor\\carpeta." } else { "Luna no se conecta por NFS. Monta la carpeta en el sistema y ábrela por su ruta." })]),
        }
    }

    pub fn refresh_network(&mut self) {
        self.network.generation += 1;
        let generation = self.network.generation;
        let (tx, waker) = (self.tx.clone(), self.waker.clone());
        std::thread::spawn(move || {
            if let Ok(shares) = luna_platform::connected_shares() {
                let _ = tx.send(Msg::Network(Reply::Listed { generation, shares }));
                waker();
            }
        });
    }

    fn connect_network(&mut self, address: SmbAddress, new_tab: bool) {
        if self.network.busy {
            return self.set_status(tr("Hay una operación de red en curso."));
        }
        self.network.busy = true;
        self.set_status(trf("Conectando con %1…", &[&address.share().to_string_lossy()]));
        let origin = (self.pane().id, self.pane().loc.clone());
        let (tx, waker, config) = (self.tx.clone(), self.waker.clone(), self.cfg_dir.clone());
        std::thread::spawn(move || {
            let result = open_share(&address, &config);
            let _ = tx.send(Msg::Network(Reply::Connected { origin, new_tab, result }));
            waker();
        });
    }

    fn disconnect_network(&mut self, share: NetworkShare) {
        if self.network.busy {
            return self.set_status(tr("Hay una operación de red en curso."));
        }
        // Salir antes de desconectar para liberar los vigilantes de los paneles.
        let panels = self.tabs.iter().enumerate().flat_map(|(t, tab)| {
            tab.panes.iter().enumerate().filter_map(|(i, pane)| {
                pane.loc.dir().is_some_and(|p| is_inside(p, share.path())).then_some((t, i))
            }).collect::<Vec<_>>()
        }).collect::<Vec<_>>();
        for (t, i) in panels {
            self.navigate(t, i, Location::Dir(self.kf.home.clone()));
        }
        self.network.busy = true;
        self.set_status(trf("Desconectando de %1…", &[&share.unc.to_string_lossy()]));
        let (tx, waker) = (self.tx.clone(), self.waker.clone());
        std::thread::spawn(move || {
            let result = luna_platform::disconnect_share(&share);
            let _ = tx.send(Msg::Network(Reply::Disconnected { share, result }));
            waker();
        });
    }

    pub fn network_reply(&mut self, message: Reply) {
        match message {
            Reply::Listed { generation, mut shares } if generation == self.network.generation => {
                shares.sort_by_key(|s| luna_core::places::path_key(s.path()));
                shares.dedup_by(|a, b| same_path(a.path(), b.path()));
                self.network.shares = shares;
            }
            Reply::Listed { .. } => {}
            Reply::Connected { origin, new_tab, result } => {
                self.network.busy = false;
                self.refresh_network();
                match result {
                    Ok(Some(opened)) => {
                        let before = self.cur_tab;
                        let current = self.pane().id == origin.0 && self.pane().loc == origin.1;
                        let here = Location::Dir(opened.directory);
                        // Pedido en otra pestaña (L10), o si mientras conectaba se ha ido a otro
                        // sitio: se abre detrás, sin quitarle a nadie la carpeta que mira.
                        let (tab, pane) = if new_tab || !current {
                            self.add_tab(here);
                            let added = self.cur_tab;
                            self.cur_tab = before;
                            (added, 0)
                        } else {
                            let pane = self.tab().active;
                            self.navigate(before, pane, here);
                            (before, pane)
                        };
                        if let Some(file) = opened.selected_file {
                            let p = &mut self.tabs[tab].panes[pane];
                            p.pending_select = vec![file];
                            p.dirty = true;
                        }
                        self.touch_settings();
                        self.set_status(tr("Conectado."));
                        if let Some(why) = opened.recent_error {
                            self.errors(tr("No se pudo guardar el servidor reciente"), vec![why]);
                        }
                    }
                    Ok(None) => self.set_status(tr("Cancelado.")),
                    Err(why) => self.errors(tr("No se pudo conectar al servidor"), vec![why]),
                }
            }
            Reply::Disconnected { share, result } => {
                self.network.busy = false;
                if result.is_ok() {
                    self.network.shares.retain(|s| !same_path(s.path(), share.path()));
                    self.set_status(tr("Desconectado."));
                } else if let Err(why) = result {
                    self.errors(tr("No se pudo desconectar del servidor"), vec![why]);
                }
                self.refresh_network();
            }
        }
    }

    pub fn connect_dialog(&mut self, ctx: &Context, form: &mut ConnectDialog, acts: &mut Vec<Action>) -> bool {
        let lk = self.look();
        let mut submit = false;
        let mut cancel = false;
        let mut target = None;
        let title = tr("Conectar a un servidor…");
        let shown = widgets::modal(ctx, "conectar-servidor", &lk, 600.0, &title, |ui, part| match part {
            Part::Body => {
                let label = |ui: &mut egui::Ui, text: &str| ui.label(RichText::new(text).font(lk.font(1.0)).color(lk.fg));
                let note = |ui: &mut egui::Ui, text: String, color| ui.add(egui::Label::new(RichText::new(text).font(lk.font(0.9)).color(color)).wrap());
                ui.horizontal_wrapped(|ui| {
                    let kinds = [
                        (Kind::Smb, tr("Carpeta compartida")),
                        (Kind::Server(Protocol::Sftp), "SFTP (SSH)".to_owned()),
                        (Kind::Server(Protocol::Ftp), "FTP".to_owned()),
                        (Kind::Server(Protocol::Ftps), "FTPS".to_owned()),
                    ];
                    for (kind, name) in kinds {
                        if widgets::outline_button(ui, &lk, &name, form.kind == kind).clicked() {
                            form.kind = kind;
                            form.focus = true;
                        }
                    }
                });
                ui.add_space(4.0);
                let server = matches!(form.kind, Kind::Server(_));
                label(ui, &if server { tr("Servidor") } else { tr("Dirección del servidor SMB") });
                let hint = if server { "equipo.local" } else { r"\\servidor\recurso" };
                let field = widgets::field(ui, &lk, Id::unique("servidor-smb"), &mut form.address, hint, 2000.0);
                if std::mem::take(&mut form.focus) {
                    field.request_focus();
                }
                let mut fields = vec![field];
                if let Kind::Server(protocol) = form.kind {
                    let ssh = protocol == Protocol::Sftp;
                    label(ui, &tr("Usuario"));
                    let blank = if ssh { tr("El de tu configuración de SSH") } else { tr("Anónimo") };
                    fields.push(widgets::field(ui, &lk, Id::unique("servidor-usuario"), &mut form.user, &blank, 2000.0));
                    label(ui, &tr("Puerto"));
                    fields.push(widgets::field(ui, &lk, Id::unique("servidor-puerto"), &mut form.port, &protocol.default_port().to_string(), 110.0));
                    label(ui, &tr("Carpeta"));
                    fields.push(widgets::field(ui, &lk, Id::unique("servidor-carpeta"), &mut form.folder, &tr("La de entrada"), 2000.0));
                }
                submit = fields.iter().any(|f| f.lost_focus()) && ctx.input(|i| i.key_pressed(Key::Enter));
                let about = match form.kind {
                    Kind::Smb => tr(if cfg!(windows) { "Windows pedirá las credenciales si las necesita." } else { "El sistema pedirá las credenciales si las necesita." }),
                    Kind::Server(Protocol::Ftp) => tr("Por FTP la contraseña y los archivos viajan sin cifrar."),
                    Kind::Server(_) => tr("La contraseña se pide si hace falta y no se guarda."),
                };
                note(ui, about, if form.kind == Kind::Server(Protocol::Ftp) { lk.pal.yellow } else { lk.muted });
                if !form.recent.is_empty() {
                    ui.add_space(6.0);
                    let list = widgets::outline_button(ui, &lk, &tr("Servidores recientes"), false);
                    menus::show(&lk, Popup::menu(&list), |m| {
                        for item in &form.recent {
                            if m.item(item.as_str(), "") {
                                form.address = item.clone();
                                form.focus = true;
                            }
                        }
                    });
                }
                target = form.target();
                if target.is_none() && !form.address.trim().is_empty() {
                    let why = if form.kind == Kind::Smb {
                        tr("Escribe un servidor y un recurso compartido sin credenciales en la dirección.")
                    } else {
                        tr("Escribe un nombre de equipo o una dirección válidos, sin contraseña.")
                    };
                    note(ui, why, lk.pal.red);
                }
            }
            Part::Foot => widgets::buttons_right(ui, |ui| {
                cancel = widgets::outline_button(ui, &lk, &tr("Cancelar"), false).clicked();
                submit |= widgets::outline_button_if(ui, &lk, &tr("Conectar"), true, target.is_some() && !self.network.busy).clicked();
            }),
            Part::Head => {}
        });
        if submit && !self.network.busy {
            match target {
                Some(Target::Share(address)) => {
                    acts.push(Action::Network(Command::Connect { address, new_tab: false }));
                    return false;
                }
                Some(Target::Server(at)) => {
                    acts.push(Action::Server(ServerCommand::Connect { at, new_tab: false }));
                    return false;
                }
                None => {}
            }
        }
        !cancel && !shown.esc
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::Win;

    /// Contra un recurso de verdad de este equipo (`cargo test -p luna-ui smb_de_verdad --
    /// --ignored`): se pide en el diálogo, se abre, sale en la barra lateral, queda entre los
    /// recientes y se desconecta desde su menú.
    #[test]
    #[ignore = "usa \\\\localhost\\Users, el recurso compartido de este equipo"]
    fn smb_de_verdad() {
        let mut w = Win::new(&[]);
        w.app.network_command(Command::Dialog);
        w.send(vec![]);
        w.write(r"\\localhost\Users");
        w.press(egui::Key::Enter, egui::Modifiers::NONE);
        w.until("la carpeta del recurso", |a| a.pane().loc == Location::Dir(PathBuf::from(r"\\localhost\Users")) && !a.pane().loading);
        w.until("el recurso en la barra", |a| a.network.shares.iter().any(|s| same_path(&s.unc, Path::new(r"\\localhost\Users"))));
        assert!(w.sees(r"\\localhost\Users"));
        assert_eq!(remote::recent(&w.app.cfg_dir).first().map(|a| a.path().to_path_buf()), Some(PathBuf::from(r"\\localhost\Users")));
        let share = w.app.network.shares.iter().find(|s| same_path(&s.unc, Path::new(r"\\localhost\Users"))).unwrap().clone();
        w.app.network_command(Command::Disconnect(share));
        w.until("desconectado", |a| !a.network.busy && !a.network.shares.iter().any(|s| same_path(&s.unc, Path::new(r"\\localhost\Users"))));
        assert_eq!(w.app.pane().loc, Location::Dir(w.app.kf.home.clone()));
    }

    #[test]
    fn un_servidor_pedido_en_otra_pestana_se_abre_detras() {
        let mut w = Win::new(&["servidor/"]);
        let origin = (w.app.pane().id, w.app.pane().loc.clone());
        let opened = Opened { directory: w.path("servidor"), selected_file: None, recent_error: None };
        w.app.network_reply(Reply::Connected { origin: origin.clone(), new_tab: true, result: Ok(Some(opened)) });
        assert_eq!((w.app.tabs.len(), w.app.cur_tab), (2, 0));
        assert_eq!(w.app.pane().loc, origin.1);
        assert_eq!(w.app.tabs[1].panes[0].loc, Location::Dir(w.path("servidor")));
    }
}
