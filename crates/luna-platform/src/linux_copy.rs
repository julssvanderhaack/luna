//! Copiar un archivo en Linux. Si el disco sabe (Btrfs, XFS…), la copia comparte los datos con el
//! original: es instantánea y no ocupa más. Si no, la hace el núcleo y, si tampoco puede, se lee y
//! se escribe. Se conservan los huecos, los permisos, la fecha y los atributos extendidos, y lo que
//! falla al cerrar cuenta como error: es cuando una carpeta de red avisa de que no cabía.

use crate::{CopyError, CopyProgress};
use rustix::fs::{FileType, Mode, SeekFrom, XattrFlags, CWD};
use rustix::io::Errno;
use std::fs::{File, Metadata, OpenOptions, Permissions};
use std::io;
use std::os::fd::IntoRawFd;
use std::os::unix::fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// Lo que copia el núcleo de una vez: entre una y otra se mira si hay que parar.
const CHUNK: u64 = 8 << 20;
/// Lo que se lee de una vez cuando no lo hace el núcleo, como mucho y como poco.
const BUFFER: (u64, u64) = (64 << 10, 1 << 20);

fn refused(e: io::Error) -> CopyError {
    if e.kind() == io::ErrorKind::AlreadyExists { CopyError::Exists } else { CopyError::Io(e) }
}

/// Copia un archivo (o un enlace, como enlace) sin pisar nunca el destino. Si falla o se cancela,
/// no queda destino a medias.
pub(crate) fn copy_file(src: &Path, dst: &Path, progress: CopyProgress) -> Result<(), CopyError> {
    let meta = std::fs::symlink_metadata(src).map_err(CopyError::Io)?;
    let kind = meta.file_type();
    if kind.is_symlink() {
        return std::fs::read_link(src).and_then(|to| std::os::unix::fs::symlink(to, dst)).map_err(refused);
    }
    if kind.is_fifo() {
        // Abrir una tubería espera a que alguien escriba en ella, quizá para siempre: se hace otra.
        let mode = Mode::from_raw_mode(meta.mode() & 0o777);
        return rustix::fs::mknodat(CWD, dst, FileType::Fifo, mode, 0).map_err(|e| refused(e.into()));
    }
    if !kind.is_file() {
        let why = if kind.is_socket() { "es un socket: no tiene nada que copiar" } else { "es un dispositivo, no un archivo" };
        return Err(CopyError::Io(io::Error::new(io::ErrorKind::Unsupported, why)));
    }
    let input = File::open(src).map_err(CopyError::Io)?;
    // Hasta que esté entera, solo la puede leer su dueño.
    let output = OpenOptions::new().write(true).create_new(true).mode(0o600).open(dst).map_err(refused)?;
    let done = contents(&input, &output, &meta, progress).and_then(|()| {
        dress(&input, &output, &meta);
        close_file(output).map_err(CopyError::Io)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    done
}

/// Cierra un archivo recién escrito y dice si se ha guardado. Soltarlo sin más calla el error.
pub fn close_file(file: File) -> io::Result<()> {
    // SAFETY: el descriptor era de `file`, que lo cede: nadie más lo cierra ni lo usa.
    unsafe { rustix::io::try_close(file.into_raw_fd()) }.map_err(Into::into)
}

/// Espera a que los discos en los que están esas rutas hayan guardado todo lo escrito: hasta entonces
/// puede estar solo en memoria. Hacerlo una vez para muchos archivos cuesta lo que hacerlo para uno.
pub fn settle<'a>(paths: impl Iterator<Item = &'a Path>) -> io::Result<()> {
    let mut disks = Vec::new();
    for path in paths {
        let Ok(disk) = std::fs::symlink_metadata(path).map(|m| m.dev()) else { continue };
        if disks.contains(&disk) {
            continue;
        }
        disks.push(disk);
        match File::open(path.parent().unwrap_or(path)) {
            Ok(folder) => rustix::fs::syncfs(folder)?,
            // Hay carpetas en las que se puede escribir y no mirar.
            Err(_) => rustix::fs::sync(),
        }
    }
    Ok(())
}

fn contents(input: &File, output: &File, meta: &Metadata, progress: CopyProgress) -> Result<(), CopyError> {
    let total = meta.len();
    let mut go_on = |at: u64| if progress(at, total) { Ok(()) } else { Err(CopyError::Cancelled) };
    if total > 0 && rustix::fs::ioctl_ficlone(output, input).is_ok() {
        return go_on(total);
    }
    let mut copier = Copier { input, output, in_kernel: true, buffer: Vec::new() };
    let sparse = meta.blocks() * 512 < total;
    let mut at = 0;
    'file: while at < total {
        let end;
        (at, end) = if sparse { next_data(input, at, total) } else { (at, total) };
        while at < end {
            let n = copier.step(at, end - at).map_err(CopyError::Io)?;
            if n == 0 {
                // Ha encogido mientras se copiaba.
                break 'file;
            }
            at += n;
            go_on(at)?;
        }
    }
    if sparse {
        // El hueco del final también mide.
        output.set_len(at).map_err(CopyError::Io)?;
    }
    // Lo que haya crecido mientras tanto. Y los de /proc dicen medir 0 y no están vacíos.
    if total == 0 || input.metadata().is_ok_and(|m| m.len() > at) {
        loop {
            let n = copier.step(at, CHUNK).map_err(CopyError::Io)?;
            if n == 0 {
                break;
            }
            at += n;
            go_on(at)?;
        }
    }
    Ok(())
}

