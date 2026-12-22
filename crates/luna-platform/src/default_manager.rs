//! Luna como explorador de archivos predeterminado. Lo elige cada usuario en Ajustes y solo cambia
//! lo suyo; al quitarlo queda como estaba.
//!
//! - **Windows** no tiene una opción para esto: se hace de Luna la acción predeterminada de las
//!   carpetas y las unidades (`Directory` y `Drive`) en el registro del usuario. Lo que no es una
//!   carpeta de verdad (el Panel de control, la Papelera…) lo sigue abriendo el Explorador.
//! - **Linux**: Luna pasa a ser la aplicación de `inode/directory` y atiende a
//!   `org.freedesktop.FileManager1`, por donde piden «Mostrar en la carpeta» otros programas.

use std::path::PathBuf;

/// Cómo está ahora.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefaultManager {
    /// Esta Luna abre las carpetas.
    pub folders: bool,
    /// Esta Luna se abre con `Win+E`. Solo en Windows.
    pub win_e: bool,
    /// Las abre otra copia de Luna, que está aquí.
    pub other: Option<PathBuf>,
    /// Está instalada como programa: no se va a mover de sitio.
    pub installed: bool,
}

/// El argumento con el que se deja como estaba a todos los usuarios, al desinstalar.
pub const FORGET_USERS: &str = "--forget-users";
/// El argumento con el que Luna atiende a `org.freedesktop.FileManager1`.
pub const SERVICE: &str = "--file-manager-service";
/// El argumento con el que Luna espera, al iniciar sesión, a quitarle `Win+E` al Explorador.
pub const FREE_WIN_E: &str = "--free-win-e";

pub fn default_manager() -> DefaultManager {
    imp::default_manager()
}

/// Hace que Luna abra las carpetas o lo deja como estaba. `label`: cómo se llama la acción en el
/// menú del Explorador.
pub fn set_default_manager(on: bool, label: &str) -> Result<(), String> {
    imp::set_default_manager(on, label)
}

/// Abre Luna con `Win+E` o lo deja como estaba.
pub fn set_win_e(on: bool) -> Result<(), String> {
    imp::set_win_e(on)
}

/// Si `Win+E` tiene que abrir esta Luna y el Explorador se lo ha quedado, se lo quita. Es rápido:
/// se mira cada vez que se abre o se usa Luna.
pub fn free_win_e() {
    #[cfg(windows)]
    imp::free_win_e();
}

/// Lo mismo al iniciar sesión: espera a que el Explorador se lo quede, que tarda unos segundos.
pub fn wait_to_free_win_e() {
    #[cfg(windows)]
    imp::wait_to_free_win_e();
}

/// Al desinstalar: ninguno de los usuarios con la sesión abierta se queda con esta Luna para abrir
/// las carpetas. Necesita permiso de administrador.
pub fn forget_users() {
    imp::forget_users();
}

#[cfg(windows)]
mod imp {
    use super::DefaultManager;
    use crate::win::{pcw, wide};
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use windows::core::PWSTR;
    use windows::Win32::Foundation::*;
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows::Win32::System::Registry::*;
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

    /// La acción de Luna. El instalador la pone para todos los usuarios con este mismo nombre; al
    /// desinstalar desaparece, y con ella el efecto en quien la tuviera como predeterminada: Windows
    /// vuelve al Explorador si la acción no existe.
    const VERB: &str = "luna";
    const KINDS: [&str; 2] = ["Directory", "Drive"];
    /// Lo que abre `Win+E`.
    const WIN_E: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command";
    /// Con esto, Windows no mira la orden: se deja en blanco para que la mire.
    const DELEGATE: &str = "DelegateExecute";
    /// Aquí apunta el Explorador, unos segundos después de iniciar sesión, la ventana que atiende
    /// `Win+E`. Mientras esté, Windows 11 la avisa a ella y no mira la acción de `WIN_E`; sin ella,
    /// vuelve a mirarla. Lo apunta una sola vez, y la clave desaparece al cerrar la sesión.
    const DIRECT: (&str, &str) = ("DirectLaunchHandlers", "microsoft.windows.explorer");
    /// Lo que se abre al iniciar sesión.
    const STARTUP: (&str, &str) = ("Run", "Luna");
    const CURRENT_VERSION: &str = r"Software\Microsoft\Windows\CurrentVersion";

