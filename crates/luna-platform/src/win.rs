//! Implementación para Windows 11 (REQUISITOS-RUST parte J).

#![allow(clippy::missing_safety_doc)]

use crate::*;
use std::ffi::{c_void, OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use windows::core::{implement, Interface, BOOL, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ---------------------------------------------------------------------------
// Utilidades

pub(crate) fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

pub(crate) fn pcw(v: &[u16]) -> PCWSTR {
    PCWSTR(v.as_ptr())
}

/// Copia un `PWSTR` reservado con CoTaskMemAlloc y lo libera.
unsafe fn take_pwstr(p: PWSTR) -> OsString {
    if p.is_null() {
        return OsString::new();
    }
    let s = OsString::from_wide(unsafe { p.as_wide() });
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    s
}

pub(crate) fn from_wide_buf(buf: &[u16]) -> OsString {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..n])
}

/// `windows::core::Error` → `io::Error` conservando el código de Win32.
pub(crate) fn werr(e: windows::core::Error) -> io::Error {
    let hr = e.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
    } else {
        io::Error::other(e.message())
    }
}

/// Prefijo `\\?\` para rutas largas (WIN32-04) en llamadas directas a Win32.
pub fn long_path(p: &Path) -> PathBuf {
    let s = p.as_os_str().encode_wide().collect::<Vec<u16>>();
    let txt = p.to_string_lossy();
    if txt.starts_with(r"\\?\") || txt.len() < 240 || !p.is_absolute() {
        return p.to_path_buf();
    }
    let _ = s;
    if let Some(rest) = txt.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{rest}"))
    } else {
        let mut o = OsString::from(r"\\?\");
        o.push(p.as_os_str());
        PathBuf::from(o)
    }
}

/// Inicializa COM en el hilo (apartamento de un solo hilo) mientras vive.
pub struct ComGuard(bool);

impl ComGuard {
    pub fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        // S_OK o S_FALSE: hay que equilibrar con CoUninitialize. RPC_E_CHANGED_MODE: no.
        ComGuard(hr.is_ok())
    }
}

impl Default for ComGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// `Command` sin ventana de consola (para git, 7z, rg…).
pub fn hidden_command(program: impl AsRef<OsStr>) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// Un proceso y los que él lance: al soltarlo se acaban todos, si queda alguno.
pub struct ProcessGroup(HANDLE);

impl ProcessGroup {
    pub fn of(child: &std::process::Child) -> Option<ProcessGroup> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::System::JobObjects::*;
        unsafe {
            let group = ProcessGroup(CreateJobObjectW(None, None).ok()?);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = std::mem::size_of_val(&limits) as u32;
            SetInformationJobObject(group.0, JobObjectExtendedLimitInformation, &limits as *const _ as *const c_void, size).ok()?;
            AssignProcessToJobObject(group.0, HANDLE(child.as_raw_handle())).ok()?;
            Some(group)
        }
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Un texto en la página de códigos de Windows de este equipo (la de los textos antiguos).
pub fn decode_ansi(bytes: &[u8]) -> String {
    decode_page(bytes, windows::Win32::Globalization::CP_ACP)
}

/// Un texto en la página de códigos de MS-DOS de este equipo (la de los nombres de los zip
/// antiguos).
pub fn decode_oem(bytes: &[u8]) -> String {
    decode_page(bytes, windows::Win32::Globalization::CP_OEMCP)
}

fn decode_page(bytes: &[u8], page: u32) -> String {
    use windows::Win32::Globalization::{MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    let none = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    unsafe {
        let n = MultiByteToWideChar(page, none, bytes, None);
        let mut v = vec![0u16; n.max(0) as usize];
        MultiByteToWideChar(page, none, bytes, Some(&mut v));
        String::from_utf16_lossy(&v)
    }
}

/// Baja la prioridad de CPU del hilo actual (HIL-02, SRCH-07).
///
/// No con `THREAD_MODE_BACKGROUND_BEGIN`, que baja también las del disco y la memoria. Con el
/// disco ocupado, un hilo así puede tardar mucho en soltar lo que comparte con los demás (la
/// memoria del proceso, los cerrojos de egui y los de Luna), y la ventana se queda esperándolo.
pub fn lower_thread_priority() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

// ---------------------------------------------------------------------------
// Carpetas conocidas y unidades

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = take_pwstr(p);
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }
}

