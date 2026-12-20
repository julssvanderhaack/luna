//! Portapapeles de archivos del escritorio Linux: Wayland con `wl-clipboard-rs` y X11 con
//! propiedad de `CLIPBOARD` propia, para que cortar y copiar viajen también en X11.

use std::hash::{Hash, Hasher};
use std::io::Read;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const GNOME: &str = "x-special/gnome-copied-files";
pub(crate) const URI_LIST: &str = "text/uri-list";
const KDE_CUT: &str = "application/x-kde-cutselection";

fn clipboard() -> &'static Mutex<Option<arboard::Clipboard>> {
    static CLIPBOARD: OnceLock<Mutex<Option<arboard::Clipboard>>> = OnceLock::new();
    CLIPBOARD.get_or_init(|| Mutex::new(arboard::Clipboard::new().ok()))
}

fn on_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty())
}

fn on_x11() -> bool {
    !on_wayland() && std::env::var_os("DISPLAY").is_some_and(|s| !s.is_empty())
}

fn uri(path: &std::path::Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(out)
}

pub(crate) fn uris(paths: &[PathBuf]) -> Result<Vec<String>, String> {
    paths
        .iter()
        .map(|p| uri(p).ok_or_else(|| format!("Ruta inválida: {}", p.display())))
        .collect()
}

pub(crate) fn parse_uris(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .filter_map(|s| {
            let rest = s.strip_prefix("file://")?;
            let rest = rest.strip_prefix("localhost/").map(|s| format!("/{s}")).unwrap_or_else(|| rest.to_string());
            if !rest.starts_with('/') {
                return None;
            }
            let bytes = percent_encoding::percent_decode_str(&rest).collect::<Vec<_>>();
            if bytes.contains(&0) {
                return None;
            }
            Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
        })
        .collect()
}

fn gnome_payload(uris: &[String], cut: bool) -> String {
    format!("{}\n{}", if cut { "cut" } else { "copy" }, uris.join("\n"))
}

pub(crate) fn uri_list_payload(uris: &[String]) -> String {
    format!("{}\r\n", uris.join("\r\n"))
}

fn plain_payload(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n")
}

fn parse_gnome(text: &str) -> Option<(Vec<PathBuf>, bool)> {
    let (action, rest) = text.split_once('\n')?;
    let cut = match action.trim() {
        "cut" => true,
        "copy" => false,
        _ => return None,
    };
    let paths = parse_uris(rest);
    (!paths.is_empty()).then_some((paths, cut))
}