    /// Una rama del registro.
    #[derive(Clone)]
    pub(super) struct Branch {
        root: HKEY,
        path: String,
    }

    impl Branch {
        pub(super) fn new(root: HKEY, path: impl Into<String>) -> Branch {
            Branch { root, path: path.into() }
        }

        fn key(&self, sub: &str) -> Vec<u16> {
            wide(format!(r"{}\{sub}", self.path))
        }

        /// Un texto; el valor sin nombre es `""`.
        pub(super) fn get(&self, sub: &str, name: &str) -> Option<String> {
            let (key, name) = (self.key(sub), wide(name));
            let mut size = 0u32;
            let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
            unsafe {
                if RegGetValueW(self.root, pcw(&key), pcw(&name), flags, None, None, Some(&mut size)) != ERROR_SUCCESS {
                    return None;
                }
                let mut buf = vec![0u16; size as usize / 2 + 1];
                size = buf.len() as u32 * 2;
                if RegGetValueW(self.root, pcw(&key), pcw(&name), flags, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size)) != ERROR_SUCCESS {
                    return None;
                }
                let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
                Some(String::from_utf16_lossy(&buf[..end]))
            }
        }

        /// ¿Está ese valor, sea del tipo que sea?
        fn has(&self, sub: &str, name: &str) -> bool {
            let (key, name) = (self.key(sub), wide(name));
            unsafe { RegGetValueW(self.root, pcw(&key), pcw(&name), RRF_RT_ANY, None, None, None) == ERROR_SUCCESS }
        }

        /// Hace falta la clave, la crea.
        pub(super) fn set(&self, sub: &str, name: &str, value: &str) -> Result<(), String> {
            let (key, name, value) = (self.key(sub), wide(name), wide(value));
            let r = unsafe { RegSetKeyValueW(self.root, pcw(&key), pcw(&name), REG_SZ.0, Some(value.as_ptr() as *const c_void), value.len() as u32 * 2) };
            r.ok().map_err(|e| e.message())
        }

        fn unset(&self, sub: &str, name: &str) {
            let (key, name) = (self.key(sub), wide(name));
            let _ = unsafe { RegDeleteKeyValueW(self.root, pcw(&key), pcw(&name)) };
        }

        /// Quita la clave con todo lo que tiene dentro.
        pub(super) fn remove(&self, sub: &str) {
            let key = self.key(sub);
            let _ = unsafe { RegDeleteTreeW(self.root, pcw(&key)) };
        }

        /// Quita la clave si está vacía y, si lo están, las que la contienen.
        fn prune(&self, sub: &str) {
            let mut left = Some(sub);
            while let Some(sub) = left.filter(|s| self.remove_empty(&self.key(s))) {
                left = sub.rsplit_once('\\').map(|(up, _)| up);
            }
        }

