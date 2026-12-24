//! Integración extra con Windows (WIN32-09, 22, 23, 25, 26, 29, 30).
//!
//! CONTRATO con `luna-ui` (no cambiar las firmas públicas). En sistemas que no son Windows,
//! las funciones devuelven vacío o error.

use crate::DiskError;
use std::path::{Path, PathBuf};

#[cfg(windows)]
pub(crate) use imp::app_window;

/// El nombre de este equipo, tal como se anuncia en la red local.
pub fn host_name() -> String {
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        std::fs::read_to_string("/proc/sys/kernel/hostname")
            .or_else(|_| std::fs::read_to_string("/etc/hostname"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| std::env::var("HOSTNAME").unwrap_or_default())
    }
}

/// Identificador de modelo de aplicación (AppUserModelID) de Luna. La barra de tareas agrupa
/// las ventanas y asocia la lista de accesos (WIN32-30) por este identificador.
pub const APP_USER_MODEL_ID: &str = "Luna.GestorDeArchivos";

/// Fija `APP_USER_MODEL_ID` para el proceso. Hay que llamarla al arrancar, ANTES de crear
/// ninguna ventana. La lista de accesos no fija identificador propio: usa el del proceso, así
/// que funciona igual se llame o no a esta función (pero conviene llamarla).
pub fn set_app_user_model_id() {
    imp::set_app_user_model_id();
}

/// Menú contextual clásico de Windows («Más opciones de Windows», WIN32-22) en la posición de
/// pantalla `screen_pos` (píxeles físicos). Bloquea hasta que se cierra. Devuelve `true` si se
/// ejecutó alguna orden (la interfaz actualiza).
///
/// Hay que llamarla desde el hilo de la ventana. Todas las rutas deben estar en la misma
/// carpeta; las que no compartan carpeta con la primera se ignoran.
pub fn show_shell_menu(paths: &[PathBuf], screen_pos: (i32, i32)) -> bool {
    imp::show_shell_menu(paths, screen_pos)
}

/// Aplicación registrada para abrir un tipo (WIN32-23).
#[derive(Debug, Clone)]
pub struct OpenWithApp {
    pub name: String,
    /// Identificador opaco para `open_with_app`.
    pub id: String,
    /// Donde está su icono: el programa, o una imagen en las de la tienda.
    pub icon: Option<PathBuf>,
    /// ¿Es la predeterminada?
    pub default: bool,
}

/// Aplicaciones recomendadas para abrir `path`, la predeterminada primero.
pub fn open_with_apps(path: &Path) -> Vec<OpenWithApp> {
    imp::open_with_apps(path, true)
}

/// Las mismas aplicaciones, sin buscar iconos para los menús de texto.
pub fn open_with_choices(path: &Path) -> Vec<OpenWithApp> {
    imp::open_with_apps(path, false)
}

/// Abre `paths` con la aplicación `id`.
pub fn open_with_app(paths: &[PathBuf], id: &str) -> Result<(), String> {
    imp::open_with_app(paths, id)
}

/// Expulsa con seguridad una unidad extraíble (WIN32-26); en Linux también desmonta las demás. Dice
/// si ya se puede desenchufar. Bloquea hasta que todo lo escrito está en el disco.
pub fn eject_drive(root: &Path) -> Result<bool, DiskError> {
    imp::eject_drive(root)
}

/// Monta un disco sin montar y da su carpeta; si está cifrado, lo abre con `secret`. Bloquea, y el
/// sistema puede pedir permiso.
pub fn mount_volume(device: &Path, secret: Option<&str>) -> Result<PathBuf, DiskError> {
    imp::mount_volume(device, secret)
}

/// Progreso en el icono de la barra de tareas (WIN32-30). `None` lo quita.
/// Hay que llamarla desde el hilo de la ventana; repetir el mismo valor no cuesta nada.
pub fn set_taskbar_progress(fraction: Option<f32>) {
    imp::set_taskbar_progress(fraction);
}

/// Distribuciones de WSL instaladas (WIN32-29), como rutas `\\wsl.localhost\<nombre>`: la
/// predeterminada, la primera.
pub fn wsl_distros() -> Vec<PathBuf> {
    imp::wsl_distros()
}

/// Carpeta de la caché de miniaturas de Luna (`%LOCALAPPDATA%\Luna\thumbnails`).
pub fn thumbnail_cache_dir() -> Option<PathBuf> {
    imp::thumbnail_cache_dir()
}

/// Ejecuta `exe args…` como administrador (UAC) y espera a que termine (WIN32-25).
/// Devuelve el código de salida; error si el usuario dice que no.
/// Bloquea: conviene llamarla desde un hilo de trabajo.
pub fn run_elevated_and_wait(exe: &Path, args: &[String]) -> Result<i32, String> {
    imp::run_elevated_and_wait(exe, args)
}

/// Programas que tienen abierto `path` (Restart Manager, WIN32-09), para el mensaje de error.
pub fn in_use_by(path: &Path) -> Vec<String> {
    imp::in_use_by(path)
}

/// Lista de accesos de la barra de tareas: carpetas frecuentes y «Ventana nueva» (WIN32-30).
/// Cada carpeta lanza el ejecutable actual con la carpeta como único argumento; «Ventana nueva»,
/// con `--new-window`.
pub fn update_jump_list(folders: &[PathBuf]) {
    imp::update_jump_list(folders);
}

