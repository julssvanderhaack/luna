//! Lo que comparten las herramientas: tamaños, fechas y lectura con hash.

use luna_core::bg::Cancel;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub static SIZE_IEC: AtomicBool = AtomicBool::new(false);

/// Tamaño con el formato de la aplicación.
pub fn size_text(bytes: u64) -> String {
    luna_core::format::size(bytes as i64, SIZE_IEC.load(Ordering::Relaxed))
}

/// Fecha de modificación para las tablas.
pub fn date_text(secs: i64) -> String {
    luna_core::format::date(secs, luna_core::format::DateStyle::Local)
}

/// Hash de los primeros `limit` bytes (o de todo, con `None`). Lecturas de 1 MiB.
/// `None` si no se pudo leer entero (FALLO-05: un archivo mal leído nunca es igual a otro)
/// o si se canceló.
pub fn hash_file(path: &Path, limit: Option<u64>, cancel: &Cancel) -> Option<u128> {
    let mut f = std::fs::File::open(path).ok()?;
    let expected = match limit {
        Some(l) => l.min(f.metadata().ok()?.len()),
        None => f.metadata().ok()?.len(),
    };
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done: u64 = 0;
    while done < expected {
        if cancel.is_cancelled() {
            return None;
        }
        let want = ((expected - done) as usize).min(buf.len());
        let n = match f.read(&mut buf[..want]) {
            Ok(0) => return None, // se acortó mientras se leía
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        h.update(&buf[..n]);
        done += n as u64;
    }
    Some(h.digest128())
}

/// Segundos Unix de la fecha de modificación.
pub fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Atributos de Windows que importan aquí (oculto, solo en la nube).
pub fn attrs(meta: &std::fs::Metadata) -> luna_platform::Attrs {
    luna_platform::attrs(meta)
}

/// Nombre visible de una carpeta: su último componente o la ruta entera (raíz de unidad).
pub fn folder_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}
