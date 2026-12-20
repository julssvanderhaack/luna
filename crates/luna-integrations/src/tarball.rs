//! Los `.tar` y sus variantes comprimidas, leídos y escritos dentro de Luna.
//!
//! El `tar.exe` de Windows se cae con los nombres que no caben en la página de códigos del
//! sistema (griego, japonés…). Así, además, se sabe por dónde va y se puede parar. Lo usan los
//! comprimidos y también el cifrado de varios archivos, que los empaqueta sin pasar por el disco.

use crate::archive::{cancelled, dangerous, normalize, safe_relative, Out};
use crate::links::{Left, Links, Make};
use luna_core::bg::Task;
use luna_core::i18n::tr;
use luna_platform::io_error_text;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Un lector que cuenta en la tarea lo que se lee, y que se acaba si se cancela.
pub(crate) struct Metered<'a, R> {
    pub inner: R,
    pub task: &'a Task,
    /// Sin contarlo: solo se puede parar.
    pub quiet: bool,
}

impl<R: Read> Read for Metered<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.task.is_cancelled() {
            return Err(io::Error::other("cancelled"));
        }
        let n = self.inner.read(buf)?;
        if !self.quiet {
            self.task.add(n as u64);
        }
        Ok(n)
    }
}

/// El texto de un error, o «Cancelado.» si es que se ha parado.
pub(crate) fn why(task: &Task, e: &io::Error) -> String {
    if task.is_cancelled() { cancelled() } else { io_error_text(e) }
}

// ---------------------------------------------------------------------------------------------
// Compresión
// ---------------------------------------------------------------------------------------------