/// El siguiente trozo con datos desde `at`: lo de antes es un hueco, y no se escribe.
fn next_data(input: &File, at: u64, total: u64) -> (u64, u64) {
    match rustix::fs::seek(input, SeekFrom::Data(at)) {
        Ok(from) if from < total => {
            let to = rustix::fs::seek(input, SeekFrom::Hole(from)).ok().filter(|to| *to > from);
            (from, to.unwrap_or(total).min(total))
        }
        // Lo que queda es un hueco.
        Ok(_) | Err(Errno::NXIO) => (total, total),
        // Este disco no los distingue.
        Err(_) => (at, total),
    }
}

struct Copier<'a> {
    input: &'a File,
    output: &'a File,
    in_kernel: bool,
    buffer: Vec<u8>,
}

impl Copier<'_> {
    /// Copia desde `at` hasta `max` bytes y dice cuántos; 0, si no queda nada.
    fn step(&mut self, at: u64, max: u64) -> io::Result<u64> {
        if self.in_kernel {
            let (mut from, mut to) = (at, at);
            match rustix::fs::copy_file_range(self.input, Some(&mut from), self.output, Some(&mut to), max.min(CHUNK) as usize) {
                Ok(n) if n > 0 => return Ok(n as u64),
                // No sabe entre estos dos discos, o con este archivo. Se sigue a mano y, si de verdad
                // hay un error, saldrá ahí.
                _ => self.in_kernel = false,
            }
        }
        if self.buffer.is_empty() {
            self.buffer.resize(max.clamp(BUFFER.0, BUFFER.1) as usize, 0);
        }
        let room = max.min(self.buffer.len() as u64) as usize;
        let n = loop {
            match self.input.read_at(&mut self.buffer[..room], at) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                read => break read?,
            }
        };
        self.output.write_all_at(&self.buffer[..n], at)?;
        Ok(n as u64)
    }
}

/// Lo demás que tenía el original. Lo que no admita el disco de destino se queda por el camino.
fn dress(input: &File, output: &File, meta: &Metadata) {
    copy_xattrs(input, output);
    // Ejecutarse como su dueño (setuid) solo vale si el dueño es el mismo.
    let same_owner = output.metadata().is_ok_and(|m| (m.uid(), m.gid()) == (meta.uid(), meta.gid()));
    let mode = meta.mode() & if same_owner { 0o7777 } else { 0o777 };
    let _ = output.set_permissions(Permissions::from_mode(mode));
    if let Ok(modified) = meta.modified() {
        let _ = output.set_modified(modified);
    }
}

/// Los permisos, los atributos extendidos y la fecha de una carpeta, cuando ya está todo dentro.
pub(crate) fn copy_dir_metadata(src: &Path, dst: &Path) -> io::Result<()> {
    let (from, to) = (File::open(src)?, File::open(dst)?);
    let meta = from.metadata()?;
    copy_xattrs(&from, &to);
    to.set_permissions(Permissions::from_mode(meta.mode() & 0o7777))?;
    to.set_modified(meta.modified()?)
}