/// Cita un argumento según las reglas de `CommandLineToArgvW`.
pub fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '\n', '\u{b}', '"']) {
        return a.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in a.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                // Las barras antes de una comilla se doblan y la comilla se escapa.
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    // Las barras finales van delante de la comilla de cierre: se doblan.
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

// ---------------------------------------------------------------------------
// Windows

#[cfg(windows)]
pub(crate) mod imp {
    use super::{quote_arg, OpenWithApp, APP_USER_MODEL_ID};
    use crate::{ComGuard, DiskError};
    use std::cell::RefCell;
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    use windows::core::{Interface, BOOL, GUID, PCSTR, PCWSTR, PSTR, PWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Storage::FileSystem::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Ioctl::*;
    use windows::Win32::System::Registry::*;
    use windows::Win32::System::RestartManager::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetKeyState, VK_CONTROL, VK_SHIFT};
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection, ITEMIDLIST};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    // -----------------------------------------------------------------------
    // Utilidades (copias locales de las de `win.rs`, que son privadas)

    pub fn thumbnail_cache_dir() -> Option<PathBuf> {
        std::env::var_os("LUNA_CACHE_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Luna")))
            .map(|p| p.join("thumbnails"))
    }

    fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
    }

    fn pcw(v: &[u16]) -> PCWSTR {
        PCWSTR(v.as_ptr())
    }

    fn from_wide_buf(buf: &[u16]) -> String {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..n])
    }

    /// Copia un `PWSTR` reservado con CoTaskMemAlloc y lo libera.
    unsafe fn take_pwstr(p: PWSTR) -> String {
        if p.is_null() {
            return String::new();
        }
        let s = String::from_utf16_lossy(unsafe { p.as_wide() });
        unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
        s
    }

    /// Ventana principal de Luna: la activa del hilo o, si no, la primera ventana visible y sin
    /// dueño del proceso (a diferencia de `owner_window()` de `win.rs`, nunca devuelve una
    /// ventana de otro programa).
    pub(crate) fn app_window() -> Option<HWND> {
        unsafe {
            let h = GetActiveWindow();
            if !h.is_invalid() {
                return Some(h);
            }
            struct Find {
                pid: u32,
                found: HWND,
            }
            unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
                let f = unsafe { &mut *(l.0 as *mut Find) };
                let mut pid = 0u32;
                unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
                if pid == f.pid
                    && unsafe { IsWindowVisible(h) }.as_bool()
                    && unsafe { GetWindow(h, GW_OWNER) }.map_or(true, |o| o.is_invalid())
                {
                    f.found = h;
                    return BOOL(0);
                }
                BOOL(1)
            }
            let mut f = Find { pid: GetCurrentProcessId(), found: HWND::default() };
            let _ = EnumWindows(Some(cb), LPARAM(&mut f as *mut Find as isize));
            (!f.found.is_invalid()).then_some(f.found)
        }
    }

    /// PIDL absolutos de unas rutas; se liberan al soltarlos.
    struct Pidls(Vec<*mut ITEMIDLIST>);

    impl Pidls {
        fn parse(paths: &[PathBuf]) -> Pidls {
            let mut v = Vec::new();
            for p in paths {
                let w = wide(p);
                let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
                unsafe {
                    if SHParseDisplayName(pcw(&w), None, &mut pidl, 0, None).is_ok() && !pidl.is_null() {
                        v.push(pidl);
                    }
                }
            }
            Pidls(v)
        }

        fn consts(&self) -> Vec<*const ITEMIDLIST> {
            self.0.iter().map(|p| *p as *const ITEMIDLIST).collect()
        }
    }

    impl Drop for Pidls {
        fn drop(&mut self) {
            for p in &self.0 {
                unsafe { CoTaskMemFree(Some(*p as *const c_void)) };
            }
        }
    }

    /// `IDataObject` del Shell con unas rutas (para «Abrir con»).
    fn data_object(paths: &[PathBuf]) -> Result<IDataObject, String> {
        let pidls = Pidls::parse(paths);
        if pidls.0.is_empty() {
            return Err("no se encuentran los archivos".into());
        }
        unsafe {
            let arr = SHCreateShellItemArrayFromIDLists(&pidls.consts()).map_err(|e| e.message())?;
            arr.BindToHandler(None, &BHID_DataObject).map_err(|e| e.message())
        }
    }

    fn same_dir(a: Option<&Path>, b: Option<&Path>) -> bool {
        match (a, b) {
            (Some(a), Some(b)) => a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase(),
            (None, None) => true,
            _ => false,
        }
    }

    // -----------------------------------------------------------------------
    // AppUserModelID

    pub fn set_app_user_model_id() {
        let w = wide(APP_USER_MODEL_ID);
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(pcw(&w));
        }
    }

    // -----------------------------------------------------------------------
    // Menú contextual clásico (WIN32-22)

    const ID_FIRST: u32 = 1;
    const ID_LAST: u32 = 0x7FFF;
    const SUBCLASS_ID: usize = 0x4C55_4E41; // «LUNA»
    const CMIC_MASK_UNICODE: u32 = 0x0000_4000;
    // `GetDriveTypeW` (en `WindowsProgramming`, que no hace falta activar por esto).
    const DRIVE_CDROM: u32 = 5;

    /// Interfaces del menú abierto, para reenviarles los mensajes de dibujo y de submenús.
    struct MenuHost {
        cm2: Option<IContextMenu2>,
        cm3: Option<IContextMenu3>,
    }

    /// Subclase temporal de la ventana de Luna mientras el menú está abierto: winit es dueño
    /// del procedimiento de ventana, así que los mensajes del menú (submenús de «Enviar a»,
    /// «Abrir con», 7-Zip…) se reenvían aquí a `IContextMenu3::HandleMenuMsg2`.
    unsafe extern "system" fn menu_subclass(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _id: usize,
        data: usize,
    ) -> LRESULT {
        let host = unsafe { &*(data as *const MenuHost) };
        let for_menu = match msg {
            WM_INITMENUPOPUP | WM_MENUCHAR => true,
            // Solo los de menús (wParam 0), no los de controles.
            WM_DRAWITEM | WM_MEASUREITEM => wp.0 == 0,
            _ => false,
        };
        if for_menu {
            if let Some(cm3) = &host.cm3 {
                let mut res = LRESULT(0);
                if unsafe { cm3.HandleMenuMsg2(msg, wp, lp, Some(&mut res)) }.is_ok() {
                    return res;
                }
            } else if let Some(cm2) = &host.cm2 {
                if msg != WM_MENUCHAR && unsafe { cm2.HandleMenuMsg(msg, wp, lp) }.is_ok() {
                    return LRESULT(if msg == WM_INITMENUPOPUP { 0 } else { 1 });
                }
            }
        }
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }

    /// Verbo canónico de una orden del menú (`rename`, `delete`…), si lo tiene.
    unsafe fn menu_verb(cm: &IContextMenu, offset: u32) -> Option<String> {
        let mut buf = [0u16; 128];
        unsafe {
            cm.GetCommandString(offset as usize, GCS_VERBW, None, PSTR(buf.as_mut_ptr() as *mut u8), buf.len() as u32)
                .ok()?;
        }
        Some(from_wide_buf(&buf))
    }

    /// Quita «Cambiar nombre»: solo funciona dentro de una vista del Explorador.
    unsafe fn remove_unsupported(cm: &IContextMenu, hmenu: HMENU) {
        unsafe {
            let n = GetMenuItemCount(Some(hmenu));
            for i in (0..n.max(0)).rev() {
                let id = GetMenuItemID(hmenu, i);
                if id == u32::MAX || id < ID_FIRST || id > ID_LAST {
                    continue;
                }
                if menu_verb(cm, id - ID_FIRST).is_some_and(|v| v.eq_ignore_ascii_case("rename")) {
                    let _ = DeleteMenu(hmenu, i as u32, MF_BYPOSITION);
                }
            }
        }
    }

    pub fn show_shell_menu(paths: &[PathBuf], screen_pos: (i32, i32)) -> bool {
        if paths.is_empty() {
            return false;
        }
        let Some(hwnd) = app_window() else { return false };
        let _com = ComGuard::new();
        // Solo las rutas que están en la misma carpeta que la primera.
        let parent = paths[0].parent();
        let same: Vec<PathBuf> = paths.iter().filter(|p| same_dir(p.parent(), parent)).cloned().collect();
        let pidls = Pidls::parse(&same);
        if pidls.0.is_empty() {
            return false;
        }
        unsafe {
            let Ok(folder) = SHBindToParent::<IShellFolder>(pidls.0[0], None) else { return false };
            let children: Vec<*const ITEMIDLIST> =
                pidls.0.iter().map(|p| ILFindLastID(*p as *const ITEMIDLIST) as *const ITEMIDLIST).collect();
            let Ok(cm) = folder.GetUIObjectOf::<IContextMenu>(hwnd, &children, None) else { return false };
            let Ok(hmenu) = CreatePopupMenu() else { return false };

            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let mut flags = CMF_NORMAL | CMF_EXPLORE;
            if shift {
                flags |= CMF_EXTENDEDVERBS;
            }
            if cm.QueryContextMenu(hmenu, 0, ID_FIRST, ID_LAST, flags).is_err() {
                let _ = DestroyMenu(hmenu);
                return false;
            }
            remove_unsupported(&cm, hmenu);

            let host = MenuHost { cm2: cm.cast().ok(), cm3: cm.cast().ok() };
            // La subclase solo vale para ventanas de este hilo.
            let own_thread = GetWindowThreadProcessId(hwnd, None) == GetCurrentThreadId();
            let subclassed = own_thread
                && SetWindowSubclass(hwnd, Some(menu_subclass), SUBCLASS_ID, &host as *const MenuHost as usize).as_bool();
            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                screen_pos.0,
                screen_pos.1,
                hwnd,
                None,
            )
            .0;
            if subclassed {
                let _ = RemoveWindowSubclass(hwnd, Some(menu_subclass), SUBCLASS_ID);
            }

            let mut ran = false;
            if cmd >= ID_FIRST as i32 && cmd <= ID_LAST as i32 {
                let offset = cmd as u32 - ID_FIRST;
                let dir = parent.map(wide);
                let mut mask = CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE;
                if shift {
                    mask |= CMIC_MASK_SHIFT_DOWN;
                }
                if ctrl {
                    mask |= CMIC_MASK_CONTROL_DOWN;
                }
                let info = CMINVOKECOMMANDINFOEX {
                    cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                    fMask: mask,
                    hwnd,
                    // MAKEINTRESOURCE(offset)
                    lpVerb: PCSTR(offset as usize as *const u8),
                    lpVerbW: PCWSTR(offset as usize as *const u16),
                    lpDirectoryW: dir.as_ref().map(|d| pcw(d)).unwrap_or(PCWSTR::null()),
                    nShow: SW_SHOWNORMAL.0,
                    ptInvoke: POINT { x: screen_pos.0, y: screen_pos.1 },
                    ..Default::default()
                };
                ran = cm.InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO).is_ok();
            }
            let _ = DestroyMenu(hmenu);
            drop(host);
            ran
        }
    }

    // -----------------------------------------------------------------------
    // Abrir con (WIN32-23)

    fn extension_of(path: &Path) -> Option<Vec<u16>> {
        if path.is_dir() {
            return None;
        }
        let ext = path.extension()?;
        let mut s = std::ffi::OsString::from(".");
        s.push(ext);
        Some(wide(s))
    }

    fn handlers(ext: &[u16], filter: ASSOC_FILTER) -> Vec<IAssocHandler> {
        let mut out = Vec::new();
        unsafe {
            let Ok(e) = SHAssocEnumHandlers(pcw(ext), filter) else { return out };
            loop {
                let mut arr: [Option<IAssocHandler>; 1] = [None];
                let mut n = 0u32;
                if e.Next(&mut arr, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                if let Some(h) = arr[0].take() {
                    out.push(h);
                }
                if out.len() > 200 {
                    break;
                }
            }
        }
        out
    }

    /// (nombre interno, nombre visible) de un manejador.
    fn handler_names(h: &IAssocHandler) -> (String, String) {
        unsafe {
            let name = h.GetName().map(|p| take_pwstr(p)).unwrap_or_default();
            let ui = h.GetUIName().map(|p| take_pwstr(p)).unwrap_or_default();
            (name, ui)
        }
    }

    /// Donde está el icono de un manejador. Las aplicaciones de la tienda dan una referencia a un
    /// recurso suyo, `@{…}`, que Windows convierte en la ruta de una imagen.
    fn handler_icon(h: &IAssocHandler) -> Option<PathBuf> {
        let (mut at, mut index) = (PWSTR::null(), 0);
        unsafe { h.GetIconLocation(&mut at, &mut index).ok()? };
        let mut path = unsafe { take_pwstr(at) };
        if path.starts_with('@') {
            let mut buf = vec![0u16; 1024];
            unsafe { SHLoadIndirectString(pcw(&wide(&path)), &mut buf, None).ok()? };
            path = from_wide_buf(&buf);
        }
        Some(PathBuf::from(path.trim_matches('"'))).filter(|p| p.is_absolute())
    }

    /// Ejecutable de la aplicación predeterminada para una extensión.
    fn default_executable(ext: &[u16]) -> Option<String> {
        unsafe {
            let mut buf = vec![0u16; 1024];
            let mut len = buf.len() as u32;
            let hr = AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_EXECUTABLE,
                pcw(ext),
                PCWSTR::null(),
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
            );
            hr.is_ok().then(|| from_wide_buf(&buf))
        }
    }

    // El identificador es «nombre interno|nombre visible» ('|' no cabe en rutas).
    const ID_SEP: char = '|';

    pub fn open_with_apps(path: &Path, icons: bool) -> Vec<OpenWithApp> {
        let Some(ext) = extension_of(path) else { return Vec::new() };
        let _com = ComGuard::new();
        let default_exe = default_executable(&ext).map(|s| s.to_lowercase());
        let mut apps: Vec<OpenWithApp> = Vec::new();
        for h in handlers(&ext, ASSOC_FILTER_RECOMMENDED) {
            let (name, ui) = handler_names(&h);
            if name.is_empty() && ui.is_empty() {
                continue;
            }
            let id = format!("{name}{ID_SEP}{ui}");
            if apps.iter().any(|a| a.id == id) {
                continue;
            }
            let default = default_exe.as_deref().is_some_and(|d| d == name.to_lowercase());
            let icon = if icons { handler_icon(&h) } else { None };
            apps.push(OpenWithApp { name: if ui.is_empty() { name } else { ui }, id, icon, default });
        }
        // Si no se reconoce la predeterminada, el sistema la enumera primero.
        if !apps.iter().any(|a| a.default) {
            if let Some(first) = apps.first_mut() {
                first.default = true;
            }
        }
        if let Some(i) = apps.iter().position(|a| a.default) {
            let d = apps.remove(i);
            apps.insert(0, d);
            for a in apps.iter_mut().skip(1) {
                a.default = false;
            }
        }
        apps
    }

    pub fn open_with_app(paths: &[PathBuf], id: &str) -> Result<(), String> {
        let first = paths.first().ok_or("no hay archivos")?;
        let ext = extension_of(first).ok_or("el archivo no tiene extensión")?;
        let (want_name, want_ui) = id.split_once(ID_SEP).unwrap_or((id, ""));
        let _com = ComGuard::new();
        let all = handlers(&ext, ASSOC_FILTER_NONE);
        let mut chosen = None;
        for h in all {
            let (name, ui) = handler_names(&h);
            if name.eq_ignore_ascii_case(want_name) {
                let exact = want_ui.is_empty() || ui == want_ui;
                if exact || chosen.is_none() {
                    chosen = Some(h);
                }
                if exact {
                    break;
                }
            }
        }
        let h = chosen.ok_or("la aplicación ya no está registrada para este tipo")?;
        let data = data_object(paths)?;
        unsafe { h.Invoke(&data).map_err(|e| e.message()) }
    }

    // -----------------------------------------------------------------------
    // Expulsar (WIN32-26)

    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn open_device(path: PCWSTR, access: u32) -> Option<Handle> {
        unsafe {
            CreateFileW(
                path,
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
            .ok()
            .map(Handle)
        }
    }

    fn device_number(h: &Handle) -> Option<STORAGE_DEVICE_NUMBER> {
        let mut n = STORAGE_DEVICE_NUMBER::default();
        let mut ret = 0u32;
        unsafe {
            DeviceIoControl(
                h.0,
                IOCTL_STORAGE_GET_DEVICE_NUMBER,
                None,
                0,
                Some(&mut n as *mut STORAGE_DEVICE_NUMBER as *mut c_void),
                std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
                Some(&mut ret),
                None,
            )
            .ok()?;
        }
        Some(n)
    }

    /// Nodo de dispositivo (disco, CD o disquete) con ese tipo y número.
    fn find_disk_devinst(want: &STORAGE_DEVICE_NUMBER) -> Option<u32> {
        for guid in [GUID_DEVINTERFACE_DISK, GUID_DEVINTERFACE_CDROM, GUID_DEVINTERFACE_FLOPPY] {
            unsafe {
                let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
                else {
                    continue;
                };
                let mut found = None;
                for i in 0..256u32 {
                    let mut ifd = SP_DEVICE_INTERFACE_DATA {
                        cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                        ..Default::default()
                    };
                    if SetupDiEnumDeviceInterfaces(set, None, &guid, i, &mut ifd).is_err() {
                        break;
                    }
                    let mut need = 0u32;
                    let _ = SetupDiGetDeviceInterfaceDetailW(set, &ifd, None, 0, Some(&mut need), None);
                    if need == 0 {
                        continue;
                    }
                    // Búfer alineado a 8 para la estructura de tamaño variable.
                    let mut buf = vec![0u64; need as usize / 8 + 1];
                    let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                    (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                    let mut dev = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
                    if SetupDiGetDeviceInterfaceDetailW(set, &ifd, Some(detail), need, None, Some(&mut dev)).is_err() {
                        continue;
                    }
                    let path = PCWSTR(std::ptr::addr_of!((*detail).DevicePath) as *const u16);
                    let Some(h) = open_device(path, 0) else { continue };
                    if let Some(n) = device_number(&h) {
                        if n.DeviceType == want.DeviceType && n.DeviceNumber == want.DeviceNumber {
                            found = Some(dev.DevInst);
                            break;
                        }
                    }
                }
                let _ = SetupDiDestroyDeviceInfoList(set);
                if found.is_some() {
                    return found;
                }
            }
        }
        None
    }

    fn is_removable(devinst: u32) -> bool {
        let mut caps = 0u32;
        let mut len = std::mem::size_of::<u32>() as u32;
        let r = unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                devinst,
                CM_DRP_CAPABILITIES,
                None,
                Some(&mut caps as *mut u32 as *mut c_void),
                &mut len,
                0,
            )
        };
        r == CR_SUCCESS && caps & CM_DEVCAP_REMOVABLE.0 != 0
    }

    #[allow(non_upper_case_globals)] // las constantes de `windows` se llaman como en C
    fn veto_text(kind: PNP_VETO_TYPE, name: &str) -> String {
        let name = if name.is_empty() { None } else { Some(name) };
        match kind {
            PNP_VetoWindowsApp => match name {
                Some(n) => format!("el programa «{n}» la está usando"),
                None => "un programa la está usando".into(),
            },
            PNP_VetoWindowsService => match name {
                Some(n) => format!("el servicio «{n}» la está usando"),
                None => "un servicio la está usando".into(),
            },
            PNP_VetoOutstandingOpen => "hay archivos o carpetas de la unidad abiertos".into(),
            PNP_VetoPendingClose => "hay archivos de la unidad pendientes de cerrarse".into(),
            PNP_VetoDevice => match name {
                Some(n) => format!("otro dispositivo lo impide ({n})"),
                None => "otro dispositivo lo impide".into(),
            },
            PNP_VetoDriver | PNP_VetoLegacyDriver => match name {
                Some(n) => format!("el controlador «{n}» lo impide"),
                None => "un controlador lo impide".into(),
            },
            PNP_VetoLegacyDevice => "es un dispositivo antiguo que no admite la expulsión".into(),
            PNP_VetoIllegalDeviceRequest => "el dispositivo no admite la expulsión".into(),
            PNP_VetoInsufficientPower => "no hay energía suficiente".into(),
            PNP_VetoNonDisableable => "el dispositivo no se puede desactivar (puede ser una unidad del sistema)".into(),
            PNP_VetoInsufficientRights => "faltan permisos".into(),
            _ => "el sistema lo ha impedido".into(),
        }
    }

    /// Expulsa el disco (CD/DVD): abre la bandeja.
    fn eject_media(vol: &[u16]) -> Result<(), String> {
        let h = open_device(pcw(vol), GENERIC_READ.0).ok_or("No se puede abrir la unidad.")?;
        let mut ret = 0u32;
        unsafe {
            DeviceIoControl(h.0, IOCTL_STORAGE_EJECT_MEDIA, None, 0, None, 0, Some(&mut ret), None)
                .map_err(|e| format!("No se puede expulsar el disco: {}", e.message()))
        }
    }

    pub fn eject_drive(root: &Path) -> Result<bool, DiskError> {
        eject(root).map(|_| true).map_err(DiskError::Failed)
    }

    /// Windows monta los suyos solo.
    pub fn mount_volume(_device: &Path, _secret: Option<&str>) -> Result<PathBuf, DiskError> {
        Err(DiskError::Failed("no disponible en este sistema".into()))
    }

    fn eject(root: &Path) -> Result<(), String> {
        let s = root.to_string_lossy();
        let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
        let mut chars = s.chars();
        let (Some(letter), Some(':')) = (chars.next(), chars.next()) else {
            return Err("Solo se pueden expulsar unidades con letra.".into());
        };
        if !letter.is_ascii_alphabetic() {
            return Err("Solo se pueden expulsar unidades con letra.".into());
        }
        let root_w = wide(format!("{letter}:\\"));
        let vol = wide(format!(r"\\.\{letter}:"));
        if unsafe { GetDriveTypeW(pcw(&root_w)) } == DRIVE_CDROM {
            return eject_media(&vol);
        }
        let number = {
            let h = open_device(pcw(&vol), 0).ok_or("No se puede abrir la unidad.")?;
            device_number(&h).ok_or("La unidad no está en un único disco; no se puede expulsar.")?
        };
        let disk = find_disk_devinst(&number).ok_or("No se encuentra el dispositivo de la unidad.")?;
        // El primer nodo extraíble: el propio disco o uno de sus padres (el dispositivo USB).
        let mut node = disk;
        let mut target = None;
        for _ in 0..8 {
            if is_removable(node) {
                target = Some(node);
                break;
            }
            let mut parent = 0u32;
            if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
                break;
            }
            node = parent;
        }
        let target = target.ok_or("Esta unidad no se puede expulsar.")?;
        let mut last = String::new();
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
            let mut veto = PNP_VetoTypeUnknown;
            let mut name = [0u16; 512];
            // Con búfer para el nombre, el sistema no muestra su propio aviso.
            let r = unsafe { CM_Request_Device_EjectW(target, Some(&mut veto), Some(&mut name), 0) };
            if r == CR_SUCCESS && veto == PNP_VetoTypeUnknown {
                return Ok(());
            }
            if veto == PNP_VetoAlreadyRemoved {
                return Ok(());
            }
            last = if r == CR_SUCCESS || r == CR_REMOVE_VETOED {
                veto_text(veto, &from_wide_buf(&name))
            } else {
                format!("error {} del administrador de configuración", r.0)
            };
        }
        Err(format!("No se puede expulsar la unidad: {last}."))
    }

    // -----------------------------------------------------------------------
    // Barra de tareas (WIN32-30)

    struct Taskbar {
        list: ITaskbarList3,
        hwnd: HWND,
        last: Option<u32>,
    }

    thread_local! {
        static TASKBAR: RefCell<Option<Taskbar>> = const { RefCell::new(None) };
    }

    pub fn set_taskbar_progress(fraction: Option<f32>) {
        let Some(hwnd) = app_window() else { return };
        let value = fraction.map(|f| (f.clamp(0.0, 1.0) * 1000.0).round() as u32);
        TASKBAR.with(|t| {
            let mut t = t.borrow_mut();
            if t.is_none() {
                // COM queda iniciado en el hilo mientras viva el objeto (todo el programa).
                std::mem::forget(ComGuard::new());
                let list: Option<ITaskbarList3> =
                    unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok();
                let Some(list) = list else { return };
                if unsafe { list.HrInit() }.is_err() {
                    return;
                }
                *t = Some(Taskbar { list, hwnd, last: None });
            }
            let Some(tb) = t.as_mut() else { return };
            if tb.hwnd == hwnd && tb.last == value {
                return;
            }
            unsafe {
                let ok = match value {
                    Some(v) => {
                        let _ = tb.list.SetProgressState(hwnd, TBPF_NORMAL);
                        tb.list.SetProgressValue(hwnd, v as u64, 1000).is_ok()
                    }
                    None => tb.list.SetProgressState(hwnd, TBPF_NOPROGRESS).is_ok(),
                };
                // Si el botón aún no existe, se reintenta en la siguiente llamada.
                if ok {
                    tb.hwnd = hwnd;
                    tb.last = value;
                }
            }
        });
    }

    // Lista de accesos

    const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
        pid: 2,
    };

    fn make_link(exe: &Path, args: &str, title: &str, desc: &str, icon: Option<(&Path, i32)>) -> Option<IShellLinkW> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let e = wide(exe);
            link.SetPath(pcw(&e)).ok()?;
            let a = wide(args);
            link.SetArguments(pcw(&a)).ok()?;
            let d = wide(desc);
            let _ = link.SetDescription(pcw(&d));
            if let Some((path, index)) = icon {
                let i = wide(path);
                let _ = link.SetIconLocation(pcw(&i), index);
            }
            let store: IPropertyStore = link.cast().ok()?;
            let value = PROPVARIANT::from(title);
            store.SetValue(&PKEY_TITLE, &value).ok()?;
            store.Commit().ok()?;
            Some(link)
        }
    }

    /// Argumentos de los accesos que el usuario quitó de la lista (no se pueden volver a poner).
    fn removed_args(removed: &IObjectArray) -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let n = removed.GetCount().unwrap_or(0);
            for i in 0..n {
                if let Ok(link) = removed.GetAt::<IShellLinkW>(i) {
                    let mut buf = vec![0u16; 2048];
                    if link.GetArguments(&mut buf).is_ok() {
                        out.push(from_wide_buf(&buf).to_lowercase());
                    }
                }
            }
        }
        out
    }

    pub fn update_jump_list(folders: &[PathBuf]) {
        let Ok(exe) = std::env::current_exe() else { return };
        let _com = ComGuard::new();
        let icon_dll = std::env::var_os("SystemRoot")
            .map(|r| PathBuf::from(r).join(r"System32\shell32.dll"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\shell32.dll"));
        unsafe {
            let Ok(list) = CoCreateInstance::<_, ICustomDestinationList>(&DestinationList, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            let mut slots = 0u32;
            let Ok(removed) = list.BeginList::<IObjectArray>(&mut slots) else { return };
            let removed = removed_args(&removed);

            // Carpetas frecuentes
            if let Ok(coll) = CoCreateInstance::<_, IObjectCollection>(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER) {
                let mut added = 0u32;
                for f in folders {
                    if added >= slots.max(1) {
                        break;
                    }
                    let arg = quote_arg(&f.to_string_lossy());
                    if removed.contains(&arg.to_lowercase()) {
                        continue;
                    }
                    let title = f
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| f.to_string_lossy().into_owned());
                    let desc = f.to_string_lossy();
                    if let Some(link) = make_link(&exe, &arg, &title, &desc, Some((&icon_dll, 3))) {
                        if coll.AddObject(&link).is_ok() {
                            added += 1;
                        }
                    }
                }
                if added > 0 {
                    if let Ok(arr) = coll.cast::<IObjectArray>() {
                        let cat = wide("Carpetas frecuentes");
                        // Falla si el usuario desactivó los elementos recientes: no pasa nada.
                        let _ = list.AppendCategory(pcw(&cat), &arr);
                    }
                }
            }

            // Tareas
            if let Ok(tasks) = CoCreateInstance::<_, IObjectCollection>(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER) {
                if let Some(link) = make_link(&exe, "--new-window", "Ventana nueva", "Abre otra ventana de Luna", None) {
                    let _ = tasks.AddObject(&link);
                }
                if let Ok(arr) = tasks.cast::<IObjectArray>() {
                    let _ = list.AddUserTasks(&arr);
                }
            }
            let _ = list.CommitList();
        }
    }

    // -----------------------------------------------------------------------
    // WSL (WIN32-29)

    pub fn wsl_distros() -> Vec<PathBuf> {
        let mut out = Vec::new();
        unsafe {
            let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Lxss");
            let mut hk = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, pcw(&key), None, KEY_READ, &mut hk) != ERROR_SUCCESS {
                return out;
            }
            let text = |sub: PCWSTR, value: &str| {
                let mut buf = [0u16; 256];
                let mut cb = std::mem::size_of_val(&buf) as u32;
                let r = RegGetValueW(hk, sub, pcw(&wide(value)), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut cb));
                (r == ERROR_SUCCESS).then(|| from_wide_buf(&buf)).filter(|s| !s.is_empty())
            };
            let main = text(PCWSTR::null(), "DefaultDistribution");
            for i in 0..1024u32 {
                let mut name = [0u16; 256];
                let mut len = name.len() as u32;
                if RegEnumKeyExW(hk, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS {
                    break;
                }
                if let Some(distro) = text(PCWSTR(name.as_ptr()), "DistributionName") {
                    let path = PathBuf::from(format!(r"\\wsl.localhost\{distro}"));
                    // La predeterminada, la primera.
                    if main.as_deref() == Some(from_wide_buf(&name).as_str()) { out.insert(0, path) } else { out.push(path) }
                }
            }
            let _ = RegCloseKey(hk);
        }
        out
    }

    // -----------------------------------------------------------------------
    // Elevación (WIN32-25)

    pub fn run_elevated_and_wait(exe: &Path, args: &[String]) -> Result<i32, String> {
        let _com = ComGuard::new();
        let file = wide(exe);
        let params = wide(args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" "));
        let verb = wide("runas");
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            hwnd: app_window().unwrap_or_default(),
            lpVerb: pcw(&verb),
            lpFile: pcw(&file),
            lpParameters: pcw(&params),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        unsafe {
            if let Err(e) = ShellExecuteExW(&mut info) {
                return Err(if e.code() == ERROR_CANCELLED.to_hresult() {
                    "No se concedieron permisos de administrador.".into()
                } else {
                    e.message()
                });
            }
            if info.hProcess.is_invalid() {
                return Err("No se puede esperar al proceso elevado.".into());
            }
            let h = Handle(info.hProcess);
            WaitForSingleObject(h.0, INFINITE);
            let mut code = 0u32;
            GetExitCodeProcess(h.0, &mut code).map_err(|e| e.message())?;
            Ok(code as i32)
        }
    }

    // -----------------------------------------------------------------------
    // Archivo en uso (WIN32-09)

    pub fn in_use_by(path: &Path) -> Vec<String> {
        // Con un apartamento COM propio: sin él, en paralelo con otro hilo que inicia y cierra
        // COM (p. ej. `open_with_apps`) el proceso fallaba con una violación de acceso.
        let _com = ComGuard::new();
        let mut out: Vec<String> = Vec::new();
        unsafe {
            let mut session = 0u32;
            let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
            if RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) != ERROR_SUCCESS {
                return out;
            }
            let w = wide(path);
            let files = [pcw(&w)];
            if RmRegisterResources(session, Some(&files), None, None) == ERROR_SUCCESS {
                let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
                for _ in 0..5 {
                    let mut needed = 0u32;
                    let mut n = infos.len() as u32;
                    let mut reasons = 0u32;
                    let ptr = if infos.is_empty() { None } else { Some(infos.as_mut_ptr()) };
                    let r = RmGetList(session, &mut needed, &mut n, ptr, &mut reasons);
                    if r == ERROR_SUCCESS {
                        infos.truncate(n as usize);
                        break;
                    } else if r == ERROR_MORE_DATA {
                        infos.resize(needed as usize + 2, RM_PROCESS_INFO::default());
                    } else {
                        infos.clear();
                        break;
                    }
                }
                for i in &infos {
                    let mut name = from_wide_buf(&i.strAppName);
                    if name.is_empty() {
                        name = from_wide_buf(&i.strServiceShortName);
                    }
                    if name.is_empty() {
                        name = format!("proceso {}", i.Process.dwProcessId);
                    }
                    if !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
            let _ = RmEndSession(session);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Otros sistemas

#[cfg(not(windows))]
pub(crate) mod imp {
    use super::OpenWithApp;
    use std::path::{Path, PathBuf};

    pub fn set_app_user_model_id() {}

    pub fn show_shell_menu(_paths: &[PathBuf], _screen_pos: (i32, i32)) -> bool {
        false
    }

    #[cfg(target_os = "linux")]
    pub fn open_with_apps(path: &Path, icons: bool) -> Vec<OpenWithApp> {
        crate::linux_apps::open_with_apps(path, icons)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn open_with_apps(_path: &Path, _icons: bool) -> Vec<OpenWithApp> {
        Vec::new()
    }

    #[cfg(target_os = "linux")]
    pub fn open_with_app(paths: &[PathBuf], id: &str) -> Result<(), String> {
        crate::linux_apps::open_with_app(paths, id)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn open_with_app(_paths: &[PathBuf], _id: &str) -> Result<(), String> {
        Err("no disponible en este sistema".into())
    }

    #[cfg(target_os = "linux")]
    pub use crate::linux_devices::{eject_drive, mount_volume};

    #[cfg(not(target_os = "linux"))]
    pub fn eject_drive(_root: &Path) -> Result<bool, crate::DiskError> {
        Err(crate::DiskError::Failed("no disponible en este sistema".into()))
    }

    #[cfg(not(target_os = "linux"))]
    pub fn mount_volume(_device: &Path, _secret: Option<&str>) -> Result<PathBuf, crate::DiskError> {
        Err(crate::DiskError::Failed("no disponible en este sistema".into()))
    }

    pub fn set_taskbar_progress(_fraction: Option<f32>) {}

    pub fn wsl_distros() -> Vec<PathBuf> {
        Vec::new()
    }

    #[cfg(target_os = "linux")]
    pub fn run_elevated_and_wait(exe: &Path, args: &[String]) -> Result<i32, String> {
        let status = std::process::Command::new("pkexec")
            .arg(exe)
            .args(args)
            .stdin(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("No se pudo iniciar pkexec: {e}"))?;
        match status.code() {
            Some(126 | 127) => Err("No se concedieron permisos de administrador.".into()),
            Some(code) => Ok(code),
            None => Err("El proceso elevado terminó de forma inesperada.".into()),
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn run_elevated_and_wait(_exe: &Path, _args: &[String]) -> Result<i32, String> {
        Err("no disponible en este sistema".into())
    }

    pub fn in_use_by(_path: &Path) -> Vec<String> {
        Vec::new()
    }

    pub fn update_jump_list(_folders: &[PathBuf]) {}

    pub fn thumbnail_cache_dir() -> Option<PathBuf> {
        Some(crate::other::cache_dir().join("thumbnails"))
    }
}

// ---------------------------------------------------------------------------
// Pruebas (solo las que no tocan nada del usuario ni abren ventanas)

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-extra-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn quote_arg_follows_argv_rules() {
        assert_eq!(quote_arg("simple"), "simple");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg(r"C:\Program Files\x"), r#""C:\Program Files\x""#);
        assert_eq!(quote_arg(r"C:\a b\"), r#""C:\a b\\""#);
        assert_eq!(quote_arg(r#"di"jo"#), r#""di\"jo""#);
        assert_eq!(quote_arg(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quote_arg(r"sin\espacios\"), r"sin\espacios\");
    }

    #[cfg(windows)]
    #[test]
    fn in_use_by_finds_own_process() {
        use std::io::Write;
        let d = temp_dir("inuse");
        let p = d.join("abierto.txt");
        let mut f = std::fs::File::create(&p).unwrap();
        f.write_all(b"hola").unwrap();
        let who = in_use_by(&p);
        drop(f);
        assert!(!who.is_empty(), "el Restart Manager debería ver este proceso");
        assert!(in_use_by(&p).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn open_with_apps_for_txt() {
        let d = temp_dir("openwith");
        let p = d.join("nota.txt");
        std::fs::write(&p, "hola").unwrap();
        let apps = open_with_apps(&p);
        eprintln!("{apps:#?}");
        // Siempre hay al menos el Bloc de notas registrado para .txt.
        assert!(!apps.is_empty());
        assert!(apps[0].default);
        assert_eq!(apps.iter().filter(|a| a.default).count(), 1);
        assert!(apps.iter().all(|a| !a.name.is_empty() && !a.id.is_empty()));
        // Carpetas y archivos sin extensión: nada.
        assert!(open_with_apps(&d).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn wsl_distros_are_wsl_paths() {
        let distros = wsl_distros();
        eprintln!("{distros:?}");
        for p in distros {
            assert!(p.to_string_lossy().starts_with(r"\\wsl.localhost\"), "{p:?}");
        }
    }

    #[test]
    fn eject_rejects_non_drive_paths() {
        // No llega a tocar ninguna unidad.
        assert!(eject_drive(Path::new(r"\\servidor\recurso")).is_err());
        assert!(eject_drive(Path::new("relativo")).is_err());
    }
}
