//! Los enlaces de dentro de un comprimido: cuáles se pueden recrear y cómo.
//!
//! Se crean al final, cuando ya está todo lo demás, así que nunca se escribe a través de uno. Solo
//! se recrea el que lleva a algo que ha salido del propio comprimido. Windows no deja crear enlaces
//! simbólicos a cualquiera (hace falta el modo de desarrollador o ser administrador): sin ese
//! permiso, para una carpeta se hace una unión y para un archivo, un enlace duro.

use crate::archive::safe_name;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Lo que no ha quedado como estaba en el comprimido.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Left {
    /// Lo que no se puede guardar: enlaces que no se pueden recrear, dispositivos…
    pub skipped: usize,
    /// Enlaces sustituidos por una unión, un enlace duro o una copia.
    pub replaced: usize,
}

/// Cómo se crea un enlace simbólico: destino, dónde y si es de carpeta.
pub(crate) type Make<'a> = &'a dyn Fn(&Path, &Path, bool) -> io::Result<()>;

struct Link {
    /// Dónde va, desde la raíz.
    at: Vec<String>,
    /// Adónde dice apuntar, desde su carpeta.
    to: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Links {
    /// Por su ruta en minúsculas, que Windows no distingue.
    list: BTreeMap<String, Link>,
    /// Los que ya se sabe que no van.
    refused: usize,
}

fn key(parts: &[String]) -> String {
    parts.join("/").to_lowercase()
}

fn parts(rel: &Path) -> Vec<String> {
    rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect()
}

/// El destino de un enlace, en partes; `None` si no es una ruta relativa.
fn target_parts(target: &str) -> Option<Vec<String>> {
    let s = target.replace('\\', "/");
    if s.is_empty() || s.starts_with('/') || s.as_bytes().get(1) == Some(&b':') {
        return None;
    }
    Some(s.split('/').filter(|c| !c.is_empty() && *c != ".").map(|c| if c == ".." { c.to_string() } else { safe_name(c) }).collect())
}

fn long(dest: &Path, parts: &[String]) -> PathBuf {
    let mut p = dest.to_path_buf();
    p.extend(parts);
    luna_platform::long_path(&p)
}

impl Links {
    /// Un enlace en `rel` que dice apuntar a `target`.
    pub fn add(&mut self, rel: &Path, target: &str) {
        let at = parts(rel);
        let k = key(&at);
        match target_parts(target) {
            Some(to) => {
                // Dos que en Windows se llaman igual: solo cabe uno.
                if self.list.insert(k, Link { at: at.clone(), to }).is_some_and(|old| old.at != at) {
                    self.refused += 1;
                }
            }
            None => {
                self.list.remove(&k);
                self.refused += 1;
            }
        }
    }

    /// Lo que llega después con el mismo nombre que un enlace lo sustituye.
    pub fn remove(&mut self, rel: &Path) {
        self.list.remove(&key(&parts(rel)));
    }

    /// Adónde lleva de verdad, desde la raíz. `None` si en algún momento se sale de ella o si hay
    /// un círculo.
    fn real(&self, link: &Link, depth: u8) -> Option<Vec<String>> {
        let folder = &link.at[..link.at.len().saturating_sub(1)];
        // Leído tal cual, sin mirar por dónde pasa, tampoco se puede salir.
        link.to.iter().try_fold(folder.len(), |level, p| if p == ".." { level.checked_sub(1) } else { Some(level + 1) })?;
        let mut at = folder.to_vec();
        for p in &link.to {
            if p == ".." {
                at.pop()?;
                continue;
            }
            at.push(p.clone());
            if let Some(next) = self.list.get(&key(&at)) {
                if depth == 8 {
                    return None;
                }
                at = self.real(next, depth + 1)?;
            }
        }
        Some(at)
    }