fn files_in_text(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        let path = if line.starts_with("file://") {
            parse_uris(line).into_iter().next()
        } else if line.starts_with('/') {
            let p = PathBuf::from(line);
            std::fs::symlink_metadata(&p).is_ok().then_some(p)
        } else {
            None
        };
        if let Some(path) = path {
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

fn read_wayland(mime: &str) -> Option<String> {
    let (pipe, _) = wl_clipboard_rs::paste::get_contents(
        wl_clipboard_rs::paste::ClipboardType::Regular,
        wl_clipboard_rs::paste::Seat::Unspecified,
        wl_clipboard_rs::paste::MimeType::Specific(mime),
    )
    .ok()?;
    let mut text = String::new();
    pipe.take(4 * 1024 * 1024 + 1).read_to_string(&mut text).ok()?;
    if text.len() > 4 * 1024 * 1024 {
        return None;
    }
    Some(text)
}

struct X11Owner {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    clear: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

static X11_OWNER: Mutex<Option<X11Owner>> = Mutex::new(None);

fn stop_x11_owner(clear: bool) {
    let old = match X11_OWNER.lock() {
        Ok(mut g) => g.take(),
        Err(e) => e.into_inner().take(),
    };
    if let Some(mut o) = old {
        o.clear.store(clear, std::sync::atomic::Ordering::Relaxed);
        o.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(t) = o.thread.take() {
            let _ = t.join();
        }
    }
}

struct X11Atoms {
    clipboard: u32,
    targets: u32,
    utf8: u32,
    text: u32,
    plain: u32,
    plain_utf8: u32,
    uri_list: u32,
    gnome: u32,
    kde: u32,
}

fn intern(conn: &x11rb::rust_connection::RustConnection, name: &[u8]) -> Result<u32, String> {
    x11rb::protocol::xproto::intern_atom(conn, false, name)
        .map_err(|e| e.to_string())?
        .reply()
        .map(|r| r.atom)
        .map_err(|e| e.to_string())
}

fn x11_atoms(conn: &x11rb::rust_connection::RustConnection) -> Result<X11Atoms, String> {
    Ok(X11Atoms {
        clipboard: intern(conn, b"CLIPBOARD")?,
        targets: intern(conn, b"TARGETS")?,
        utf8: intern(conn, b"UTF8_STRING")?,
        text: intern(conn, b"TEXT")?,
        plain: intern(conn, b"text/plain")?,
        plain_utf8: intern(conn, b"text/plain;charset=utf-8")?,
        uri_list: intern(conn, b"text/uri-list")?,
        gnome: intern(conn, GNOME.as_bytes())?,
        kde: intern(conn, KDE_CUT.as_bytes())?,
    })
}

fn start_x11_owner(paths: Vec<PathBuf>, cut: bool) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    stop_x11_owner(false);
    let (ready_tx, ready_rx) = mpsc::channel();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let clear = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (stop_t, clear_t) = (stop.clone(), clear.clone());
    let thread = std::thread::Builder::new()
        .name("luna-x11-clipboard".into())
        .spawn(move || x11_owner_loop(paths, cut, stop_t, clear_t, ready_tx))
        .map_err(|e| e.to_string())?;
    match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(Ok(())) => {}
        Ok(Err(why)) => {
            stop.store(true, Ordering::Relaxed);
            let _ = thread.join();
            return Err(why);
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            let _ = thread.join();
            return Err("No se pudo tomar el portapapeles de X11.".into());
        }
    }
    *X11_OWNER.lock().unwrap_or_else(|e| e.into_inner()) = Some(X11Owner { stop, clear, thread: Some(thread) });
    Ok(())
}

fn respond_property(
    conn: &x11rb::rust_connection::RustConnection,
    requestor: u32,
    property: u32,
    ty: u32,
    format: u8,
    data: &[u8],
) -> bool {
    use x11rb::protocol::xproto::PropMode;
    x11rb::protocol::xproto::change_property(conn, PropMode::REPLACE, requestor, property, ty, format, data.len() as u32, data).is_ok()
}

fn x11_owner_loop(
    paths: Vec<PathBuf>,
    cut: bool,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    clear: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ready: std::sync::mpsc::Sender<Result<(), String>>,
) {
    use std::sync::atomic::Ordering;
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{AtomEnum, CreateWindowAux, EventMask, SelectionNotifyEvent};

    let conn = match x11rb::rust_connection::RustConnection::connect(None) {
        Ok((c, _)) => c,
        Err(e) => {
            let _ = ready.send(Err(format!("No se pudo conectar con X11: {e}")));
            return;
        }
    };
    let Ok(atoms) = x11_atoms(&conn) else {
        let _ = ready.send(Err("No se pudo preparar el portapapeles de X11.".into()));
        return;
    };
    let screen = &conn.setup().roots[0];
    let win = match conn.generate_id() {
        Ok(id) => id,
        Err(e) => {
            let _ = ready.send(Err(e.to_string()));
            return;
        }
    };
    let aux = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    match x11rb::protocol::xproto::create_window(
        &conn,
        0,
        win,
        screen.root,
        0,
        0,
        1,
        1,
        0,
        x11rb::protocol::xproto::WindowClass::INPUT_OUTPUT,
        0,
        &aux,
    ) {
        Ok(cookie) => {
            let _ = cookie.check();
        }
        Err(_) => {
            let _ = ready.send(Err("No se pudo crear la ventana del portapapeles de X11.".into()));
            return;
        }
    }
    if let Ok(cookie) = x11rb::protocol::xproto::set_selection_owner(&conn, win, atoms.clipboard, x11rb::CURRENT_TIME) {
        let _ = cookie.check();
    }
    let owner = x11rb::protocol::xproto::get_selection_owner(&conn, atoms.clipboard)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.owner);
    if owner != Some(win) {
        let _ = ready.send(Err("Otro programa controla el portapapeles de X11.".into()));
        return;
    }
    let uris = match uris(&paths) {
        Ok(u) => u,
        Err(why) => {
            let _ = ready.send(Err(why));
            return;
        }
    };
    let gnome_text = gnome_payload(&uris, cut);
    let uri_text = uri_list_payload(&uris);
    let plain_text = plain_payload(&paths);
    let _ = ready.send(Ok(()));

    while !stop.load(Ordering::Relaxed) {
        match conn.poll_for_event() {
            Ok(Some(Event::SelectionRequest(ev))) => {
                let property = if ev.property == 0 { ev.target } else { ev.property };
                let mut ok = false;
                let mut send_prop = true;
                if ev.target == atoms.targets {
                    let mut list = vec![
                        atoms.targets,
                        atoms.uri_list,
                        atoms.gnome,
                        atoms.utf8,
                        atoms.text,
                        atoms.plain,
                        atoms.plain_utf8,
                    ];
                    if cut {
                        list.push(atoms.kde);
                    }
                    let mut bytes = Vec::with_capacity(list.len() * 4);
                    for a in &list {
                        bytes.extend_from_slice(&a.to_ne_bytes());
                    }
                    send_prop = respond_property(&conn, ev.requestor, property, AtomEnum::ATOM.into(), 32, &bytes);
                    ok = send_prop;
                } else if ev.target == atoms.uri_list {
                    send_prop = respond_property(&conn, ev.requestor, property, atoms.uri_list, 8, uri_text.as_bytes());
                    ok = send_prop;
                } else if ev.target == atoms.gnome {
                    send_prop = respond_property(&conn, ev.requestor, property, atoms.gnome, 8, gnome_text.as_bytes());
                    ok = send_prop;
                } else if cut && ev.target == atoms.kde {
                    send_prop = respond_property(&conn, ev.requestor, property, atoms.kde, 8, b"1");
                    ok = send_prop;
                } else if ev.target == atoms.utf8
                    || ev.target == atoms.text
                    || ev.target == atoms.plain
                    || ev.target == atoms.plain_utf8
                {
                    let ty = if ev.target == atoms.text { AtomEnum::STRING.into() } else { ev.target };
                    send_prop = respond_property(&conn, ev.requestor, property, ty, 8, plain_text.as_bytes());
                    ok = send_prop;
                }
                let notify = SelectionNotifyEvent {
                    response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: ev.time,
                    requestor: ev.requestor,
                    selection: ev.selection,
                    target: ev.target,
                    property: if ok { property } else { 0 },
                };
                let _ = x11rb::protocol::xproto::send_event(&conn, false, ev.requestor, EventMask::NO_EVENT, notify);
                let _ = conn.flush();
                let _ = send_prop;
            }
            Ok(Some(Event::SelectionClear(ev))) if ev.owner == win => break,
            Ok(Some(_)) => {}
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(_) => break,
        }
    }
    if clear.load(Ordering::Relaxed) {
        let _ = x11rb::protocol::xproto::set_selection_owner(&conn, x11rb::NONE, atoms.clipboard, x11rb::CURRENT_TIME);
        let _ = conn.flush();
    }
}