/// Descomprime `r` según sus primeros bytes (gzip, xz, bzip2 o zstd); si no es nada de eso, lo
/// deja como está.
pub(crate) fn decoder<'a>(mut r: impl Read + 'a) -> io::Result<Box<dyn Read + 'a>> {
    let mut head = Vec::with_capacity(10);
    (&mut r).take(10).read_to_end(&mut head)?;
    let r = io::Cursor::new(head.clone()).chain(r);
    Ok(match head.as_slice() {
        [0x1f, 0x8b, ..] => Box::new(flate2::read::MultiGzDecoder::new(r)),
        [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => Box::new(liblzma::read::XzDecoder::new_multi_decoder(r)),
        [b'B', b'Z', b'h', b'1'..=b'9', 0x31, 0x41, 0x59, 0x26, 0x53, 0x59] => Box::new(bzip2::read::MultiBzDecoder::new(r)),
        [0x28, 0xb5, 0x2f, 0xfd, ..] => Box::new(zstd::stream::read::Decoder::new(r)?),
        _ => Box::new(r),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Packing {
    Gz,
    Xz,
    Zst,
}

/// Escribe en `out`, comprimido, lo que escriba `body`.
pub(crate) fn encode(packing: Packing, out: impl Write, body: impl FnOnce(&mut dyn Write) -> Result<(), String>) -> Result<(), String> {
    let end = |r: io::Result<()>| r.map_err(|e| io_error_text(&e));
    match packing {
        Packing::Gz => {
            let mut w = flate2::write::GzEncoder::new(out, flate2::Compression::default());
            body(&mut w)?;
            end(w.finish().and_then(|mut o| o.flush()))
        }
        Packing::Xz => {
            // Con varios núcleos, que xz es lento; sin pasarse, que cada uno pide su memoria.
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4) as u32;
            let stream = liblzma::stream::MtStreamBuilder::new().threads(threads).preset(6).check(liblzma::stream::Check::Crc64).encoder().map_err(|e| e.to_string())?;
            let mut w = liblzma::write::XzEncoder::new_stream(out, stream);
            body(&mut w)?;
            end(w.finish().and_then(|mut o| o.flush()))
        }
        Packing::Zst => {
            let mut w = zstd::stream::write::Encoder::new(out, 0).map_err(|e| io_error_text(&e))?;
            body(&mut w)?;
            end(w.finish().and_then(|mut o| o.flush()))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Leer
// ---------------------------------------------------------------------------------------------

pub(crate) enum What {
    File,
    Dir,
    /// Otro nombre para un archivo que va antes en el mismo tar.
    Again(String),
    /// Un enlace simbólico, y adónde dice apuntar.
    Link(String),
    /// Tuberías, dispositivos…: no se sacan.
    Other,
}

pub(crate) struct Member {
    /// La ruta tal cual viene.
    pub raw: String,
    pub what: What,
    pub size: u64,
    pub mtime: i64,
}

/// Un nombre de un tar: UTF-8 y, si no lo es, la página de códigos de Windows en español.
fn text(bytes: &[u8]) -> String {
    std::str::from_utf8(bytes).map(str::to_string).unwrap_or_else(|_| crate::archive::latin(bytes))
}

/// Recorre un tar (comprimido o no). `f` recibe cada elemento y su contenido, y dice si se sigue.
/// Devuelve si se ha llegado al final y, si no se ha podido, por qué.
pub(crate) fn each(r: impl Read, task: &Task, mut f: impl FnMut(&Member, &mut dyn Read) -> Result<bool, String>) -> Result<(), String> {
    let fail = |e: io::Error| if task.is_cancelled() { cancelled() } else { e.to_string() };
    let mut tar = tar::Archive::new(decoder(r).map_err(fail)?);
    for e in tar.entries().map_err(fail)? {
        if task.is_cancelled() {
            return Err(cancelled());
        }
        let mut e = e.map_err(fail)?;
        use tar::EntryType as T;
        let kind = e.header().entry_type();
        let what = match kind {
            T::Directory => What::Dir,
            T::Regular | T::Continuous | T::GNUSparse => What::File,
            T::Link => What::Again(e.link_name_bytes().map(|n| text(&n)).unwrap_or_default()),
            T::Symlink => What::Link(e.link_name_bytes().map(|n| text(&n)).unwrap_or_default()),
            T::XGlobalHeader | T::XHeader | T::GNULongName | T::GNULongLink => continue,
            _ => What::Other,
        };
        let raw = text(&e.path_bytes());
        // Los tar antiguos marcan las carpetas con la barra del final.
        let what = if matches!(what, What::File) && raw.ends_with('/') { What::Dir } else { what };
        let m = Member { raw, what, size: e.size(), mtime: e.header().mtime().map_or(0, |t| t as i64) };
        if !f(&m, &mut e)? {
            break;
        }
    }
    Ok(())
}

/// Saca el tar que llega por `r` en `dest`, una carpeta nueva y vacía. Devuelve lo que no ha
/// podido quedar como estaba. Con una ruta peligrosa, error: lo que se haya sacado hasta ahí está
/// todo en `dest`, y lo borra quien llama.
pub(crate) fn unpack(r: impl Read, dest: &Path, task: &Task) -> Result<Left, String> {
    unpack_with(r, dest, task, &luna_platform::symlink)
}

fn unpack_with(r: impl Read, dest: &Path, task: &Task, make: Make) -> Result<Left, String> {
    let mut out = Out::new(dest);
    let mut left = Left::default();
    // Los enlaces, al final, cuando ya está aquello a lo que llevan.
    let mut links = Links::default();
    // Dónde ha quedado cada ruta: una repetida sustituye a la anterior (así se actualiza un tar).
    let mut done: HashMap<String, PathBuf> = HashMap::new();
    each(r, task, |m, data| {
        let Some(rel) = safe_relative(&m.raw).map_err(|p| dangerous(&p))? else { return Ok(true) };
        let key = normalize(&m.raw);
        match &m.what {
            What::Dir => {
                links.remove(&rel);
                out.dir(&rel)?;
            }
            What::File => {
                links.remove(&rel);
                if let Some(old) = done.get(&key) {
                    let _ = fs::remove_file(old);
                }
                let at = out.file(&rel, data, m.mtime, task)?;
                done.insert(key, at);
            }
            What::Again(of) => match done.get(&normalize(of)).cloned() {
                Some(from) => {
                    links.remove(&rel);
                    if let Some(old) = done.get(&key).filter(|old| **old != from) {
                        let _ = fs::remove_file(old);
                    }
                    let at = match out.hard_link(&rel, &from) {
                        Some(at) => at,
                        None => {
                            left.replaced += 1;
                            let mut src = fs::File::open(&from).map_err(|e| io_error_text(&e))?;
                            out.file(&rel, &mut src, m.mtime, task)?
                        }
                    };
                    done.insert(key, at);
                }
                None => left.skipped += 1,
            },
            What::Link(to) => {
                if let Some(old) = done.remove(&key) {
                    let _ = fs::remove_file(old);
                }
                links.add(&rel, to);
            }
            What::Other => left.skipped += 1,
        }
        Ok(true)
    })?;
    if task.is_cancelled() {
        return Err(cancelled());
    }
    let made = links.create(dest, make);
    Ok(Left { skipped: left.skipped + made.skipped, replaced: left.replaced + made.replaced })
}

// ---------------------------------------------------------------------------------------------
// Escribir
// ---------------------------------------------------------------------------------------------

/// Algo que se mete en un comprimido.
pub(crate) struct Item {
    /// Su ruta dentro, con `/`.
    pub name: String,
    pub path: PathBuf,
    /// Cuánto ocupa; nada si es una carpeta.
    pub size: Option<u64>,
    /// Si es un enlace a algo que también va dentro: la ruta hasta ello, con `/`.
    pub link: Option<String>,
    pub modified: std::time::SystemTime,
}

/// Recorre `paths` (todos de `parent`) con lo que tengan dentro. Un enlace a algo que también va
/// se da como enlace. De los demás, los de archivo cuentan como el archivo y los de carpeta no se
/// siguen, para no dar vueltas ni salirse de lo elegido: devuelve cuántos se han quedado fuera.
/// `skip`: el comprimido que se está haciendo, si cae dentro.
pub(crate) fn walk(paths: &[PathBuf], parent: &Path, skip: Option<&Path>, task: &Task, mut f: impl FnMut(Item) -> Result<(), String>) -> Result<usize, String> {
    // Lo elegido de verdad (sin contar lo que sea un enlace), para saber qué enlaces quedan dentro.
    let real = |p: &PathBuf| {
        let long = luna_platform::long_path(p);
        fs::symlink_metadata(&long).ok().filter(|m| !m.file_type().is_symlink()).and_then(|_| fs::canonicalize(&long).ok())
    };
    let roots: Vec<PathBuf> = paths.iter().filter_map(real).collect();
    let mut left = 0;
    let skip = skip.map(luna_core::places::path_key);
    let mut stack: Vec<PathBuf> = paths.iter().rev().cloned().collect();
    while let Some(p) = stack.pop() {
        if task.is_cancelled() {
            return Err(cancelled());
        }
        if skip.as_ref().is_some_and(|s| *s == luna_core::places::path_key(&p)) {
            continue;
        }
        let rel = p.strip_prefix(parent).map_err(|_| tr("Ruta no válida."))?;
        let name = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        let long = luna_platform::long_path(&p);
        let fail = |e: io::Error| format!("{name}: {}", io_error_text(&e));
        let mut meta = fs::symlink_metadata(&long).map_err(fail)?;
        if meta.file_type().is_symlink() {
            if let Some(to) = inside_link(&long, &roots) {
                let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                f(Item { name, path: long, size: None, link: Some(to), modified })?;
                continue;
            }
            match fs::metadata(&long) {
                Ok(m) if m.is_file() => meta = m,
                _ => {
                    left += 1;
                    continue;
                }
            }
        }
        let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        if meta.is_dir() {
            let mut children: Vec<PathBuf> = fs::read_dir(&long).map_err(fail)?.filter_map(|e| e.ok().map(|e| p.join(e.file_name()))).collect();
            children.sort();
            stack.extend(children.into_iter().rev());
            f(Item { name, path: long, size: None, link: None, modified })?;
        } else if meta.is_file() {
            f(Item { name, path: long, size: Some(meta.len()), link: None, modified })?;
        }
    }
    Ok(left)
}

/// Si el enlace lleva a algo que también va en el comprimido, la ruta de uno a otro.
fn inside_link(link: &Path, roots: &[PathBuf]) -> Option<String> {
    let to = fs::canonicalize(link).ok()?;
    if !roots.iter().any(|r| to.starts_with(r)) {
        return None;
    }
    let from = fs::canonicalize(link.parent()?).ok()?;
    let common = from.components().zip(to.components()).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = from.components().skip(common).map(|_| "..".to_string()).collect();
    parts.extend(to.components().skip(common).map(|c| c.as_os_str().to_string_lossy().into_owned()));
    Some(if parts.is_empty() { ".".into() } else { parts.join("/") })
}

/// Lo que ocupa todo, para saber por dónde se va.
pub(crate) fn measure(paths: &[PathBuf], parent: &Path, task: &Task) -> Result<u64, String> {
    let mut total = 0;
    walk(paths, parent, None, task, |i| {
        total += i.size.unwrap_or(0);
        Ok(())
    })?;
    Ok(total)
}

/// Da justo `left` bytes: si el archivo encoge mientras se lee, es un error (el tar ya ha dicho
/// cuánto mide).
struct Exact<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for Exact<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 || buf.is_empty() {
            return Ok(0);
        }
        let room = (buf.len() as u64).min(self.left) as usize;
        match self.inner.read(&mut buf[..room])? {
            0 => Err(io::Error::other(tr("ha cambiado mientras se leía"))),
            n => {
                self.left -= n as u64;
                Ok(n)
            }
        }
    }
}

/// Escribe en `w` un tar con `paths`. Los nombres, en UTF-8 (cabeceras pax), que entienden todos.
pub(crate) fn pack(paths: &[PathBuf], parent: &Path, skip: Option<&Path>, w: impl Write, task: &Task) -> Result<usize, String> {
    let mut tar = tar::Builder::new(w);
    let left = walk(paths, parent, skip, task, |item| {
        let folder = item.size.is_none() && item.link.is_none();
        let name = if folder { format!("{}/", item.name) } else { item.name };
        let fail = |e: io::Error| format!("{name}: {}", why(task, &e));
        // En la cabecera antigua caben 100 letras sin tildes: lo demás va en la pax.
        let plain = name.is_ascii() && name.len() <= 100;
        // Y lo mismo la ruta de un enlace.
        let far = item.link.as_ref().filter(|to| !to.is_ascii() || to.len() > 100);
        let mut pax = Vec::new();
        if !plain {
            pax.push(("path", name.as_bytes()));
        }
        pax.extend(far.map(|to| ("linkpath", to.as_bytes())));
        if !pax.is_empty() {
            tar.append_pax_extensions(pax).map_err(fail)?;
        }
        let short: String = name.chars().map(|c| if c.is_ascii() { c } else { '_' }).take(99).collect();
        let mut h = tar::Header::new_ustar();
        h.set_path(if plain { &name } else { &short }).map_err(fail)?;
        h.set_mtime(item.modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()));
        h.set_size(item.size.unwrap_or(0));
        h.set_mode(if folder { 0o755 } else { 0o644 });
        h.set_entry_type(if folder { tar::EntryType::Directory } else if item.link.is_some() { tar::EntryType::Symlink } else { tar::EntryType::Regular });
        if let Some(to) = &item.link {
            h.set_mode(0o777);
            h.set_link_name(if far.is_some() { "enlace" } else { to.as_str() }).map_err(fail)?;
        }
        h.set_cksum();
        let Some(size) = item.size else { return tar.append(&h, io::empty()).map_err(fail) };
        let src = fs::File::open(&item.path).map_err(fail)?;
        tar.append(&h, Exact { inner: Metered { inner: src, task, quiet: false }, left: size }).map_err(fail)
    })?;
    tar.into_inner().and_then(|mut w| w.flush()).map_err(|e| why(task, &e))?;
    Ok(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    /// Nombres de cualquier idioma, largos y con las fechas puestas.
    #[test]
    #[cfg(windows)]
    fn ida_y_vuelta() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        let long = format!("largo/{}/{}.txt", "x".repeat(120), "ñ".repeat(90));
        for (p, s) in [("Ωμέγα 日本.txt", "tres"), ("sub 日/hijo [1].txt", "cinco"), (long.as_str(), "largo")] {
            write(&src.join(p), s);
        }
        fs::create_dir(src.join("vacía")).unwrap();
        let paths: Vec<PathBuf> = ["Ωμέγα 日本.txt", "sub 日", "largo", "vacía"].iter().map(|n| src.join(n)).collect();
        let task = Task::default();
        assert_eq!(measure(&paths, &src, &task), Ok(14));
        for packing in [Packing::Gz, Packing::Xz, Packing::Zst] {
            let mut data = Vec::new();
            task.set_total(14);
            encode(packing, &mut data, |w| pack(&paths, &src, None, w, &task).map(|_| ())).unwrap();
            assert_eq!(task.progress(), (14, 14));
            let dest = t.path().join(format!("{packing:?}"));
            fs::create_dir(&dest).unwrap();
            assert_eq!(unpack(&data[..], &dest, &task), Ok(Left::default()));
            assert_eq!(fs::read_to_string(dest.join("Ωμέγα 日本.txt")).unwrap(), "tres");
            assert_eq!(fs::read_to_string(dest.join("sub 日/hijo [1].txt")).unwrap(), "cinco");
            assert_eq!(fs::read_to_string(luna_platform::long_path(&dest.join(long.replace('/', "\\")))).unwrap(), "largo");
            assert!(dest.join("vacía").is_dir());
            let age = |p: PathBuf| fs::metadata(p).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
            assert_eq!(age(dest.join("Ωμέγα 日本.txt")), age(src.join("Ωμέγα 日本.txt")));
        }
    }

    fn header(name: &str, kind: tar::EntryType, size: u64) -> tar::Header {
        let mut h = tar::Header::new_ustar();
        h.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        h.set_entry_type(kind);
        h.set_size(size);
        h.set_mode(0o644);
        h.set_cksum();
        h
    }

    /// Lo repetido, los enlaces y las rutas que se salen.
    #[test]
    fn casos_raros() {
        let t = tempfile::tempdir().unwrap();
        let mut b = tar::Builder::new(Vec::new());
        b.append(&header("./a.txt", tar::EntryType::Regular, 5), &b"viejo"[..]).unwrap();
        b.append(&header("a.txt", tar::EntryType::Regular, 5), &b"nuevo"[..]).unwrap();
        let mut h = header("A.TXT", tar::EntryType::Regular, 4);
        h.set_cksum();
        b.append(&h, &b"otro"[..]).unwrap();
        let mut h = header("b.txt", tar::EntryType::Link, 0);
        h.set_link_name("a.txt").unwrap();
        h.set_cksum();
        b.append(&h, io::empty()).unwrap();
        let mut h = header("enlace", tar::EntryType::Symlink, 0);
        h.set_link_name("/etc/passwd").unwrap();
        h.set_cksum();
        b.append(&h, io::empty()).unwrap();
        let data = b.into_inner().unwrap();
        let dest = t.path().join("sale");
        fs::create_dir(&dest).unwrap();
        // El enlace no se saca, y se dice.
        assert_eq!(unpack(&data[..], &dest, &Task::default()), Ok(Left { skipped: 1, replaced: 0 }));
        assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "nuevo");
        assert_eq!(fs::read_to_string(dest.join("b.txt")).unwrap(), "nuevo");
        // El enlace duro sigue siendo otro nombre del mismo archivo, no una copia.
        assert_eq!(luna_platform::file_id(&dest.join("a.txt"), true), luna_platform::file_id(&dest.join("b.txt"), true));
        assert!(!dest.join("enlace").exists());
        // «A.TXT» es otro archivo para quien hizo el tar: no pisa a «a.txt».
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 3);

        let mut b = tar::Builder::new(Vec::new());
        b.append(&header("../fuera.txt", tar::EntryType::Regular, 1), &b"x"[..]).unwrap();
        let data = b.into_inner().unwrap();
        assert!(unpack(&data[..], &dest, &Task::default()).unwrap_err().contains("peligrosas"));
        assert!(!t.path().join("fuera.txt").exists());

        let stop = Task::default();
        stop.cancel.cancel();
        assert_eq!(unpack(&data[..], &dest, &stop), Err("Cancelado.".to_string()));
    }
}