/// Los atributos extendidos del usuario (etiquetas, de dónde se bajó…) y las listas de acceso.
fn copy_xattrs(from: &File, to: &File) {
    let Ok(size @ 1..) = rustix::fs::flistxattr_query(from) else { return };
    let mut names = vec![0; size];
    let Ok(size) = rustix::fs::flistxattr(from, names.as_mut_slice()) else { return };
    let ours = |name: &&[u8]| name.starts_with(b"user.") || name.starts_with(b"system.posix_acl_");
    for name in names[..size].split(|b| *b == 0).filter(ours) {
        let Ok(size) = rustix::fs::fgetxattr_query(from, name) else { continue };
        let mut value = vec![0; size];
        // Vacío no es que falte: sin sitio donde dejarlo no hay nada que leer.
        let size = if size == 0 { Ok(0) } else { rustix::fs::fgetxattr(from, name, value.as_mut_slice()) };
        if let Ok(size) = size {
            let _ = rustix::fs::fsetxattr(to, name, &value[..size], XattrFlags::empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Una carpeta de pruebas que se borra sola, en un disco de verdad: /tmp suele estar en memoria.
    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Dir {
            static N: AtomicU32 = AtomicU32::new(0);
            let base = std::env::var_os("LUNA_TEST_DIR").map_or_else(|| PathBuf::from("/var/tmp"), PathBuf::from);
            let dir = base.join(format!("luna-copia-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }

        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn copy(from: &Path, to: &Path) -> Result<(), CopyError> {
        copy_file(from, to, &mut |_, _| true)
    }

    /// Los mismos datos por los tres caminos: compartiendo, en el núcleo y a mano.
    #[test]
    fn el_contenido_llega_igual_por_cualquier_camino() {
        let d = Dir::new();
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(d.at("a"), &data).unwrap();
        copy(&d.at("a"), &d.at("b")).unwrap();
        assert!(std::fs::read(d.at("b")).unwrap() == data);
        for in_kernel in [true, false] {
            let (input, output) = (File::open(d.at("a")).unwrap(), File::create(d.at("c")).unwrap());
            let mut copier = Copier { input: &input, output: &output, in_kernel, buffer: Vec::new() };
            let mut at = 0;
            while let Ok(n @ 1..) = copier.step(at, u64::MAX) {
                at += n;
            }
            assert!(std::fs::read(d.at("c")).unwrap() == data, "en el núcleo: {in_kernel}");
        }
        // De un disco a otro, y lo que dice medir 0 sin estar vacío.
        let other = std::env::temp_dir().join(format!("luna-copia-{}", std::process::id()));
        copy(&d.at("a"), &other).unwrap();
        assert!(std::fs::read(&other).unwrap() == data);
        std::fs::remove_file(other).unwrap();
        copy(Path::new("/proc/self/status"), &d.at("proc")).unwrap();
        assert!(std::fs::read_to_string(d.at("proc")).unwrap().contains("Pid:"));
        std::fs::write(d.at("vacío"), "").unwrap();
        copy(&d.at("vacío"), &d.at("vacío 2")).unwrap();
        assert_eq!(std::fs::metadata(d.at("vacío 2")).unwrap().len(), 0);
    }

    #[test]
    fn no_pisa_y_cancelar_no_deja_restos() {
        let d = Dir::new();
        std::fs::write(d.at("a"), "nuevo").unwrap();
        std::fs::write(d.at("b"), "viejo").unwrap();
        assert!(matches!(copy(&d.at("a"), &d.at("b")), Err(CopyError::Exists)));
        assert_eq!(std::fs::read(d.at("b")).unwrap(), b"viejo");
        assert!(matches!(copy_file(&d.at("a"), &d.at("c"), &mut |_, _| false), Err(CopyError::Cancelled)));
        assert!(!d.at("c").exists());
    }

    /// 1 MB en medio de 200: la copia no lo rellena de ceros. Al disco, que comparte los datos, y a
    /// otro, donde hay que saltarse los huecos.
    #[test]
    fn los_huecos_siguen_siendo_huecos() {
        const LEN: u64 = 200 << 20;
        let d = Dir::new();
        let f = File::create(d.at("a")).unwrap();
        f.write_all_at(&[7; 1 << 20], 100 << 20).unwrap();
        f.set_len(LEN).unwrap();
        drop(f);
        let other = std::env::temp_dir().join(format!("luna-huecos-{}", std::process::id()));
        for to in [d.at("b"), other.clone()] {
            let mut last = 0;
            copy_file(&d.at("a"), &to, &mut |at, total| {
                assert!(at >= last && total == LEN);
                last = at;
                true
            })
            .unwrap();
            let f = File::open(&to).unwrap();
            let m = f.metadata().unwrap();
            assert_eq!(m.len(), LEN);
            assert!(m.blocks() * 512 < 8 << 20, "ocupa {} en {}", m.blocks() * 512, to.display());
            let mut byte = [0; 3];
            for (i, at) in [(100 << 20) - 1, 100 << 20, LEN - 1].into_iter().enumerate() {
                f.read_exact_at(&mut byte[i..=i], at).unwrap();
            }
            assert_eq!(byte, [0, 7, 0]);
        }
        std::fs::remove_file(other).unwrap();
    }

    #[test]
    fn conserva_permisos_fecha_y_atributos() {
        let d = Dir::new();
        std::fs::write(d.at("a"), "x").unwrap();
        let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_234_567_890);
        let f = File::options().write(true).open(d.at("a")).unwrap();
        for (name, value) in [("user.xdg.tags", "verano"), ("user.vacío", "")] {
            rustix::fs::fsetxattr(&f, name, value.as_bytes(), XattrFlags::empty()).unwrap();
        }
        f.set_modified(when).unwrap();
        f.set_permissions(Permissions::from_mode(0o440)).unwrap();
        copy(&d.at("a"), &d.at("b")).unwrap();
        let m = std::fs::metadata(d.at("b")).unwrap();
        assert_eq!((m.mode() & 0o7777, m.modified().unwrap()), (0o440, when));
        let mut value = [0; 16];
        assert_eq!(rustix::fs::getxattr(d.at("b"), "user.xdg.tags", &mut value[..]), Ok(6));
        assert_eq!(&value[..6], b"verano");
        assert_eq!(rustix::fs::getxattr_query(d.at("b"), "user.vacío"), Ok(0));

        let (from, to) = (d.at("carpeta"), d.at("otra"));
        std::fs::create_dir(&from).unwrap();
        std::fs::create_dir(&to).unwrap();
        rustix::fs::setxattr(&from, "user.color", b"azul", XattrFlags::empty()).unwrap();
        std::fs::set_permissions(&from, Permissions::from_mode(0o750)).unwrap();
        File::open(&from).unwrap().set_modified(when).unwrap();
        copy_dir_metadata(&from, &to).unwrap();
        let m = std::fs::metadata(&to).unwrap();
        assert_eq!((m.mode() & 0o7777, m.modified().unwrap()), (0o750, when));
        assert_eq!(rustix::fs::getxattr_query(&to, "user.color"), Ok(4));
    }

    /// Lo que no es un archivo no se abre: una tubería esperaría para siempre.
    #[test]
    fn ni_tuberias_ni_sockets_lo_dejan_esperando() {
        let d = Dir::new();
        rustix::fs::mknodat(CWD, d.at("tubería"), FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();
        copy(&d.at("tubería"), &d.at("tubería 2")).unwrap();
        assert!(std::fs::symlink_metadata(d.at("tubería 2")).unwrap().file_type().is_fifo());
        assert!(matches!(copy(&d.at("tubería"), &d.at("tubería 2")), Err(CopyError::Exists)));
        let _socket = std::os::unix::net::UnixListener::bind(d.at("s")).unwrap();
        assert!(matches!(copy(&d.at("s"), &d.at("s 2")), Err(CopyError::Io(_))));
        assert!(matches!(copy(Path::new("/dev/null"), &d.at("n")), Err(CopyError::Io(_))));
        assert!(!d.at("s 2").exists() && !d.at("n").exists());
    }

    /// Con `LUNA_TEST_QUOTA`, una carpeta montada que solo al cerrar avisa de que no cabe, como
    /// una de red con la cuota agotada.
    #[test]
    #[ignore = "requiere un montaje que falle al cerrar en LUNA_TEST_QUOTA"]
    fn lo_que_falla_al_cerrar_es_un_error() {
        let full = PathBuf::from(std::env::var_os("LUNA_TEST_QUOTA").expect("LUNA_TEST_QUOTA"));
        let d = Dir::new();
        std::fs::write(d.at("a"), vec![1; 5_000_000]).unwrap();
        assert!(matches!(copy(&d.at("a"), &full.join("a")), Err(CopyError::Io(_))));
        assert!(!full.join("a").exists());
    }
}