pub fn known_folders() -> KnownFolders {
    let home = known_folder(&FOLDERID_Profile)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(r"C:\"));
    // PLAN-03: las pruebas pueden desviar los ajustes y cachés a una carpeta temporal.
    let config = std::env::var_os("LUNA_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| known_folder(&FOLDERID_RoamingAppData).map(|p| p.join("Luna")))
        .unwrap_or_else(|| home.join(r"AppData\Roaming\Luna"));
    let cache = std::env::var_os("LUNA_CACHE_DIR")
        .map(PathBuf::from)
        .or_else(|| known_folder(&FOLDERID_LocalAppData).map(|p| p.join("Luna")))
        .unwrap_or_else(|| home.join(r"AppData\Local\Luna"));
    KnownFolders {
        desktop: known_folder(&FOLDERID_Desktop),
        documents: known_folder(&FOLDERID_Documents),
        downloads: known_folder(&FOLDERID_Downloads),
        music: known_folder(&FOLDERID_Music),
        pictures: known_folder(&FOLDERID_Pictures),
        videos: known_folder(&FOLDERID_Videos),
        home,
        config,
        cache,
    }
}

/// La ruta completa de algo que existe, como la enseña el Explorador: sin `\\?\` (el Shell no lo
/// entiende: ni papelera, ni miniaturas, ni arrastre), con los nombres enteros en vez de los de
/// 8.3, y sin seguir los enlaces ni las unidades de red.
pub fn full_path(p: &Path) -> io::Result<PathBuf> {
    let path = plain_path(std::path::absolute(plain_path(p.to_path_buf()))?);
    std::fs::symlink_metadata(&path)?;
    let w = wide(long_path(&path));
    let mut buf = vec![0u16; 1024];
    let mut n = unsafe { GetLongPathNameW(pcw(&w), Some(&mut buf)) } as usize;
    if n > buf.len() {
        buf = vec![0u16; n];
        n = unsafe { GetLongPathNameW(pcw(&w), Some(&mut buf)) } as usize;
    }
    let path = if n == 0 || n > buf.len() { path } else { plain_path(OsString::from_wide(&buf[..n]).into()) };
    // `c:\` y `C:\` son la misma unidad: siempre en mayúscula.
    let mut units: Vec<u16> = path.as_os_str().encode_wide().collect();
    if let [letter @ 0x61..=0x7a, 0x3a, ..] = &mut units[..] {
        *letter -= 0x20;
    }
    Ok(OsString::from_wide(&units).into())
}

/// Unidades presentes. Puede tardar con unidades de red caídas: llamar fuera del hilo de la interfaz.
pub fn drives() -> Vec<Drive> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let w = wide(&root);
        let kind = match unsafe { GetDriveTypeW(pcw(&w)) } {
            2 => DriveKind::Removable,
            3 => DriveKind::Fixed,
            4 => DriveKind::Network,
            5 => DriveKind::CdRom,
            6 => DriveKind::Ram,
            _ => DriveKind::Unknown,
        };
        let mut label = [0u16; 261];
        let mut fsname = [0u16; 261];
        let has_media = unsafe {
            GetVolumeInformationW(pcw(&w), Some(&mut label), None, None, None, Some(&mut fsname)).is_ok()
        };
        let (mut free, mut total) = (0u64, 0u64);
        if has_media {
            unsafe {
                let _ = GetDiskFreeSpaceExW(pcw(&w), Some(&mut free), Some(&mut total), None);
            }
        }
        out.push(Drive {
            root: PathBuf::from(root),
            label: from_wide_buf(&label).to_string_lossy().into_owned(),
            kind,
            total,
            free,
            filesystem: from_wide_buf(&fsname).to_string_lossy().into_owned(),
        });
    }
    out
}

/// Los mismos: Windows monta los suyos solo.
pub fn disks() -> Disks {
    Disks { mounted: drives(), unmounted: Vec::new() }
}

/// En Windows «Este equipo» es la lista de unidades: no hay una raíz a la que ir.
pub fn computer_root() -> Option<PathBuf> {
    None
}

/// (libre, total) del volumen que contiene `path`.
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    let w = wide(long_path(path));
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(pcw(&w), Some(&mut free), Some(&mut total), None).ok()? };
    Some((free, total))
}

fn open_info(path: &Path, follow: bool) -> Option<BY_HANDLE_FILE_INFORMATION> {
    let w = wide(long_path(path));
    let mut flags = FILE_FLAG_BACKUP_SEMANTICS;
    if !follow {
        flags |= FILE_FLAG_OPEN_REPARSE_POINT;
    }
    unsafe {
        let h = CreateFileW(
            pcw(&w),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            flags,
            None,
        )
        .ok()?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let r = GetFileInformationByHandle(h, &mut info);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(info)
    }
}

/// Identidad real del archivo (FALLO-02). `follow` = seguir enlaces.
pub fn file_id(path: &Path, follow: bool) -> Option<FileId> {
    let i = open_info(path, follow)?;
    Some(FileId {
        volume: i.dwVolumeSerialNumber as u64,
        index: ((i.nFileIndexHigh as u64) << 32) | i.nFileIndexLow as u64,
    })
}

/// Número de serie del volumen; para rutas que no existen se sube hasta una que sí.
pub fn volume_serial(path: &Path) -> Option<u64> {
    let mut p = Some(path);
    while let Some(cur) = p {
        if let Some(i) = open_info(cur, true) {
            return Some(i.dwVolumeSerialNumber as u64);
        }
        p = cur.parent();
    }
    None
}

/// Número de enlaces duros (FALLO-05).
pub fn hard_link_count(path: &Path) -> u32 {
    open_info(path, false).map(|i| i.nNumberOfLinks).unwrap_or(1)
}

pub fn attrs(meta: &std::fs::Metadata) -> Attrs {
    let a = meta.file_attributes();
    Attrs {
        readonly: a & 0x1 != 0,
        hidden: a & 0x2 != 0,
        system: a & 0x4 != 0,
        archive: a & 0x20 != 0,
        reparse: a & 0x400 != 0,
        online_only: a & (0x1000 | 0x40000 | 0x400000) != 0,
    }
}

/// Fecha de creación en segundos Unix.
pub fn created_time(meta: &std::fs::Metadata) -> i64 {
    filetime_to_unix(meta.creation_time())
}

fn filetime_to_unix(ft: u64) -> i64 {
    if ft == 0 {
        return 0;
    }
    (ft / 10_000_000) as i64 - 11_644_473_600
}

/// Copia fechas y atributos de una carpeta a otra (OPS-12: al final de copiar su contenido).
pub fn copy_dir_metadata(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let meta = std::fs::metadata(src)?;
    let f = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(long_path(dst))?;
    let mut times = std::fs::FileTimes::new();
    if let Ok(m) = meta.modified() {
        times = times.set_modified(m);
    }
    if let Ok(a) = meta.accessed() {
        times = times.set_accessed(a);
    }
    f.set_times(times)?;
    drop(f);
    let a = attrs(&meta);
    if a.hidden || a.readonly {
        let w = wide(long_path(dst));
        let raw = meta.file_attributes() & (0x1 | 0x2 | 0x4 | 0x20);
        unsafe {
            let _ = SetFileAttributesW(pcw(&w), FILE_FLAGS_AND_ATTRIBUTES(raw | 0x10));
        }
    }
    Ok(())
}

/// Pone los atributos `set` y quita los `clear`.
fn change_attributes(path: &Path, set: u32, clear: u32) -> io::Result<()> {
    let w = wide(long_path(path));
    unsafe {
        let cur = GetFileAttributesW(pcw(&w));
        if cur == INVALID_FILE_ATTRIBUTES {
            return Err(io::Error::last_os_error());
        }
        let mut a = (cur & !clear) | set;
        if a == cur {
            return Ok(());
        }
        if a == 0 {
            a = 0x80;
        }
        SetFileAttributesW(pcw(&w), FILE_FLAGS_AND_ATTRIBUTES(a)).map_err(werr)
    }
}