fn x11_read(target_name: &[u8]) -> Option<Vec<u8>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{AtomEnum, CreateWindowAux, EventMask};
    let (conn, _) = x11rb::rust_connection::RustConnection::connect(None).ok()?;
    let clipboard = intern(&conn, b"CLIPBOARD").ok()?;
    let target = intern(&conn, target_name).ok()?;
    let property = intern(&conn, b"_LUNA_SELECTION").ok()?;
    let win = conn.generate_id().ok()?;
    let screen = &conn.setup().roots[0];
    let aux = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    x11rb::protocol::xproto::create_window(
        &conn,
        0,
        win,
        screen.root,
        0,
        0,
        1,
        1,
        0,
        x11rb::protocol::xproto::WindowClass::INPUT_OUTPUT,
        0,
        &aux,
    )
    .ok()?
    .check()
    .ok()?;
    let _ = x11rb::protocol::xproto::convert_selection(&conn, win, clipboard, target, property, x11rb::CURRENT_TIME);
    let _ = conn.flush();
    let started = std::time::Instant::now();
    let mut got = None;
    while started.elapsed() < std::time::Duration::from_millis(500) {
        match conn.poll_for_event() {
            Ok(Some(Event::SelectionNotify(n))) if n.requestor == win && n.selection == clipboard => {
                got = Some(n);
                break;
            }
            Ok(Some(_)) => {}
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    let mut out = None;
    if let Some(n) = got {
        if n.property != 0 {
            if let Ok(cookie) = x11rb::protocol::xproto::get_property(&conn, true, win, n.property, AtomEnum::ANY, 0, 1 << 20) {
                if let Ok(reply) = cookie.reply() {
                    if reply.type_ != 0 && reply.format == 8 && !reply.value.is_empty() {
                        out = Some(reply.value);
                    }
                }
            }
        }
    }
    let _ = x11rb::protocol::xproto::destroy_window(&conn, win);
    let _ = conn.flush();
    out
}

/// Qué hay en el portapapeles de X11 y si es un corte.
fn x11_get_files() -> Option<(Vec<PathBuf>, bool)> {
    if let Some(bytes) = x11_read(GNOME.as_bytes()) {
        let text = String::from_utf8_lossy(&bytes);
        if let Some(found) = parse_gnome(&text) {
            return Some(found);
        }
    }
    if let Some(bytes) = x11_read(URI_LIST.as_bytes()) {
        let text = String::from_utf8_lossy(&bytes);
        let paths = parse_uris(&text);
        if !paths.is_empty() {
            let cut = x11_read(KDE_CUT.as_bytes()).is_some_and(|b| String::from_utf8_lossy(&b).trim() == "1");
            return Some((paths, cut));
        }
    }
    for target in [b"UTF8_STRING".as_slice(), b"text/plain;charset=utf-8", b"text/plain"] {
        if let Some(bytes) = x11_read(target) {
            let text = String::from_utf8_lossy(&bytes);
            let paths = files_in_text(&text);
            if !paths.is_empty() {
                return Some((paths, false));
            }
        }
    }
    None
}

pub fn clipboard_set_files(paths: &[PathBuf], cut: bool) -> Result<(), String> {
    if paths.is_empty() {
        return Err("No hay archivos seleccionados".into());
    }
    let uris = uris(paths)?;
    if on_wayland() {
        use wl_clipboard_rs::copy;
        let mime = |s: &str| copy::MimeType::Specific(s.into());
        let bytes = |s: String| copy::Source::Bytes(s.into_bytes().into_boxed_slice());
        let mut sources = vec![
            copy::MimeSource { source: bytes(gnome_payload(&uris, cut)), mime_type: mime(GNOME) },
            copy::MimeSource { source: bytes(uri_list_payload(&uris)), mime_type: mime(URI_LIST) },
            copy::MimeSource { source: bytes(plain_payload(paths)), mime_type: copy::MimeType::Text },
        ];
        if cut {
            sources.push(copy::MimeSource { source: bytes("1".into()), mime_type: mime(KDE_CUT) });
        }
        let mut options = copy::Options::new();
        options.clipboard(copy::ClipboardType::Regular);
        return options.copy_multi(sources).map_err(|e| e.to_string());
    }
    if on_x11() {
        return start_x11_owner(paths.to_vec(), cut);
    }
    if cut {
        return Err("Cortar archivos necesita una sesión gráfica Wayland o X11".into());
    }
    let mut lock = clipboard().lock().map_err(|e| e.to_string())?;
    let cb = lock.as_mut().ok_or("Portapapeles no disponible")?;
    cb.set().file_list(paths).map_err(|e| e.to_string())
}

pub fn clipboard_get_files() -> Option<(Vec<PathBuf>, bool)> {
    if on_wayland() {
        if let Some(text) = read_wayland(GNOME) {
            if let Some(found) = parse_gnome(&text) {
                return Some(found);
            }
        }
        if let Some(text) = read_wayland(URI_LIST) {
            let paths = parse_uris(&text);
            if !paths.is_empty() {
                return Some((paths, read_wayland(KDE_CUT).is_some_and(|s| s.trim() == "1")));
            }
        }
        for target in ["UTF8_STRING", "text/plain;charset=utf-8", "text/plain"] {
            if let Some(text) = read_wayland(target) {
                let paths = files_in_text(&text);
                if !paths.is_empty() {
                    return Some((paths, false));
                }
            }
        }
    }
    if on_x11() {
        if let Some(found) = x11_get_files() {
            return Some(found);
        }
    }
    if let Ok(mut lock) = clipboard().lock() {
        let cb = lock.as_mut()?;
        if let Ok(paths) = cb.get().file_list() {
            if !paths.is_empty() {
                return Some((paths, false));
            }
        }
        if let Ok(text) = cb.get_text() {
            let paths = files_in_text(&text);
            if !paths.is_empty() {
                return Some((paths, false));
            }
        }
    }
    None
}

pub fn clipboard_has_files() -> bool {
    clipboard_get_files().is_some()
}

pub fn clipboard_clear() {
    if !on_wayland() {
        stop_x11_owner(true);
    }
    if let Ok(mut lock) = clipboard().lock() {
        if let Some(cb) = lock.as_mut() {
            let _ = cb.clear();
        }
    }
}

pub fn clipboard_set_text(text: &str) -> Result<(), String> {
    if !on_wayland() {
        stop_x11_owner(false);
    }
    let mut lock = clipboard().lock().map_err(|e| e.to_string())?;
    lock.as_mut().ok_or("Portapapeles no disponible")?.set_text(text).map_err(|e| e.to_string())
}

pub fn clipboard_sequence() -> u32 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    if let Some((paths, cut)) = clipboard_get_files() {
        paths.hash(&mut hash);
        cut.hash(&mut hash);
    } else if let Ok(mut lock) = clipboard().lock() {
        if let Some(cb) = lock.as_mut() {
            cb.get_text().ok().hash(&mut hash);
        }
    }
    hash.finish() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_round_trip_without_assuming_utf8() {
        let paths = [PathBuf::from("/tmp/a b ñ"), PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/\xff".to_vec()))];
        for path in &paths {
            assert_eq!(parse_uris(&uri(path).unwrap()), vec![path.clone()]);
        }
        assert!(parse_uris("file://other-host/tmp/a").is_empty());
        let encoded: Vec<String> = paths.iter().map(|p| uri(p).unwrap()).collect();
        assert_eq!(parse_gnome(&gnome_payload(&encoded, true)).unwrap().1, true);
        assert_eq!(parse_gnome(&gnome_payload(&encoded, false)).unwrap().0, paths);
        assert_eq!(parse_uris(&uri_list_payload(&encoded)), paths);
    }

    #[test]
    fn plain_text_only_accepts_existing_root_paths() {
        let dir = std::env::temp_dir().join(format!("luna-clip-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("nota.txt");
        std::fs::write(&file, b"x").unwrap();
        let text = format!("{}\n/no/existe/-\n{}\n", file.display(), uri(&file).unwrap());
        assert_eq!(files_in_text(&text), vec![file.clone()]);
        assert!(files_in_text("hola mundo\nfile://other-host/tmp").is_empty());
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