    /// Los crea en `dest`, que ya tiene todo lo demás.
    pub fn create(self, dest: &Path, make: Make) -> Left {
        let mut left = Left { skipped: self.refused, replaced: 0 };
        let mut made = Vec::new();
        for link in self.list.values() {
            // Su propia ruta no puede pasar por otro enlace.
            let through = (1..link.at.len()).any(|n| self.list.contains_key(&key(&link.at[..n])));
            let real = (!through && !link.at.is_empty()).then(|| self.real(link, 0)).flatten();
            let found = real.and_then(|r| {
                let to = long(dest, &r);
                fs::symlink_metadata(&to).ok().filter(|m| !m.file_type().is_symlink()).map(|m| (to, m.is_dir()))
            });
            let at = long(dest, &link.at);
            let (Some((to, dir)), true) = (found, fs::symlink_metadata(&at).is_err()) else {
                left.skipped += 1;
                continue;
            };
            if at.parent().is_some_and(|p| fs::create_dir_all(p).is_err()) {
                left.skipped += 1;
                continue;
            }
            let text: PathBuf = if link.to.is_empty() { PathBuf::from(".") } else { link.to.iter().collect() };
            if make(&text, &at, dir).is_ok() {
                made.push(at);
                continue;
            }
            let other = if dir { luna_platform::junction(&to, &at) } else { fs::hard_link(&to, &at).or_else(|_| fs::copy(&to, &at).map(|_| ())) };
            match other {
                Ok(()) => {
                    left.replaced += 1;
                    made.push(at);
                }
                Err(_) => left.skipped += 1,
            }
        }
        // Un último repaso, con todos puestos: el que acabe fuera se quita.
        if let Ok(root) = fs::canonicalize(dest) {
            for at in made {
                if is_link(&at) && !leads_inside(&root, &at) {
                    remove(&at);
                    left.skipped += 1;
                }
            }
        }
        left
    }
}

fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

fn leads_inside(root: &Path, link: &Path) -> bool {
    fs::canonicalize(link).is_ok_and(|real| real.starts_with(root))
}

/// Quita el enlace, no aquello a lo que lleva.
fn remove(link: &Path) {
    if fs::remove_file(link).is_err() {
        let _ = fs::remove_dir(link);
    }
}

/// Tras sacarlo con otro programa: fuera los enlaces que no lleven a algo de `dest`. Devuelve
/// cuántos eran.
pub(crate) fn prune(dest: &Path) -> usize {
    let Ok(root) = fs::canonicalize(dest) else { return 0 };
    let (mut stack, mut gone) = (vec![luna_platform::long_path(dest)], 0);
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_symlink() {
                if !leads_inside(&root, &e.path()) {
                    remove(&e.path());
                    gone += 1;
                }
            } else if kind.is_dir() {
                stack.push(e.path());
            }
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{compress, extract, Format};
    use luna_core::bg::Task;
    use std::io::Write;

    /// Como en un Windows sin permiso para crear enlaces simbólicos.
    fn denied(_: &Path, _: &Path, _: bool) -> io::Result<()> {
        Err(io::Error::from_raw_os_error(1314))
    }

    /// ¿Puede este usuario crear enlaces simbólicos?
    fn allowed() -> bool {
        let t = tempfile::tempdir().unwrap();
        luna_platform::symlink(Path::new("a"), &t.path().join("b"), false).is_ok()
    }

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    fn read(p: PathBuf) -> String {
        fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    fn same_file(a: PathBuf, b: PathBuf) -> bool {
        luna_platform::file_id(&a, true).is_some_and(|id| luna_platform::file_id(&b, true) == Some(id))
    }

    /// Lo que puede salir mal en los enlaces de un comprimido, y lo que se hace sin permisos.
    #[test]
    #[cfg(windows)]
    fn solo_los_que_no_se_salen() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("secreto"), "no");
        let dest = t.path().join("sale");
        write(&dest.join("real.txt"), "hola");
        write(&dest.join("datos/dentro.txt"), "d");
        write(&dest.join("tapado/x.txt"), "x");
        let mut links = Links::default();
        for (at, to) in [
            // Los que valen: a un archivo, desde una subcarpeta, encadenados y a una carpeta.
            ("copia.txt", "real.txt"),
            ("sub/arriba.txt", "../real.txt"),
            ("cadena.txt", "./copia.txt"),
            ("atajo", "datos"),
            ("por-atajo.txt", "atajo/dentro.txt"),
            // Los que no: fuera, a una ruta completa, a nada, en círculo y donde ya hay algo.
            ("fuera", "../secreto"),
            ("fuera2", "datos/../../secreto"),
            ("absoluto", "/etc/passwd"),
            ("unidad", r"C:\Windows\win.ini"),
            ("roto", "no-existe"),
            ("bucle-a", "bucle-b"),
            ("bucle-b", "bucle-a"),
            ("tapado", "datos"),
            // Leído tal cual no se sale, pero sí pasando por «raiz».
            ("raiz", "."),
            ("trampa", "raiz/../secreto"),
        ] {
            links.add(Path::new(at), to);
        }
        let left = links.create(&dest, &denied);
        assert_eq!(left, Left { skipped: 9, replaced: 6 });
        for gone in ["fuera", "fuera2", "absoluto", "unidad", "roto", "bucle-a", "bucle-b", "trampa"] {
            assert!(fs::symlink_metadata(dest.join(gone)).is_err(), "{gone} no debería estar");
        }
        assert!(!is_link(&dest.join("tapado")) && read(dest.join("tapado/x.txt")) == "x");
        // Los de archivo son el mismo archivo; los de carpeta, una unión que lleva dentro.
        for file in ["copia.txt", r"sub\arriba.txt", "cadena.txt"] {
            assert!(same_file(dest.join(file), dest.join("real.txt")), "{file}");
        }
        assert!(same_file(dest.join("por-atajo.txt"), dest.join(r"datos\dentro.txt")));
        assert!(is_link(&dest.join("atajo")) && is_link(&dest.join("raiz")));
        assert_eq!(read(dest.join(r"atajo\dentro.txt")), "d");
        assert!(leads_inside(&fs::canonicalize(&dest).unwrap(), &dest.join("atajo")));
    }