/// Deja un archivo de solo lectura o no, y oculto o no.
pub fn set_attrs(path: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
    let set = if readonly { 0x1 } else { 0 } | if hidden { 0x2 } else { 0 };
    change_attributes(path, set, 0x3 & !set)
}

/// Pone o quita uno de los atributos (Propiedades).
pub fn set_attr(path: &Path, what: Attr, on: bool) -> io::Result<()> {
    let bit = match what {
        Attr::ReadOnly => 0x1,
        Attr::Hidden => 0x2,
    };
    if on { change_attributes(path, bit, 0) } else { change_attributes(path, 0, bit) }
}

// ---------------------------------------------------------------------------
// Copiar y mover

struct ProgressCtx<'a> {
    cb: CopyProgress<'a>,
}

unsafe extern "system" fn copy_progress(
    total: i64,
    done: i64,
    _ss: i64,
    _sd: i64,
    _sn: u32,
    _reason: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _hs: HANDLE,
    _hd: HANDLE,
    data: *const c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    let ctx = unsafe { &mut *(data as *mut ProgressCtx) };
    if (ctx.cb)(done.max(0) as u64, total.max(0) as u64) {
        PROGRESS_CONTINUE
    } else {
        PROGRESS_CANCEL
    }
}

/// Copia un archivo (o un enlace simbólico como enlace) sin pisar nunca el destino
/// (OPS-15). Conserva fechas, atributos y flujos alternativos, incluida la marca
/// `Zone.Identifier` (WIN32-08). Si falla o se cancela no queda destino parcial.
pub fn copy_file(src: &Path, dst: &Path, progress: CopyProgress) -> Result<(), CopyError> {
    let ws = wide(long_path(src));
    let wd = wide(long_path(dst));
    let mut ctx = ProgressCtx { cb: progress };
    let r = unsafe {
        CopyFileExW(
            pcw(&ws),
            pcw(&wd),
            Some(copy_progress),
            Some(&mut ctx as *mut ProgressCtx as *const c_void),
            None,
            COPY_FILE_FAIL_IF_EXISTS | COPY_FILE_COPY_SYMLINK,
        )
    };
    match r {
        Ok(()) => Ok(()),
        Err(e) => {
            let io = werr(e);
            match io.raw_os_error() {
                Some(1235) => Err(CopyError::Cancelled),
                Some(80) | Some(183) => Err(CopyError::Exists),
                _ => {
                    // CopyFileEx borra el parcial, pero por si acaso (OPS-18).
                    if dst.exists() && file_id(dst, false) != file_id(src, false) {
                        let _ = std::fs::remove_file(dst);
                    }
                    Err(CopyError::Io(io))
                }
            }
        }
    }
}

/// Cierra un archivo recién escrito. Windows no da errores al cerrar.
pub fn close_file(file: std::fs::File) -> io::Result<()> {
    drop(file);
    Ok(())
}

/// Espera a que lo escrito esté en el disco. Windows ya lo hace al copiar en los que se pueden quitar.
pub fn settle<'a>(_paths: impl Iterator<Item = &'a Path>) -> io::Result<()> {
    Ok(())
}

/// Renombra o mueve dentro del mismo volumen **sin reemplazar** (FALLO-11).
/// Cambiar solo mayúsculas funciona (WIN32-05). Entre volúmenes da el error 17.
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let a = wide(long_path(from));
    let b = wide(long_path(to));
    unsafe { MoveFileExW(pcw(&a), pcw(&b), MOVE_FILE_FLAGS(0)).map_err(werr) }
}

/// Sustituye `to` por `from` de forma atómica (para FALLO-01).
pub fn rename_replace(from: &Path, to: &Path) -> io::Result<()> {
    let a = wide(long_path(from));
    let b = wide(long_path(to));
    unsafe { MoveFileExW(pcw(&a), pcw(&b), MOVEFILE_REPLACE_EXISTING).map_err(werr) }
}

/// Pone el contenido de `new` en el lugar de `old`, que sigue siendo el mismo archivo: con su
/// fecha de creación, sus atributos y sus permisos.
pub fn replace_file(old: &Path, new: &Path) -> io::Result<()> {
    let a = wide(long_path(old));
    let b = wide(long_path(new));
    unsafe { ReplaceFileW(pcw(&a), pcw(&b), None, REPLACEFILE_IGNORE_MERGE_ERRORS, None, None).map_err(werr) }
}

/// ¿El error significa «otro volumen»?
pub fn is_cross_device(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(17))
}

/// ¿El error significa «ya existe»?
pub fn is_exists_error(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(80) | Some(183)) || e.kind() == io::ErrorKind::AlreadyExists
}