        /// Quita una clave solo si no tiene nada.
        fn remove_empty(&self, key: &[u16]) -> bool {
            let (mut keys, mut values) = (0u32, 0u32);
            unsafe {
                let mut h = HKEY::default();
                if RegOpenKeyExW(self.root, pcw(key), None, KEY_READ, &mut h) != ERROR_SUCCESS {
                    return false;
                }
                let r = RegQueryInfoKeyW(h, None, None, None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None);
                let _ = RegCloseKey(h);
                r == ERROR_SUCCESS && keys + values == 0 && RegDeleteKeyW(self.root, pcw(key)) == ERROR_SUCCESS
            }
        }
    }

    /// Lo de un usuario: sus clases, lo que apunta Luna para poder deshacerlo, las clases del equipo,
    /// lo que se abre con su sesión y lo que apunta el Explorador en ella.
    pub(super) struct User {
        pub(super) classes: Branch,
        pub(super) notes: Branch,
        pub(super) machine: Branch,
        pub(super) startup: Branch,
        pub(super) session: Branch,
    }

    /// Donde se apunta lo que había antes, dentro de `notes`.
    const BEFORE: &str = "Antes";

    /// El programa de una orden: `"C:\…\luna.exe" "%1"`.
    pub(super) fn program(command: &str) -> Option<PathBuf> {
        let c = command.trim();
        let exe = match c.strip_prefix('"') {
            Some(rest) => rest.split('"').next()?,
            None => c.split(' ').next()?,
        };
        (!exe.is_empty()).then(|| PathBuf::from(exe))
    }

    fn same(a: &Path, b: &Path) -> bool {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    }

    fn is_luna(exe: &Path) -> bool {
        exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("luna.exe"))
    }

    impl User {
        fn current() -> User {
            User {
                classes: Branch::new(HKEY_CURRENT_USER, r"Software\Classes"),
                notes: Branch::new(HKEY_CURRENT_USER, r"Software\Luna"),
                machine: Branch::new(HKEY_LOCAL_MACHINE, r"Software\Classes"),
                startup: Branch::new(HKEY_CURRENT_USER, CURRENT_VERSION),
                session: Branch::new(HKEY_CURRENT_USER, session_info(CURRENT_VERSION)),
            }
        }

        /// Los apuntes, fuera cuando ya no apuntan nada.
        fn tidy_notes(&self) {
            self.notes.prune(BEFORE);
            self.notes.remove_empty(&wide(&self.notes.path));
        }

        fn command(kind: &str) -> String {
            format!(r"{kind}\shell\{VERB}\command")
        }

        /// La Luna que abre ese tipo de carpeta, si es una Luna.
        fn opener(&self, kind: &str) -> Option<PathBuf> {
            if self.classes.get(&format!(r"{kind}\shell"), "")? != VERB {
                return None;
            }
            let command = Self::command(kind);
            program(&self.classes.get(&command, "").or_else(|| self.machine.get(&command, ""))?)
        }

        fn installed(&self, exe: &Path) -> bool {
            KINDS.iter().all(|k| self.machine.get(&Self::command(k), "").and_then(|c| program(&c)).is_some_and(|p| same(&p, exe)))
        }

        pub(super) fn state(&self, exe: &Path) -> DefaultManager {
            let openers: Vec<Option<PathBuf>> = KINDS.iter().map(|k| self.opener(k)).collect();
            let folders = openers.iter().all(|o| o.as_ref().is_some_and(|p| same(p, exe)));
            DefaultManager {
                folders,
                win_e: self.has_win_e(exe),
                other: openers.into_iter().flatten().find(|p| !same(p, exe) && p.is_file()),
                installed: self.installed(exe),
            }
        }

        pub(super) fn set_folders(&self, on: bool, exe: &Path, label: &str) -> Result<(), String> {
            let installed = self.installed(exe);
            for kind in KINDS {
                let shell = format!(r"{kind}\shell");
                let verb = format!(r"{shell}\{VERB}");
                let now = self.classes.get(&shell, "");
                if on {
                    // Primero la acción: Windows no se queda en ningún momento sin saber qué hacer.
                    if installed {
                        self.classes.remove(&verb);
                    } else {
                        let exe = exe.to_string_lossy();
                        self.classes.set(&verb, "", label)?;
                        self.classes.set(&verb, "Icon", &format!("\"{exe}\",0"))?;
                        self.classes.set(&format!(r"{verb}\command"), "", &format!("\"{exe}\" \"%1\""))?;
                    }
                    if now.as_deref() != Some(VERB) {
                        self.notes.set(BEFORE, kind, now.as_deref().unwrap_or_default())?;
                        self.classes.set(&shell, "", VERB)?;
                    }
                } else {
                    if now.as_deref() == Some(VERB) {
                        match self.notes.get(BEFORE, kind).filter(|b| !b.is_empty()) {
                            Some(before) => self.classes.set(&shell, "", &before)?,
                            None => self.classes.unset(&shell, ""),
                        }
                    }
                    self.classes.remove(&verb);
                    self.classes.prune(&shell);
                    self.notes.unset(BEFORE, kind);
                    self.tidy_notes();
                }
            }
            Ok(())
        }

        fn has_win_e(&self, exe: &Path) -> bool {
            self.classes.get(WIN_E, "").and_then(|c| program(&c)).is_some_and(|p| same(&p, exe))
        }

        /// Quita de en medio la ventana del Explorador y deja puesto que se haga en cada sesión.
        /// Solo si hace falta: en un Windows que no la usa, Luna no se abre al iniciar sesión.
        pub(super) fn free_win_e(&self, exe: &Path) -> bool {
            if !self.has_win_e(exe) || !self.session.has(DIRECT.0, DIRECT.1) {
                return false;
            }
            let order = format!("\"{}\" {}", exe.to_string_lossy(), super::FREE_WIN_E);
            if self.startup.get(STARTUP.0, STARTUP.1).as_deref() != Some(&order) {
                let _ = self.startup.set(STARTUP.0, STARTUP.1, &order);
            }
            self.session.unset(DIRECT.0, DIRECT.1);
            true
        }

        /// No se abre nada más al iniciar sesión. Lo de otra copia de Luna se deja.
        fn leave_startup(&self, ours: impl Fn(&Path) -> bool) {
            if self.startup.get(STARTUP.0, STARTUP.1).and_then(|c| program(&c)).is_some_and(|p| ours(&p)) {
                self.startup.unset(STARTUP.0, STARTUP.1);
            }
        }

        pub(super) fn set_win_e(&self, on: bool, exe: &Path) -> Result<(), String> {
            let now = self.classes.get(WIN_E, "");
            let ours = now.as_deref().and_then(program).is_some_and(|p| is_luna(&p));
            const NOTES: [(&str, &str); 2] = [("WinE", ""), ("WinE.Delegate", DELEGATE)];
            if on {
                if !ours {
                    for (note, name) in NOTES {
                        match self.classes.get(WIN_E, name) {
                            Some(v) => self.notes.set(BEFORE, note, &v)?,
                            None => self.notes.unset(BEFORE, note),
                        }
                    }
                }
                self.classes.set(WIN_E, "", &format!("\"{}\"", exe.to_string_lossy()))?;
                self.classes.set(WIN_E, DELEGATE, "")?;
                self.free_win_e(exe);
                return Ok(());
            }
            self.leave_startup(is_luna);
            if ours {
                for (note, name) in NOTES {
                    match self.notes.get(BEFORE, note) {
                        Some(v) => self.classes.set(WIN_E, name, &v)?,
                        None => self.classes.unset(WIN_E, name),
                    }
                    self.notes.unset(BEFORE, note);
                }
                self.classes.prune(WIN_E);
                self.tidy_notes();
            }
            Ok(())
        }

        /// Quita `exe` de donde esté. Lo de otra copia de Luna se deja.
        pub(super) fn forget(&self, exe: &Path) {
            let state = self.state(exe);
            if KINDS.iter().any(|k| self.opener(k).is_some_and(|p| same(&p, exe))) {
                let _ = self.set_folders(false, exe, "");
            }
            if state.win_e {
                let _ = self.set_win_e(false, exe);
            }
            self.leave_startup(|p| same(p, exe));
        }
    }

    /// Lo que apunta el Explorador en esta sesión de Windows.
    fn session_info(current_version: &str) -> String {
        let mut id = 0u32;
        let _ = unsafe { ProcessIdToSessionId(std::process::id(), &mut id) };
        format!(r"{current_version}\Explorer\SessionInfo\{id}")
    }

    fn exe() -> Result<PathBuf, String> {
        std::env::current_exe().map(crate::plain_path).map_err(|e| crate::io_error_text(&e))
    }

    /// El Explorador vuelve a mirar con qué se abre cada cosa.
    fn tell_explorer() {
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }

    pub fn default_manager() -> DefaultManager {
        exe().map(|e| User::current().state(&e)).unwrap_or_default()
    }

    pub fn set_default_manager(on: bool, label: &str) -> Result<(), String> {
        let r = User::current().set_folders(on, &exe()?, label);
        tell_explorer();
        r
    }

    pub fn set_win_e(on: bool) -> Result<(), String> {
        let r = User::current().set_win_e(on, &exe()?);
        tell_explorer();
        r
    }

    pub fn free_win_e() {
        if let Ok(exe) = exe() {
            User::current().free_win_e(&exe);
        }
    }

    pub fn wait_to_free_win_e() {
        let Ok(exe) = exe() else { return };
        let user = User::current();
        // Diez minutos, por si el inicio de sesión va muy lento.
        for _ in 0..600 {
            if !user.has_win_e(&exe) || user.free_win_e(&exe) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }

    pub fn forget_users() {
        let Ok(exe) = exe() else { return };
        for i in 0..1024u32 {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            if unsafe { RegEnumKeyExW(HKEY_USERS, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) } != ERROR_SUCCESS {
                break;
            }
            let sid = String::from_utf16_lossy(&name[..len as usize]);
            // Las clases de cada usuario están en su propia rama, `<SID>_Classes`.
            if sid.ends_with("_Classes") {
                continue;
            }
            let user = User {
                classes: Branch::new(HKEY_USERS, format!("{sid}_Classes")),
                notes: Branch::new(HKEY_USERS, format!(r"{sid}\Software\Luna")),
                machine: Branch::new(HKEY_LOCAL_MACHINE, r"Software\Classes"),
                startup: Branch::new(HKEY_USERS, format!(r"{sid}\{CURRENT_VERSION}")),
                session: Branch::new(HKEY_USERS, session_info(&format!(r"{sid}\{CURRENT_VERSION}"))),
            };
            user.forget(&exe);
        }
        tell_explorer();
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Un usuario de mentira, en una rama aparte del registro que se borra al acabar.
        struct Fake(User, Branch);

        impl Fake {
            fn new(name: &str) -> Fake {
                let base = format!(r"Software\LunaPruebas\{}-{name}", std::process::id());
                let at = |s: &str| Branch::new(HKEY_CURRENT_USER, format!(r"{base}\{s}"));
                Fake(User { classes: at("Clases"), notes: at("Luna"), machine: at("Equipo"), startup: at("Inicio"), session: at("Sesion") }, Branch::new(HKEY_CURRENT_USER, base))
            }

            fn exists(&self, sub: &str) -> bool {
                let key = self.0.classes.key(sub);
                let mut h = HKEY::default();
                let found = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, pcw(&key), None, KEY_READ, &mut h) } == ERROR_SUCCESS;
                if found {
                    let _ = unsafe { RegCloseKey(h) };
                }
                found
            }
        }

        impl Drop for Fake {
            fn drop(&mut self) {
                let key = wide(&self.1.path);
                let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, pcw(&key)) };
                // Solo si no queda la de otra prueba.
                let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, pcw(&wide(r"Software\LunaPruebas"))) };
            }
        }

        fn luna() -> PathBuf {
            PathBuf::from(r"C:\Archivos de programa\Luna\luna.exe")
        }

        #[test]
        fn el_programa_de_una_orden() {
            assert_eq!(program(r#""C:\a b\luna.exe" "%1""#), Some(PathBuf::from(r"C:\a b\luna.exe")));
            assert_eq!(program(r"C:\x\luna.exe %1"), Some(PathBuf::from(r"C:\x\luna.exe")));
            assert_eq!(program(""), None);
        }

        #[test]
        fn se_pone_y_se_quita_sin_dejar_nada() {
            let f = Fake::new("limpio");
            let u = &f.0;
            assert_eq!(u.state(&luna()), DefaultManager::default());
            u.set_folders(true, &luna(), "Abrir en Luna").unwrap();
            assert!(u.state(&luna()).folders);
            for kind in KINDS {
                assert_eq!(u.classes.get(&format!(r"{kind}\shell"), "").as_deref(), Some("luna"));
                assert_eq!(u.classes.get(&format!(r"{kind}\shell\luna\command"), "").as_deref(), Some(r#""C:\Archivos de programa\Luna\luna.exe" "%1""#));
            }
            // Pedirlo dos veces no olvida cómo estaba.
            u.set_folders(true, &luna(), "Abrir en Luna").unwrap();
            u.set_folders(false, &luna(), "").unwrap();
            assert_eq!(u.state(&luna()), DefaultManager::default());
            assert!(!f.exists("Directory") && !f.exists("Drive"));
            assert_eq!(u.notes.get(BEFORE, "Directory"), None);
        }

        #[test]
        fn vuelve_el_que_habia_y_lo_ajeno_no_se_toca() {
            let f = Fake::new("otro");
            let u = &f.0;
            u.classes.set(r"Directory\shell", "", "openinfiles").unwrap();
            u.classes.set(r"Directory\shell\openinfiles\command", "", "files.exe").unwrap();
            u.classes.set(r"Drive\shell\ajeno", "", "Otro").unwrap();
            u.set_folders(true, &luna(), "Abrir en Luna").unwrap();
            u.set_folders(false, &luna(), "").unwrap();
            assert_eq!(u.classes.get(r"Directory\shell", "").as_deref(), Some("openinfiles"));
            assert_eq!(u.classes.get(r"Directory\shell\openinfiles\command", "").as_deref(), Some("files.exe"));
            assert_eq!(u.classes.get(r"Drive\shell\ajeno", "").as_deref(), Some("Otro"));
            assert_eq!(u.classes.get(r"Drive\shell", ""), None);
            // Quitarlo cuando manda otro no le quita el sitio.
            u.set_folders(false, &luna(), "").unwrap();
            assert_eq!(u.classes.get(r"Directory\shell", "").as_deref(), Some("openinfiles"));
        }

        #[test]
        fn instalada_usa_la_accion_del_equipo() {
            let f = Fake::new("instalada");
            let u = &f.0;
            // Una copia suelta que ya abría las carpetas.
            let loose = std::env::current_exe().unwrap();
            u.set_folders(true, &loose, "Abrir en Luna").unwrap();
            for kind in KINDS {
                u.machine.set(&format!(r"{kind}\shell\luna\command"), "", r#""C:\Archivos de programa\Luna\luna.exe" "%1""#).unwrap();
            }
            let s = u.state(&luna());
            assert!(s.installed && !s.folders);
            assert_eq!(s.other, Some(loose));
            u.set_folders(true, &luna(), "Abrir en Luna").unwrap();
            assert_eq!(u.state(&luna()), DefaultManager { folders: true, installed: true, ..Default::default() });
            assert!(!f.exists(r"Directory\shell\luna"), "basta con la del equipo");
        }

        #[test]
        fn win_e() {
            let f = Fake::new("wine");
            let u = &f.0;
            u.set_win_e(true, &luna()).unwrap();
            assert!(u.state(&luna()).win_e);
            assert_eq!(u.classes.get(WIN_E, "").as_deref(), Some(r#""C:\Archivos de programa\Luna\luna.exe""#));
            assert_eq!(u.classes.get(WIN_E, DELEGATE).as_deref(), Some(""));
            u.set_win_e(false, &luna()).unwrap();
            assert!(!f.exists("CLSID"));
            // El de otro programa vuelve; y si ahora manda otro, no se le quita.
            u.classes.set(WIN_E, "", "files.exe").unwrap();
            u.set_win_e(true, &luna()).unwrap();
            u.set_win_e(true, &luna()).unwrap();
            u.set_win_e(false, &luna()).unwrap();
            u.set_win_e(false, &luna()).unwrap();
            assert_eq!(u.classes.get(WIN_E, "").as_deref(), Some("files.exe"));
            assert_eq!(u.classes.get(WIN_E, DELEGATE), None);
        }

        /// La ventana que apunta el Explorador para `Win+E` se quita en cada sesión, y solo con la
        /// opción puesta.
        #[test]
        fn win_e_directo() {
            let f = Fake::new("directo");
            let u = &f.0;
            let order = r#""C:\Archivos de programa\Luna\luna.exe" --free-win-e"#;
            let explorer = || u.session.set(DIRECT.0, DIRECT.1, "131410").unwrap();
            let startup = || u.startup.get(STARTUP.0, STARTUP.1);
            // Un Windows que no la usa: nada que abrir al iniciar sesión.
            u.set_win_e(true, &luna()).unwrap();
            assert_eq!(startup(), None);
            explorer();
            assert!(u.free_win_e(&luna()) && !u.free_win_e(&luna()));
            assert!(!u.session.has(DIRECT.0, DIRECT.1));
            assert_eq!(startup().as_deref(), Some(order));
            // Otra copia de Luna no toca lo de esta.
            explorer();
            assert!(!u.free_win_e(Path::new(r"D:\luna.exe")));
            u.forget(Path::new(r"D:\luna.exe"));
            assert_eq!(startup().as_deref(), Some(order));
            u.set_win_e(false, &luna()).unwrap();
            assert!(!u.free_win_e(&luna()) && u.session.has(DIRECT.0, DIRECT.1));
            assert_eq!(startup(), None);
            // Se quita al marcar la opción, y al desinstalar no queda nada.
            u.set_win_e(true, &luna()).unwrap();
            assert!(!u.session.has(DIRECT.0, DIRECT.1) && startup().is_some());
            u.forget(&luna());
            assert_eq!(startup(), None);
        }

        #[test]
        fn al_desinstalar_se_deja_lo_de_otra_copia() {
            let f = Fake::new("adios");
            let u = &f.0;
            let other = PathBuf::from(r"D:\luna.exe");
            u.set_folders(true, &other, "Abrir en Luna").unwrap();
            u.set_win_e(true, &luna()).unwrap();
            u.forget(&luna());
            assert!(u.state(&other).folders && !u.state(&luna()).win_e);
            u.forget(&other);
            assert!(!f.exists("Directory") && !f.exists("CLSID"));
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::DefaultManager;

    pub fn default_manager() -> DefaultManager {
        crate::linux_apps::default_manager()
    }

    pub fn set_default_manager(on: bool, _label: &str) -> Result<(), String> {
        crate::linux_apps::set_default_manager(on)
    }

    pub fn set_win_e(_on: bool) -> Result<(), String> {
        Err("no disponible en este sistema".into())
    }

    /// Una aplicación desinstalada deja de contar sola: el escritorio pasa a la siguiente.
    pub fn forget_users() {}
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use super::DefaultManager;

    pub fn default_manager() -> DefaultManager {
        DefaultManager::default()
    }

    pub fn set_default_manager(_on: bool, _label: &str) -> Result<(), String> {
        Err("no disponible en este sistema".into())
    }

    pub fn set_win_e(_on: bool) -> Result<(), String> {
        Err("no disponible en este sistema".into())
    }

    pub fn forget_users() {}
}