    /// Con permiso, se crea tal cual venía: relativo y con las barras de Windows.
    #[test]
    #[cfg(windows)]
    fn lo_que_se_pide_a_windows() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("a/b.txt"), "b");
        let mut links = Links::default();
        links.add(Path::new("c/enlace"), "../a/b.txt");
        links.add(Path::new("carpeta"), "a");
        let asked = std::cell::RefCell::new(Vec::new());
        let left = links.create(t.path(), &|to, _, dir| {
            asked.borrow_mut().push((to.to_string_lossy().into_owned(), dir));
            Ok(())
        });
        assert_eq!(left, Left::default());
        assert_eq!(asked.into_inner(), [(r"..\a\b.txt".to_string(), false), ("a".to_string(), true)]);
    }

    /// Se comprime una carpeta con enlaces y sale igual: el de dentro sigue siendo un enlace y el
    /// que lleva a otra carpeta se queda fuera, y se dice.
    #[test]
    #[cfg(windows)]
    fn ida_y_vuelta() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("otro/ajeno.txt"), "ajeno");
        let src = t.path().join("carpeta");
        write(&src.join("datos con ñ/real.txt"), "contenido");
        luna_platform::junction(&src.join("datos con ñ"), &src.join("atajo")).unwrap();
        luna_platform::junction(&t.path().join("otro"), &src.join("fuera")).unwrap();
        for f in [Format::Zip, Format::TarGz, Format::TarXz, Format::TarZst] {
            let dest = t.path().join(format!("salida.{}", f.extension()));
            assert_eq!(compress(std::slice::from_ref(&src), &dest, f, &Task::default()), Ok(1), "{f:?}");
            let out = extract(&dest, &Task::default()).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert_eq!((out.skipped, out.replaced), (0, if allowed() { 0 } else { 1 }), "{f:?}");
            let got = out.path.join("carpeta");
            assert!(is_link(&got.join("atajo")), "{f:?}: sigue siendo un enlace");
            assert!(leads_inside(&fs::canonicalize(&out.path).unwrap(), &got.join("atajo")), "{f:?}: a lo de dentro");
            assert_eq!(read(got.join(r"atajo\real.txt")), "contenido");
            assert!(fs::symlink_metadata(got.join("fuera")).is_err());
            // Borrar lo extraído no se lleva nada de fuera.
            fs::remove_dir_all(&out.path).unwrap();
            fs::remove_file(&dest).unwrap();
        }
        assert_eq!(read(t.path().join("otro/ajeno.txt")), "ajeno");
    }

    /// Los enlaces a archivos que traen un zip o un tar hechos en otro sistema.
    #[test]
    #[cfg(windows)]
    fn de_otro_sistema() {
        let t = tempfile::tempdir().unwrap();
        let zip = t.path().join("de-zip.zip");
        let mut w = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        w.start_file("sub/real.txt", o).unwrap();
        w.write_all(b"hola").unwrap();
        w.add_symlink("enlace.txt", "sub/real.txt", o).unwrap();
        w.add_symlink("malo", "../fuera", o).unwrap();
        w.finish().unwrap();

        let tar = t.path().join("de-tar.tar");
        let mut b = tar::Builder::new(fs::File::create(&tar).unwrap());
        let long = format!("sub/{}.txt", "ñ".repeat(80));
        let mut h = tar::Header::new_ustar();
        h.set_size(4);
        h.set_mode(0o644);
        b.append_data(&mut h.clone(), &long, &b"hola"[..]).unwrap();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        b.append_link(&mut h.clone(), "enlace.txt", &long).unwrap();
        b.append_link(&mut h, "malo", "../fuera").unwrap();
        b.finish().unwrap();

        for (file, real) in [(zip, "sub/real.txt".to_string()), (tar, long)] {
            let out = extract(&file, &Task::default()).unwrap();
            assert_eq!((out.skipped, out.replaced), (1, if allowed() { 0 } else { 1 }), "{}", file.display());
            assert_eq!(read(out.path.join("enlace.txt")), "hola");
            assert!(same_file(out.path.join("enlace.txt"), luna_platform::long_path(&out.path.join(real.replace('/', "\\")))));
            assert!(fs::symlink_metadata(out.path.join("malo")).is_err());
        }
    }

    /// Lo que deja otro programa: fuera los enlaces que se salen, sin tocar aquello a lo que llevan.
    #[test]
    fn repaso_a_lo_de_otro_programa() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("otro/ajeno.txt"), "ajeno");
        let dest = t.path().join("sale");
        write(&dest.join("datos/a.txt"), "a");
        luna_platform::junction(&dest.join("datos"), &dest.join("bien")).unwrap();
        luna_platform::junction(&t.path().join("otro"), &dest.join("datos/mal")).unwrap();
        assert_eq!(prune(&dest), 1);
        assert!(is_link(&dest.join("bien")) && fs::symlink_metadata(dest.join("datos/mal")).is_err());
        assert_eq!(read(t.path().join("otro/ajeno.txt")), "ajeno");
    }
}