/// Crea un enlace simbólico; si no hay privilegio, devuelve el error para ofrecer un `.lnk` (WIN32-10).
pub fn symlink(target: &Path, link: &Path, is_dir: bool) -> io::Result<()> {
    if is_dir {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

/// Una unión de carpetas (como `mklink /J`): hace de enlace a una carpeta sin pedir permisos.
/// Apunta siempre a una ruta completa de un disco local.
pub fn junction(target: &Path, link: &Path) -> io::Result<()> {
    let full: Vec<u16> = target.as_os_str().encode_wide().collect();
    let verbatim: Vec<u16> = r"\\?\".encode_utf16().collect();
    let plain = full.strip_prefix(verbatim.as_slice()).unwrap_or(&full);
    if plain.get(1) != Some(&(b':' as u16)) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    // La ruta como la entiende el núcleo y, detrás, la que se enseña; las dos acabadas en 0.
    let nt: Vec<u16> = r"\??\".encode_utf16().chain(plain.iter().copied()).collect();
    let (nt_len, shown_len) = (nt.len() * 2, plain.len() * 2);
    let data = 8 + nt_len + 2 + shown_len + 2;
    if data > 16 * 1024 - 8 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut buf = Vec::with_capacity(8 + data);
    buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    // Lo que viene detrás de la cabecera: su tamaño y las cuatro posiciones.
    for n in [data, 0, 0, nt_len, nt_len + 2, shown_len] {
        buf.extend_from_slice(&(n as u16).to_le_bytes());
    }
    for c in nt.iter().chain(&[0]).chain(plain).chain(&[0]) {
        buf.extend_from_slice(&c.to_le_bytes());
    }

    std::fs::create_dir(long_path(link))?;
    let w = wide(long_path(link));
    let made = unsafe {
        CreateFileW(
            pcw(&w),
            GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
        .and_then(|h| {
            let mut back = 0;
            let r = DeviceIoControl(h, FSCTL_SET_REPARSE_POINT, Some(buf.as_ptr() as *const c_void), buf.len() as u32, None, 0, Some(&mut back), None);
            let _ = CloseHandle(h);
            r
        })
    };
    made.map_err(|e| {
        let _ = std::fs::remove_dir(long_path(link));
        werr(e)
    })
}

/// Crea un acceso directo `.lnk` a `target`.
pub fn create_shortcut(target: &Path, lnk: &Path) -> io::Result<()> {
    let _com = ComGuard::new();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(werr)?;
        let t = wide(target);
        link.SetPath(pcw(&t)).map_err(werr)?;
        if let Some(parent) = target.parent() {
            let d = wide(parent);
            let _ = link.SetWorkingDirectory(pcw(&d));
        }
        let pf: IPersistFile = link.cast().map_err(werr)?;
        let l = wide(lnk);
        pf.Save(pcw(&l), true).map_err(werr)
    }
}

// ---------------------------------------------------------------------------
// Papelera de reciclaje (WIN32-20)

fn file_operation() -> windows::core::Result<IFileOperation> {
    unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
}

/// Manda cada ruta a la Papelera de reciclaje. Si la unidad no tiene papelera o el archivo no
/// cabe, el sistema pregunta antes de eliminarlo (FOF_WANTNUKEWARNING): nunca se pierde en silencio.
pub fn recycle(paths: &[PathBuf]) -> Vec<Result<(), String>> {
    let _com = ComGuard::new();
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        out.push(recycle_one(p));
    }
    out
}

fn recycle_one(p: &Path) -> Result<(), String> {
    unsafe {
        let op = file_operation().map_err(|e| e.message())?;
        op.SetOperationFlags(
            FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING,
        )
        .map_err(|e| e.message())?;
        let w = wide(p);
        let item: IShellItem = SHCreateItemFromParsingName(pcw(&w), None).map_err(|e| e.message())?;
        op.DeleteItem(&item, None).map_err(|e| e.message())?;
        op.PerformOperations().map_err(|e| e.message())?;
        if op.GetAnyOperationsAborted().map(|b| b.as_bool()).unwrap_or(false) {
            return Err("Cancelado.".into());
        }
    }
    if std::fs::symlink_metadata(p).is_ok() {
        return Err("no se pudo mover".into());
    }
    Ok(())
}

/// El número de quien ha abierto Luna («S-1-5-21-…»): el nombre de su carpeta en cada
/// `$Recycle.Bin`.
pub fn user_sid() -> Option<String> {
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    static SID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    SID.get_or_init(|| unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        // Un TOKEN_USER y, detrás, el SID al que apunta.
        let mut buf = [0u64; 32];
        let mut len = 0u32;
        let got = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as *mut c_void), size_of_val(&buf) as u32, &mut len);
        let _ = CloseHandle(token);
        got.ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let sid = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.0 as *mut c_void)));
        sid
    })
    .clone()
}

/// Elementos de la Papelera del usuario en todas las unidades (se leen los `$I…`). Solo la
/// propia: como administrador también se ven las de los demás, y ni se enseñan ni se vacían.
pub fn recycle_bin_items() -> Vec<RecycledItem> {
    let mut out = Vec::new();
    let Some(sid) = user_sid() else { return out };
    for d in drives() {
        if !matches!(d.kind, DriveKind::Fixed | DriveKind::Removable) || d.total == 0 {
            continue;
        }
        items_in(&d.root.join("$Recycle.Bin").join(&sid), &mut out);
    }
    out
}

/// Lo que hay en la carpeta de alguien dentro de una papelera.
fn items_in(bin: &Path, out: &mut Vec<RecycledItem>) {
    let Ok(entries) = std::fs::read_dir(bin) else { return };
    for e in entries.flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if !n.starts_with("$I") {
            continue;
        }
        let real = bin.join(format!("$R{}", &n[2..]));
        if std::fs::symlink_metadata(&real).is_err() {
            continue;
        }
        if let Some((original, deleted)) = parse_info_file(&e.path()) {
            out.push(RecycledItem {
                name: original.file_name().map(|s| s.to_os_string()).unwrap_or_default(),
                real_path: real,
                original,
                deleted,
            });
        }
    }
}

/// Olvida un elemento de la papelera que ya no está: borra su `$I`.
pub fn forget_recycled(real: &Path) {
    if let Some(info) = info_path_for(real) {
        let _ = std::fs::remove_file(info);
    }
}

/// Para que Windows (la ventana de la Papelera y su icono) se entere de lo que ha cambiado.
pub fn recycle_bin_changed() {
    unsafe {
        if let Ok(bin) = SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) {
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_IDLIST, Some(bin as *const c_void), None);
            CoTaskMemFree(Some(bin as *const c_void));
        }
    }
}

/// Lee un archivo `$I` (versión 1: Vista–8; versión 2: Windows 10 y posteriores).
fn parse_info_file(path: &Path) -> Option<(PathBuf, i64)> {
    let data = std::fs::read(path).ok()?;
    if data.len() < 24 {
        return None;
    }
    let version = u64::from_le_bytes(data[0..8].try_into().ok()?);
    let ft = u64::from_le_bytes(data[16..24].try_into().ok()?);
    let words: Vec<u16> = match version {
        1 => data.get(24..24 + 520)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(),
        2 => {
            let len = u32::from_le_bytes(data.get(24..28)?.try_into().ok()?) as usize;
            data.get(28..28 + len * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
        }
        _ => return None,
    };
    let s = from_wide_buf(&words);
    if s.is_empty() {
        return None;
    }
    Some((PathBuf::from(s), filetime_to_unix(ft)))
}

fn info_path_for(real: &Path) -> Option<PathBuf> {
    let n = real.file_name()?.to_string_lossy().into_owned();
    let rest = n.strip_prefix("$R")?;
    Some(real.with_file_name(format!("$I{rest}")))
}

/// El elemento más reciente de la papelera que vino de `original` (para deshacer).
pub fn find_recycled(original: &Path) -> Option<RecycledItem> {
    let key = original.to_string_lossy().to_lowercase();
    recycle_bin_items()
        .into_iter()
        .filter(|i| i.original.to_string_lossy().to_lowercase() == key)
        .max_by_key(|i| i.deleted)
}

/// Saca un elemento de la papelera a `dest` (no reemplaza). Entre volúmenes no se puede.
pub fn restore_recycled(real: &Path, dest: &Path) -> io::Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    rename_noreplace(real, dest)?;
    if let Some(info) = info_path_for(real) {
        let _ = std::fs::remove_file(info);
    }
    Ok(())
}

/// Elimina definitivamente un elemento de la papelera (y su `$I`).
pub fn delete_recycled(real: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(real)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        std::fs::remove_dir_all(real)?;
    } else if meta.is_dir() {
        std::fs::remove_dir(real)?;
    } else {
        std::fs::remove_file(real)?;
    }
    if let Some(info) = info_path_for(real) {
        let _ = std::fs::remove_file(info);
    }
    Ok(())
}

/// El segundo a partir del cual se caduca, o `None` si no hay caducidad (VIRT-20).
fn expiry_cutoff(days: i64, now: i64) -> Option<i64> {
    (days > 0).then(|| now - days * 86_400)
}

/// Los elementos de la papelera que ya caducaron: borrados hace más de `days` días.
/// Solo los que tienen fecha de borrado conocida; los demás se conservan.
fn expired(items: &[RecycledItem], days: i64, now: i64) -> Vec<&RecycledItem> {
    let Some(cutoff) = expiry_cutoff(days, now) else { return Vec::new() };
    items.iter().filter(|it| it.deleted > 0 && it.deleted < cutoff).collect()
}

/// Vacía sola lo que lleve más de `days` días en la papelera (VIRT-20, «Papelera con
/// caducidad»). 0 = nunca. Devuelve cuántos elementos ha eliminado. Se llama desde un
/// hilo de fondo: puede tardar con papeleras grandes.
pub fn expire_recycled(days: i64) -> usize {
    if days <= 0 {
        return 0;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let items = recycle_bin_items();
    let mut n = 0;
    for it in expired(&items, days, now) {
        if delete_recycled(&it.real_path).is_ok() {
            n += 1;
        }
    }
    if n > 0 {
        recycle_bin_changed();
    }
    n
}

// ---------------------------------------------------------------------------
// Portapapeles (WIN32-21)

fn owner_window() -> Option<HWND> {
    unsafe {
        let h = GetActiveWindow();
        if !h.is_invalid() {
            return Some(h);
        }
        let h = GetForegroundWindow();
        (!h.is_invalid()).then_some(h)
    }
}

fn open_clipboard() -> bool {
    for _ in 0..10 {
        if unsafe { OpenClipboard(owner_window()) }.is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    false
}

unsafe fn set_global(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
        let p = GlobalLock(h);
        if p.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p as *mut u8, bytes.len());
        let _ = GlobalUnlock(h);
        SetClipboardData(format, Some(HANDLE(h.0))).is_ok()
    }
}

fn drop_effect_format() -> u32 {
    let w = wide("Preferred DropEffect");
    unsafe { RegisterClipboardFormatW(pcw(&w)) }
}

/// Pone archivos en el portapapeles: `CF_HDROP`, «Preferred DropEffect» y texto.
pub fn clipboard_set_files(paths: &[PathBuf], cut: bool) -> Result<(), String> {
    // DROPFILES: pFiles(u32) pt(2×i32) fNC(BOOL) fWide(BOOL), luego la lista doblemente terminada.
    let mut bytes: Vec<u8> = Vec::new();
    bytes.extend_from_slice(&20u32.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 12]);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    let mut text = String::new();
    for p in paths {
        for c in p.as_os_str().encode_wide() {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
        if !text.is_empty() {
            text.push_str("\r\n");
        }
        text.push_str(&p.to_string_lossy());
    }
    bytes.extend_from_slice(&[0, 0]);
    let effect: u32 = if cut { 2 } else { 5 };
    let text_w: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect();
    if !open_clipboard() {
        return Err("No se pudo abrir el portapapeles".into());
    }
    unsafe {
        let _ = EmptyClipboard();
        let ok = set_global(CF_HDROP.0 as u32, &bytes)
            && set_global(drop_effect_format(), &effect.to_le_bytes())
            && set_global(13, &text_w);
        let _ = CloseClipboard();
        if ok {
            Ok(())
        } else {
            Err("No se pudo escribir en el portapapeles".into())
        }
    }
}

/// Deja `text` en el portapapeles.
pub fn clipboard_set_text(text: &str) -> Result<(), String> {
    let text_w: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect();
    if !open_clipboard() {
        return Err("No se pudo abrir el portapapeles".into());
    }
    unsafe {
        let _ = EmptyClipboard();
        let ok = set_global(13, &text_w);
        let _ = CloseClipboard();
        ok.then_some(()).ok_or_else(|| "No se pudo escribir en el portapapeles".into())
    }
}

/// Cambia cada vez que alguien copia algo.
pub fn clipboard_sequence() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

/// ¿Hay archivos en el portapapeles?
pub fn clipboard_has_files() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() }
}

/// Archivos del portapapeles y si se cortaron (OPS-51).
pub fn clipboard_get_files() -> Option<(Vec<PathBuf>, bool)> {
    if !clipboard_has_files() || !open_clipboard() {
        return None;
    }
    let mut paths = Vec::new();
    let mut cut = false;
    unsafe {
        if let Ok(h) = GetClipboardData(CF_HDROP.0 as u32) {
            let hdrop = HDROP(h.0);
            let n = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..n {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                paths.push(PathBuf::from(from_wide_buf(&buf)));
            }
        }
        if let Ok(h) = GetClipboardData(drop_effect_format()) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u32;
            if !p.is_null() {
                let eff = *p;
                cut = eff & 2 != 0 && eff & 1 == 0;
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
    }
    Some((paths, cut))
}

/// Vacía el portapapeles (al pegar lo cortado, OPS-52).
pub fn clipboard_clear() {
    if open_clipboard() {
        unsafe {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
        }
    }
}

// ---------------------------------------------------------------------------
// Abrir y lanzar (WIN32-23)

fn shell_execute(path: &Path, verb: Option<&str>, dir: Option<&Path>, params: Option<&str>) -> Result<(), String> {
    let _com = ComGuard::new();
    let file = wide(path);
    let verb_w = verb.map(wide);
    let dir_w = dir.map(wide);
    let params_w = params.map(wide);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: owner_window().unwrap_or_default(),
        lpVerb: verb_w.as_ref().map(|v| pcw(v)).unwrap_or(PCWSTR::null()),
        lpFile: pcw(&file),
        lpParameters: params_w.as_ref().map(|v| pcw(v)).unwrap_or(PCWSTR::null()),
        lpDirectory: dir_w.as_ref().map(|v| pcw(v)).unwrap_or(PCWSTR::null()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info).map_err(|e| e.message()) }
}

/// Abre con la aplicación predeterminada (y apunta en los recientes del sistema).
pub fn open_path(path: &Path) -> Result<(), String> {
    let dir = path.parent();
    shell_execute(path, None, dir, None)?;
    let w = wide(path);
    unsafe { SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(w.as_ptr() as *const c_void)) };
    Ok(())
}

/// Ejecuta con elevación (UAC).
pub fn run_as_admin(path: &Path) -> Result<(), String> {
    shell_execute(path, Some("runas"), path.parent(), None)
}

/// Lanza Luna elevada en una carpeta (PAN-51 en Windows).
pub fn relaunch_elevated(dir: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let arg = format!("\"{}\"", dir.display());
    shell_execute(&exe, Some("runas"), None, Some(&arg))
}

/// El diálogo «Abrir con» de Windows: abre el archivo con lo que se elija o, si `change`, solo
/// cambia su programa predeterminado, que es algo que Windows no deja hacer a los demás. Va en su
/// hilo, que espera a que se cierre y entonces llama a `done`.
pub fn open_with_dialog(path: &Path, change: bool, done: impl FnOnce() + Send + 'static) {
    let p = path.to_path_buf();
    std::thread::spawn(move || {
        let _com = ComGuard::new();
        let w = wide(&p);
        let how = if change { OAIF_FORCE_REGISTRATION } else { OAIF_ALLOW_REGISTRATION | OAIF_EXEC };
        let info = OPENASINFO { pcszFile: pcw(&w), pcszClass: PCWSTR::null(), oaifInFlags: how | OAIF_REGISTER_EXT };
        unsafe {
            let _ = SHOpenWithDialog(None, &info);
        }
        done();
    });
}

/// Propiedades de Windows (WIN32-32).
pub fn show_properties(path: &Path) {
    property_sheet(path, None);
}

/// Las mismas, por la hoja que se llama así.
pub(crate) fn property_sheet(path: &Path, page: Option<&[u16]>) {
    let w = wide(path);
    unsafe {
        let _ = SHObjectProperties(owner_window(), SHOP_FILEPATH, pcw(&w), page.map_or(PCWSTR::null(), pcw));
    }
}

/// «Abrir en Windows Terminal» (WIN32-28), o en una consola si no está. En una carpeta de
/// Linux, la sesión de su distribución.
pub fn open_terminal(dir: &Path, command: &str) -> Result<(), String> {
    let cmd = command.trim();
    let r = if cmd.is_empty() || cmd.eq_ignore_ascii_case("wt") || cmd.eq_ignore_ascii_case("wt.exe") {
        std::process::Command::new("wt.exe").args(wt_args(dir)).spawn()
    } else {
        std::process::Command::new(cmd).current_dir(dir).spawn()
    };
    if r.is_ok() {
        return Ok(());
    }
    let mut console = match crate::wsl_args(dir) {
        Some(args) => {
            let mut c = std::process::Command::new(crate::wsl_exe());
            c.args(args);
            c
        }
        None => {
            let mut c = std::process::Command::new("powershell.exe");
            c.current_dir(dir);
            c
        }
    };
    console.creation_flags(0x10).spawn().map(|_| ()).map_err(|e| io_error_text(&e)) // CREATE_NEW_CONSOLE
}

/// `program` con sus argumentos en una pestaña de Windows Terminal; sin él, en una consola.
pub fn open_console(program: &Path, args: &[String]) -> Result<(), String> {
    let tab = std::iter::once("--".to_string()).chain(std::iter::once(program.to_string_lossy().into_owned())).chain(args.iter().cloned());
    if std::process::Command::new("wt.exe").args(tab.map(|a| a.replace(';', r"\;"))).spawn().is_ok() {
        return Ok(());
    }
    std::process::Command::new(program).args(args).creation_flags(0x10).spawn().map(|_| ()).map_err(|e| io_error_text(&e)) // CREATE_NEW_CONSOLE
}

/// Lo que se le dice a `wt.exe` para abrir una pestaña en `dir`. En WSL, con el perfil que
/// lleva el nombre de la distribución (si no lo hay, Windows Terminal usa el suyo). Un `;`
/// separaría dos órdenes suyas: va con una barra delante.
fn wt_args(dir: &Path) -> Vec<String> {
    let args = match crate::wsl_args(dir) {
        Some(wsl) => [vec!["-p".to_string(), wsl[1].clone(), crate::wsl_exe()], wsl].concat(),
        None => vec!["-d".to_string(), dir.to_string_lossy().into_owned()],
    };
    args.into_iter().map(|a| a.replace(';', r"\;")).collect()
}

/// ¿Abrirlo es ejecutarlo?
pub fn runs_on_open(path: &Path) -> bool {
    path.file_name().is_some_and(|n| is_executable_name(&n.to_string_lossy()))
}

/// Ejecuta un archivo. Windows ya sabe cómo.
pub fn run_program(path: &Path, _done: &str) -> Result<(), String> {
    open_path(path)
}

/// ¿Es un programa según `PATHEXT` o un script (PAN-23 en Windows)?
pub fn is_executable_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    pathext
        .split(';')
        .filter(|e| !e.is_empty())
        .any(|e| lower.ends_with(&e.to_lowercase()))
        || lower.ends_with(".ps1")
}

/// Descripción del tipo según el registro («Documento de texto»).
pub fn type_description(name: &str, is_dir: bool) -> Option<String> {
    let w = wide(name);
    let mut info = SHFILEINFOW::default();
    let attr = if is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let r = unsafe {
        SHGetFileInfoW(
            pcw(&w),
            attr,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if r == 0 {
        return None;
    }
    let s = from_wide_buf(&info.szTypeName).to_string_lossy().into_owned();
    (!s.is_empty()).then_some(s)
}

// ---------------------------------------------------------------------------
// Iconos y miniaturas del sistema (WIN32-24)

/// Icono o miniatura de `path` a `size` px, desde la caché del Explorador.
/// Llamar desde un hilo con [`ComGuard`].
pub fn shell_image(path: &Path, size: u32, mode: ImageMode, allow_download: bool) -> Option<RgbaImage> {
    unsafe {
        let w = wide(path);
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(pcw(&w), None).ok()?;
        let sz = SIZE { cx: size as i32, cy: size as i32 };
        let base = SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK;
        let bmp = match mode {
            ImageMode::Icon => factory.GetImage(sz, base | SIIGBF_ICONONLY).ok()?,
            ImageMode::Thumbnail => {
                let mut f = base | SIIGBF_THUMBNAILONLY;
                if !allow_download {
                    // WIN32-11: nunca descargar un archivo que solo está en la nube.
                    f |= SIIGBF_INCACHEONLY;
                }
                factory.GetImage(sz, f).ok()?
            }
        };
        let img = hbitmap_to_rgba(bmp);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        img
    }
}

unsafe fn hbitmap_to_rgba(bmp: HBITMAP) -> Option<RgbaImage> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(HGDIOBJ(bmp.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth.max(0) as u32, bm.bmHeight.unsigned_abs());
        if w == 0 || h == 0 {
            return None;
        }
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bmp, 0, h, Some(px.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if lines == 0 {
            return None;
        }
        let all_transparent = px.chunks_exact(4).all(|c| c[3] == 0);
        for c in px.chunks_exact_mut(4) {
            c.swap(0, 2); // BGRA → RGBA
            if all_transparent {
                c[3] = 255;
            } else if c[3] != 0 && c[3] != 255 {
                // Viene premultiplicado.
                let a = c[3] as u32;
                for k in 0..3 {
                    c[k] = ((c[k] as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Some(RgbaImage { width: w, height: h, pixels: px })
    }
}

// ---------------------------------------------------------------------------
// Aspecto del sistema (WIN32-40)

fn reg_dword(sub: &str, value: &str) -> Option<u32> {
    let s = wide(sub);
    let v = wide(value);
    let mut data: u32 = 0;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            pcw(&s),
            pcw(&v),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    (r == ERROR_SUCCESS).then_some(data)
}

pub fn system_look() -> SystemLook {
    let dark = reg_dword(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme")
        .map(|v| v == 0)
        .unwrap_or(false);
    let accent = match reg_dword(r"Software\Microsoft\Windows\DWM", "AccentColor") {
        Some(v) => [(v & 0xff) as u8, ((v >> 8) & 0xff) as u8, ((v >> 16) & 0xff) as u8],
        None => {
            let mut c = 0u32;
            let mut opaque = BOOL(0);
            if unsafe { DwmGetColorizationColor(&mut c, &mut opaque) }.is_ok() {
                [((c >> 16) & 0xff) as u8, ((c >> 8) & 0xff) as u8, (c & 0xff) as u8]
            } else {
                [0x00, 0x67, 0xc0]
            }
        }
    };
    let high_contrast = reg_dword(r"Control Panel\Accessibility\HighContrast", "Flags")
        .map(|f| f & 1 != 0)
        .unwrap_or(false);
    SystemLook { dark, accent, high_contrast }
}

// ---------------------------------------------------------------------------
// Arrastrar hacia otras aplicaciones (UI-01, WIN32-21)

#[implement(IDropSource)]
struct DropSource;

impl IDropSource_Impl for DropSource_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & (MK_LBUTTON.0 | MK_RBUTTON.0) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Empieza un arrastre de archivos con OLE. Bloquea hasta soltar (bucle modal de OLE).
/// Hay que llamarlo desde el hilo de la ventana (STA).
pub fn start_drag(paths: &[PathBuf]) -> DragResult {
    if paths.is_empty() {
        return DragResult::None;
    }
    unsafe {
        let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
        for p in paths {
            let w = wide(p);
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            if SHParseDisplayName(pcw(&w), None, &mut pidl, 0, None).is_ok() && !pidl.is_null() {
                pidls.push(pidl);
            }
        }
        let result = (|| -> Option<DragResult> {
            if pidls.is_empty() {
                return None;
            }
            let consts: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const _).collect();
            let arr = SHCreateShellItemArrayFromIDLists(&consts).ok()?;
            let data: IDataObject = arr.BindToHandler(None, &BHID_DataObject).ok()?;
            let source: IDropSource = DropSource.into();
            let mut effect = DROPEFFECT(0);
            let hr = DoDragDrop(&data, &source, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut effect);
            if hr != DRAGDROP_S_DROP {
                return Some(DragResult::None);
            }
            Some(if effect.0 & DROPEFFECT_MOVE.0 != 0 {
                DragResult::Move
            } else if effect.0 & DROPEFFECT_COPY.0 != 0 {
                DragResult::Copy
            } else if effect.0 & DROPEFFECT_LINK.0 != 0 {
                DragResult::Link
            } else {
                DragResult::None
            })
        })();
        for p in pidls {
            CoTaskMemFree(Some(p as *const c_void));
        }
        result.unwrap_or(DragResult::None)
    }
}

/// Posición del cursor en píxeles físicos dentro de la ventana de Luna. Al soltar algo que viene
/// de otra aplicación, la ventana de primer plano sigue siendo la suya: no sirve como referencia.
pub fn cursor_client_pos() -> Option<(f32, f32)> {
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        let hwnd = crate::extra::app_window()?;
        if !ScreenToClient(hwnd, &mut pt).as_bool() {
            return None;
        }
        Some((pt.x as f32, pt.y as f32))
    }
}

/// Teclas modificadoras pulsadas ahora mismo.
pub fn key_mods() -> KeyMods {
    unsafe {
        KeyMods {
            ctrl: GetKeyState(VK_CONTROL.0 as i32) < 0,
            shift: GetKeyState(VK_SHIFT.0 as i32) < 0,
            alt: GetKeyState(VK_MENU.0 as i32) < 0,
        }
    }
}

/// Muestra el cuadro de mensaje nativo (para errores fatales al arrancar).
pub fn message_box(title: &str, text: &str) {
    let t = wide(title);
    let m = wide(text);
    unsafe {
        MessageBoxW(None, pcw(&m), pcw(&t), MB_OK | MB_ICONERROR);
    }
}

/// Idiomas de la interfaz del usuario por preferencia, como `es_ES` (I18N-03 en Windows).
pub fn ui_languages() -> Vec<String> {
    use windows::Win32::Globalization::*;
    let mut out = Vec::new();
    unsafe {
        let (mut n, mut len) = (0u32, 0u32);
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, None, &mut len).is_ok() && len > 0 {
            let mut buf = vec![0u16; len as usize];
            if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, Some(PWSTR(buf.as_mut_ptr())), &mut len).is_ok() {
                for part in buf.split(|&c| c == 0).filter(|s| !s.is_empty()) {
                    out.push(String::from_utf16_lossy(part).replace('-', "_"));
                }
            }
        }
        if out.is_empty() {
            let mut buf = [0u16; 85];
            if GetUserDefaultLocaleName(&mut buf) > 0 {
                out.push(from_wide_buf(&buf).to_string_lossy().replace('-', "_"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Solo la de CPU: en el modo de segundo plano, un hilo hace esperar a la ventana.
    #[test]
    fn la_prioridad_baja_no_es_el_modo_de_segundo_plano() {
        let lowered = std::thread::spawn(|| {
            lower_thread_priority();
            unsafe { GetThreadPriority(GetCurrentThread()) }
        });
        assert_eq!(lowered.join().unwrap(), THREAD_PRIORITY_BELOW_NORMAL.0);
    }

    #[test]
    fn ordenes_de_windows_terminal() {
        assert_eq!(wt_args(Path::new(r"C:\a b")), ["-d", r"C:\a b"]);
        assert_eq!(wt_args(Path::new(r"C:\a;b")), ["-d", r"C:\a\;b"]);
        let exe = crate::wsl_exe();
        let dir = r"\\wsl.localhost\Ubuntu\home\u\a;b";
        assert_eq!(wt_args(Path::new(dir)), ["-p", "Ubuntu", &exe, "-d", "Ubuntu", "--cd", r"\\wsl.localhost\Ubuntu\home\u\a\;b"]);
        assert!(Path::new(&exe).is_absolute());
    }

    /// Con una papelera de mentira: se lee cada `$I` que tenga su `$R`.
    #[test]
    fn lo_que_hay_en_una_papelera() {
        let dir = std::env::temp_dir().join(format!("luna-papelera-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let info = |name: &str, original: &str| {
            let path: Vec<u16> = original.encode_utf16().chain([0]).collect();
            let mut data = Vec::new();
            data.extend(2u64.to_le_bytes());
            data.extend(6u64.to_le_bytes());
            data.extend(133_000_000_000_000_000u64.to_le_bytes());
            data.extend((path.len() as u32).to_le_bytes());
            data.extend(path.iter().flat_map(|c| c.to_le_bytes()));
            std::fs::write(dir.join(name), data).unwrap();
        };
        info("$IAAA.txt", r"C:\una\carta.txt");
        std::fs::write(dir.join("$RAAA.txt"), "carta").unwrap();
        // Uno cuyo contenido ya no está.
        info("$IBBB.txt", r"C:\una\ida.txt");
        let mut got = Vec::new();
        items_in(&dir, &mut got);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].name.to_str(), got[0].original.as_path()), (Some("carta.txt"), Path::new(r"C:\una\carta.txt")));
        assert_eq!(got[0].real_path, dir.join("$RAAA.txt"));
        forget_recycled(&got[0].real_path);
        assert!(!dir.join("$IAAA.txt").exists() && dir.join("$RAAA.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
        // Y se sabe quién es uno, para no tocar la de nadie más.
        assert!(user_sid().is_some_and(|s| s.starts_with("S-1-")));
    }

    /// VIRT-20: caducan los borrados hace más de N días; sin fecha o sin caducidad, se conservan.
    #[test]
    fn la_caducidad_de_la_papelera() {
        let item = |deleted: i64| RecycledItem { name: "x".into(), real_path: PathBuf::from("$R x"), original: PathBuf::from("x"), deleted };
        let now = 1_000_000_000;
        let items = vec![item(now - 8 * 86_400), item(now - 6 * 86_400), item(0), item(now)];
        assert_eq!(expiry_cutoff(0, now), None);
        assert_eq!(expiry_cutoff(7, now), Some(now - 7 * 86_400));
        assert!(expired(&items, 0, now).is_empty());
        let old = expired(&items, 7, now);
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].deleted, now - 8 * 86_400);
        // A 30 días no caduca ninguno de estos.
        assert!(expired(&items, 30, now).is_empty());
    }
}
