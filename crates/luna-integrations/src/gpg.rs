//! Cifrado con GnuPG (GPG-*), si está Gpg4win (o GnuPG para Windows).
//!
//! Las contraseñas nunca pasan por Luna (GEN-06, GPG-03): las pide el *pinentry* del agente de
//! GnuPG en su propia ventana (Gpg4win trae uno gráfico). Varios elementos o una carpeta se
//! empaquetan directamente en la entrada de `gpg`, sin escribir nada en claro en el disco
//! (GPG-10). El resultado del descifrado se lee de `--status-fd` (fallo H6: una firma de clave
//! desconocida no tira el descifrado).

use crate::archive::{cancelled, common_parent, Out};
use crate::exec;
use crate::tarball::{self, Metered};
use luna_core::bg::Task;
use luna_core::i18n::{tr, trf};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

// ---------------------------------------------------------------------------------------------
// Programas
// ---------------------------------------------------------------------------------------------

fn gnupg_dirs() -> Vec<PathBuf> {
    [("ProgramFiles(x86)", r"GnuPG\bin"), ("ProgramFiles", r"GnuPG\bin"), ("ProgramW6432", r"GnuPG\bin"), ("ProgramFiles(x86)", r"Gpg4win\bin"), ("ProgramFiles", r"Gpg4win\bin")]
        .iter()
        .filter_map(|(v, s)| exec::env_dir(v, s))
        .collect()
}

/// `gpg.exe`. Se descarta el de MSYS/Cygwin (el que trae Git para Windows): no tiene pinentry
/// gráfico y entiende las rutas de otra manera.
fn gpg_exe() -> Option<&'static Path> {
    static GPG: OnceLock<Option<PathBuf>> = OnceLock::new();
    GPG.get_or_init(|| {
        let found = exec::find_program("gpg", &gnupg_dirs(), |p| {
            let s = p.to_string_lossy().to_lowercase();
            s.contains(r"\git\usr\bin") || s.contains(r"\git\mingw") || s.contains("msys") || s.contains("cygwin")
        });
        // En las pruebas vale cualquiera: van con un llavero temporal y sin contraseñas.
        if cfg!(test) { found.or_else(|| exec::env_dir("ProgramFiles", r"Git\usr\bin\gpg.exe").filter(|p| p.is_file())) } else { found }
    })
    .as_deref()
}

/// Kleopatra, el administrador de claves de Gpg4win, si está.
pub fn key_manager() -> Option<&'static Path> {
    static K: OnceLock<Option<PathBuf>> = OnceLock::new();
    K.get_or_init(|| gnupg_dirs().into_iter().map(|d| d.join("kleopatra.exe")).find(|p| p.is_file())).as_deref()
}

/// ¿Está `gpg`?
pub fn available() -> bool {
    gpg_exe().is_some()
}

/// `gpg` sin ventana, con mensajes en inglés para poder interpretarlos (GPG-01).
fn gpg() -> Command {
    let mut c = exec::command(gpg_exe().unwrap_or(Path::new("gpg")), false);
    c.env("LC_ALL", "C").env("LANGUAGE", "C").args(["--batch", "--yes"]);
    c
}

/// ¿Parece cifrado (`.gpg`, `.pgp`, `.asc`)?
pub fn is_encrypted(path: &Path) -> bool {
    let n = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    EXTS.iter().any(|e| n.ends_with(e)) && !path.is_dir()
}

/// Las extensiones de lo cifrado (todas miden lo mismo).
const EXTS: [&str; 3] = [".gpg", ".pgp", ".asc"];

// ---------------------------------------------------------------------------------------------
// Claves (GPG-30…32)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub fpr: String,
    pub keyid: String,
    pub uid: String,
    /// Se puede cifrar para ella.
    pub valid: bool,
    pub verified: bool,
    /// Es de quien usa Luna.
    pub own: bool,
    pub can_sign: bool,
}

impl Key {
    /// «Nombre <correo>  (8 últimos de su número)» y si es propia o está sin verificar (GPG-13).
    pub fn label(&self) -> String {
        let short = &self.keyid[self.keyid.len().saturating_sub(8)..];
        let mut s = format!("{}  ({short})", self.uid);
        if self.own {
            s.push_str(&tr("  · tú"));
        } else if !self.verified {
            s.push_str(&tr("  · sin verificar"));
        }
        s
    }
}

fn unescape_colons(s: &str) -> String {
    s.replace("\\x3a", ":").replace("\\x5c", "\\")
}

/// Analiza `--with-colons` de `--list-keys` y `--list-secret-keys`.
fn parse_keys(public: &str, secret: &str) -> Vec<Key> {
    let mut own = HashSet::new();
    let mut after_sec = false;
    for l in secret.lines() {
        let f: Vec<&str> = l.split(':').collect();
        match f.first().copied() {
            Some("sec") => after_sec = true,
            Some("fpr") if after_sec => {
                own.insert(f.get(9).unwrap_or(&"").to_string());
                after_sec = false;
            }
            _ => {}
        }
    }
    let mut keys: Vec<Key> = Vec::new();
    let mut cur: Option<Key> = None;
    for l in public.lines() {
        let f: Vec<&str> = l.split(':').collect();
        let get = |i: usize| f.get(i).copied().unwrap_or("");
        match get(0) {
            "pub" => {
                keys.extend(cur.take());
                let validity = get(1);
                let caps = get(11);
                // H8: una validez vacía no es «no válida».
                let valid = !validity.starts_with(['r', 'i', 'd', 'e', 'o']) && caps.contains('E');
                cur = Some(Key {
                    fpr: String::new(),
                    keyid: get(4).to_string(),
                    uid: String::new(),
                    valid,
                    verified: validity.starts_with(['f', 'u']),
                    own: false,
                    can_sign: caps.contains('S') && !validity.starts_with(['r', 'i', 'd', 'e']),
                });
            }
            "fpr" => {
                if let Some(k) = cur.as_mut().filter(|k| k.fpr.is_empty()) {
                    k.fpr = get(9).to_string();
                    k.own = own.contains(&k.fpr);
                }
            }
            "uid" => {
                if let Some(k) = cur.as_mut().filter(|k| k.uid.is_empty()) {
                    k.uid = unescape_colons(get(9));
                }
            }
            _ => {}
        }
    }
    keys.extend(cur);
    keys.retain(|k| !k.fpr.is_empty());
    keys
}

/// Las claves que hay. Tarda: en un hilo de fondo.
pub fn load_keys() -> Result<Vec<Key>, String> {
    let run = |what: &str| -> Result<String, String> {
        let mut c = gpg();
        c.args(["--with-colons", what]);
        let o = exec::capture(c, None, Some(Duration::from_secs(10)), None).map_err(|e| e.to_string())?;
        if o.status.is_none() {
            return Err(tr("GnuPG no responde."));
        }
        Ok(o.stdout_text())
    };
    let public = run("--list-keys")?;
    let secret = run("--list-secret-keys").unwrap_or_default();
    Ok(parse_keys(&public, &secret))
}

/// Guarda en el llavero la clave pública de un archivo. Devuelve lo que se cuenta (GPG-32).
pub fn import_key(file: &Path) -> Result<String, String> {
    let mut c = gpg();
    c.arg("--import").arg("--").arg(file);
    let o = exec::capture(c, None, Some(Duration::from_secs(60)), None).map_err(|e| e.to_string())?;
    let text = o.stderr_text();
    if !o.ok() {
        return Err(trf("No se pudo importar: %1", &[&translate_error(&text)]));
    }
    let n = text.split("imported: ").nth(1).map(|s| s.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).filter(|s| !s.is_empty());
    Ok(trf("Claves importadas: %1", &[&n.unwrap_or_else(|| "0".into())]))
}

/// Crea un par de claves propio, para tres años; la contraseña la pide GnuPG (GPG-31).
pub fn create_key(name: &str, email: &str, task: &Task) -> Result<String, String> {
    let (name, email) = (name.trim(), email.trim());
    let who = if email.is_empty() { name.to_string() } else { format!("{name} <{email}>") };
    let mut c = gpg();
    c.arg("--quick-generate-key").arg(&who).args(["default", "default", "3y"]);
    let o = exec::capture(c, None, None, Some(&task.cancel)).map_err(|e| e.to_string())?;
    if o.ok() {
        return Ok(trf("Creado el par de claves de %1", &[&who]));
    }
    let why = if task.is_cancelled() { cancelled() } else { translate_error(&o.stderr_text()) };
    Err(trf("No se pudo crear la clave: %1", &[&why]))
}

// ---------------------------------------------------------------------------------------------
// Mensajes
// ---------------------------------------------------------------------------------------------

/// Traduce los errores de gpg (GPG-25).
fn translate_error(stderr: &str) -> String {
    if stderr.contains("Bad session key") || stderr.contains("Bad passphrase") || stderr.contains("bad passphrase") {
        return tr("La contraseña no es correcta.");
    }
    if stderr.contains("No secret key") {
        return tr("No tienes la clave privada con la que se cifró.");
    }
    if stderr.contains("Operation cancelled") || stderr.contains("cancelled by user") {
        return cancelled();
    }
    if stderr.contains("no valid OpenPGP data") {
        return tr("No es un archivo cifrado con GPG.");
    }
    let lines: Vec<String> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("[GNUPG:]"))
        .map(|l| l.strip_prefix("gpg: ").unwrap_or(l).to_string())
        .collect();
    lines[lines.len().saturating_sub(3)..].join("\n")
}

/// Lo que dice `--status-fd` del descifrado.
#[derive(Debug, Default, PartialEq, Eq)]
struct DecryptStatus {
    ok: bool,
    good_sig: Option<String>,
    bad_sig: bool,
    unknown_key: bool,
}

fn parse_status(text: &str) -> DecryptStatus {
    let mut s = DecryptStatus::default();
    let mut failed = false;
    for l in text.lines() {
        let Some(rest) = l.trim().strip_prefix("[GNUPG:] ") else { continue };
        let mut parts = rest.splitn(3, ' ');
        match parts.next().unwrap_or("") {
            "DECRYPTION_OKAY" => s.ok = true,
            "DECRYPTION_FAILED" => failed = true,
            "GOODSIG" => {
                let _keyid = parts.next();
                s.good_sig = Some(parts.next().unwrap_or("").to_string());
            }
            "BADSIG" => s.bad_sig = true,
            "ERRSIG" | "NO_PUBKEY" => s.unknown_key = true,
            _ => {}
        }
    }
    s.ok &= !failed;
    s
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Cifrar (GPG-10, GPG-11)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    /// Con una contraseña, que pide GnuPG.
    Password,
    /// Para esas personas (sus huellas) y, si acaso, firmado con esa clave propia.
    Keys { recipients: Vec<String>, sign: Option<String> },
}

/// Lo que ha salido bien y lo que no.
#[derive(Debug, Default)]
pub struct Outcome {
    pub created: Vec<PathBuf>,
    pub errors: Vec<String>,
    pub messages: Vec<String>,
}

/// El nombre que se propone para lo cifrado (GPG-12).
pub fn suggested_name(paths: &[PathBuf]) -> String {
    match paths {
        [one] if one.is_dir() => format!("{}.tar.gpg", file_name(one)),
        [one] => format!("{}.gpg", file_name(one)),
        _ => format!("{}.tar.gpg", tr("archivo")),
    }
}

/// Cifra `paths`, juntos, en la carpeta en la que están.
pub fn encrypt(paths: &[PathBuf], name: &str, mode: &Mode, task: &Task) -> Outcome {
    let mut r = Outcome::default();
    match encrypt_to(paths, name, mode, task) {
        Ok(out) => {
            r.messages.push(trf("Cifrado en «%1»", &[&file_name(&out)]));
            r.created.push(out);
        }
        Err(e) => r.errors.push(trf("No se pudo cifrar: %1", &[&e])),
    }
    r
}

fn encrypt_to(paths: &[PathBuf], name: &str, mode: &Mode, task: &Task) -> Result<PathBuf, String> {
    let parent = common_parent(paths)?;
    let out = parent.join(luna_core::names::unique_name(&parent, name));
    let mut c = gpg();
    c.args(["--status-fd", "2", "--output"]).arg(&out);
    match mode {
        Mode::Password => {
            c.args(["--symmetric", "--cipher-algo", "AES256"]);
        }
        Mode::Keys { recipients, sign } => {
            c.args(["--trust-model", "always", "--encrypt"]);
            for f in recipients {
                c.arg("--recipient").arg(f);
            }
            if let Some(s) = sign {
                c.arg("--sign").arg("--local-user").arg(s);
            }
        }
    }
    task.set_total(tarball::measure(paths, &parent, task)?);
    let single = (paths.len() == 1 && paths[0].is_file()).then(|| &paths[0]);
    let write = |w: &mut dyn Write| -> Result<(), String> {
        let Some(file) = single else { return tarball::pack(paths, &parent, Some(&out), w, task).map(|_| ()) };
        let fail = |e: std::io::Error| tarball::why(task, &e);
        let src = std::fs::File::open(luna_platform::long_path(file)).map_err(fail)?;
        std::io::copy(&mut Metered { inner: src, task, quiet: false }, w).map(|_| ()).map_err(fail)
    };
    let res = match exec::feed(c, &task.cancel, write) {
        Err(e) => Err(e.to_string()),
        Ok(_) if task.is_cancelled() => Err(cancelled()),
        // Si gpg falla, deja de leer: lo que cuenta es por qué ha fallado él.
        Ok((_, done)) if !done.ok() => Err(translate_error(&done.stderr_text())),
        Ok((written, _)) => written,
    };
    if res.is_err() {
        let _ = std::fs::remove_file(&out);
    }
    res.map(|()| out)
}

// ---------------------------------------------------------------------------------------------
// Descifrar (GPG-21…25)
// ---------------------------------------------------------------------------------------------

const TAR_EXTS: &[&str] = &[".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tbz2", ".tgz", ".txz", ".tar"];

/// Nombre sin la extensión de cifrado; vacío → «archivo».
fn decrypted_name(path: &Path) -> String {
    let n = file_name(path);
    let low = n.to_lowercase();
    let base = if EXTS.iter().any(|e| low.ends_with(e)) { n[..n.len() - 4].to_string() } else { n };
    if base.trim().is_empty() { tr("archivo") } else { base }
}

/// Si es un paquete tar, el nombre de la carpeta (sin la extensión de tar).
fn tar_folder_name(base: &str) -> Option<String> {
    let low = base.to_lowercase();
    let ext = TAR_EXTS.iter().find(|e| low.ends_with(*e))?;
    let f = base[..base.len() - ext.len()].trim().to_string();
    Some(if f.is_empty() { tr("archivo") } else { f })
}

/// GPG-22: si la carpeta solo contiene otra que se llama como el paquete (`name`), lo de dentro
/// sube un nivel: que no quede `fotos\fotos`.
fn unnest(folder: &Path, name: &str) {
    let Ok(rd) = std::fs::read_dir(folder) else { return };
    let items: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    let [only] = items.as_slice() else { return };
    let is_real_dir = only.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false);
    if !is_real_dir || only.file_name().to_string_lossy().to_lowercase() != name.to_lowercase() {
        return;
    }
    let mut tmp = folder.as_os_str().to_os_string();
    tmp.push(format!(".luna-{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    if tmp.exists() || std::fs::rename(folder, &tmp).is_err() {
        return;
    }
    if std::fs::rename(tmp.join(only.file_name()), folder).is_ok() {
        let _ = std::fs::remove_dir(&tmp);
    } else {
        let _ = std::fs::rename(&tmp, folder);
    }
}

fn decrypt_one(path: &Path, task: &Task, r: &mut Outcome) {
    let Some(dir) = path.parent() else { return };
    let base = decrypted_name(path);
    let folder = tar_folder_name(&base);
    let target = dir.join(luna_core::names::unique_name(dir, folder.as_ref().unwrap_or(&base)));
    let go = || -> Result<DecryptStatus, String> {
        if folder.is_some() {
            std::fs::create_dir(&target).map_err(|e| luna_platform::io_error_text(&e))?;
        }
        task.set_total(std::fs::metadata(path).map_or(0, |m| m.len()));
        let mut c = gpg();
        c.args(["--status-fd", "2", "--decrypt"]).arg("--").arg(path);
        let read = |out: &mut dyn std::io::Read| -> Result<(), String> {
            let mut data = Metered { inner: out, task, quiet: false };
            let res = if folder.is_some() {
                tarball::unpack(&mut data, &target, task).map(|_| ())
            } else {
                Out::new(dir).file(Path::new(&file_name(&target)), &mut data, 0, task).map(|_| ())
            };
            // El relleno del final: si nadie lo lee, gpg cree que ha fallado.
            let _ = std::io::copy(&mut data, &mut std::io::sink());
            res
        };
        let (read, done) = exec::stream(c, &task.cancel, read).map_err(|e| e.to_string())?;
        if task.is_cancelled() {
            return Err(cancelled());
        }
        let text = done.stderr_text();
        let st = parse_status(&text);
        if !st.ok {
            return Err(translate_error(&text));
        }
        read.map(|()| st)
    };
    match go() {
        Ok(st) => {
            if let Some(base) = &folder {
                unnest(&target, base);
            }
            let name = file_name(&target);
            let mut msg = trf("Descifrado en «%1»", &[&name]);
            if let Some(who) = &st.good_sig {
                msg.push_str("  ·  ");
                msg.push_str(&trf("Firma válida de %1", &[who]));
            } else if st.unknown_key {
                msg.push_str("  ·  ");
                msg.push_str(&tr("Firmado con una clave que no tienes"));
            }
            if st.bad_sig {
                // Se conserva lo descifrado, pero el aviso va como error para que se vea.
                r.errors.push(format!("{name}: {}", tr("⚠ ¡La firma NO es válida: el archivo se ha modificado!")));
            }
            r.messages.push(msg);
            r.created.push(target);
        }
        Err(e) => {
            let _ = if folder.is_some() { std::fs::remove_dir_all(&target) } else { std::fs::remove_file(&target) };
            r.errors.push(trf("No se pudo descifrar: %1", &[&format!("{}: {e}", file_name(path))]));
        }
    }
}

/// Descifra cada uno en su carpeta: un archivo o, si era un paquete, una carpeta.
pub fn decrypt(paths: &[PathBuf], task: &Task) -> Outcome {
    let mut r = Outcome::default();
    for p in paths {
        if task.is_cancelled() {
            break;
        }
        decrypt_one(p, task, &mut r);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    const PUB: &str = "tru::1:1700000000:0:3:1:5\n\
pub:u:255:22:AAAA1111BBBB2222:1700000000:::u:::scESC:::::ed25519:::0:\n\
fpr:::::::::FPRMINE0000000000000000AAAA1111BBBB2222:\n\
uid:u::::1700000000::HASH::Yo Mismo <yo@example.com>::::::::::0:\n\
sub:u:255:18:CCCC:1700000000::::::e:::::cv25519::\n\
fpr:::::::::SUBFPR:\n\
pub:-:3072:1:DDDD3333EEEE4444:1700000000:::-:::scESC::::::23::0:\n\
fpr:::::::::FPROTRA:\n\
uid:-::::1700000000::HASH::Otra\\x3a Persona <o@example.com>::::::::::0:\n\
pub:r:3072:1:FFFF5555:1700000000:::-:::sc::::::23::0:\n\
fpr:::::::::FPRREVOCADA:\n\
uid:r::::::::Revocada::::::::::0:\n";
    const SEC: &str = "sec:u:255:22:AAAA1111BBBB2222:1700000000:::u:::scESC:::+:::ed25519::0:\n\
fpr:::::::::FPRMINE0000000000000000AAAA1111BBBB2222:\n";

    #[test]
    fn lee_las_claves() {
        let k = parse_keys(PUB, SEC);
        assert_eq!(k.len(), 3);
        assert!(k[0].own && k[0].valid && k[0].verified && k[0].can_sign);
        assert_eq!(k[0].fpr, "FPRMINE0000000000000000AAAA1111BBBB2222");
        assert_eq!(k[0].label(), "Yo Mismo <yo@example.com>  (BBBB2222)  · tú");
        assert!(!k[1].own && k[1].valid && !k[1].verified);
        assert_eq!(k[1].uid, "Otra: Persona <o@example.com>");
        assert!(k[1].label().ends_with("· sin verificar"));
        assert!(!k[2].valid);
    }

    #[test]
    fn estado_y_errores() {
        let s = parse_status("[GNUPG:] NEWSIG\n[GNUPG:] ERRSIG 1234 1 8 00 170 9 X\n[GNUPG:] NO_PUBKEY 1234\n[GNUPG:] DECRYPTION_OKAY\n[GNUPG:] FAILURE gpg-exit 33554433\n");
        assert!(s.ok && s.unknown_key && !s.bad_sig);
        let s = parse_status("[GNUPG:] GOODSIG ABCD Ana <a@x>\n[GNUPG:] DECRYPTION_OKAY\n");
        assert_eq!(s.good_sig.as_deref(), Some("Ana <a@x>"));
        assert!(!parse_status("[GNUPG:] DECRYPTION_OKAY\n[GNUPG:] DECRYPTION_FAILED\n").ok);
        assert_eq!(translate_error("gpg: decryption failed: Bad session key"), "La contraseña no es correcta.");
        assert_eq!(translate_error("gpg: decryption failed: No secret key"), "No tienes la clave privada con la que se cifró.");
        assert_eq!(translate_error("gpg: no valid OpenPGP data found."), "No es un archivo cifrado con GPG.");
        assert_eq!(translate_error("gpg: a\n[GNUPG:] X\ngpg: b\ngpg: c\ngpg: d\n"), "b\nc\nd");
    }

    #[test]
    fn nombres() {
        assert_eq!(decrypted_name(Path::new("C:/x/informe.pdf.GPG")), "informe.pdf");
        assert_eq!(decrypted_name(Path::new("C:/x/.gpg")), "archivo");
        assert_eq!(tar_folder_name("fotos.tar"), Some("fotos".into()));
        assert_eq!(tar_folder_name("fotos.TGZ"), Some("fotos".into()));
        assert_eq!(tar_folder_name("a.txt"), None);
        assert!(!is_encrypted(Path::new("C:/x/a.txt")));
        assert!(is_encrypted(Path::new("C:/x/a.asc")));
        assert_eq!(suggested_name(&[PathBuf::from("C:/no/existe/a.txt")]), "a.txt.gpg");
        assert_eq!(suggested_name(&[PathBuf::from("C:/x/a"), PathBuf::from("C:/x/b")]), "archivo.tar.gpg");
    }

    #[test]
    fn sube_la_carpeta_repetida() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("fotos");
        std::fs::create_dir_all(f.join("fotos")).unwrap();
        std::fs::write(f.join("fotos").join("a.jpg"), "x").unwrap();
        unnest(&f, "Fotos");
        assert!(f.join("a.jpg").is_file());
        assert!(!f.join("fotos").exists());
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
    }

    /// Con un gpg de verdad, un llavero temporal y una clave sin contraseña: cifrar para uno
    /// mismo y descifrar, un archivo y una carpeta.
    #[test]
    fn ida_y_vuelta() {
        if !available() {
            eprintln!("gpg no está: se salta");
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("llavero");
        std::fs::create_dir(&home).unwrap();
        // Ninguna otra prueba llama a gpg: el llavero de verdad no se toca.
        // El de Git quiere las rutas a su manera («/c/Users/…»).
        let text = home.to_string_lossy().replace('\\', "/");
        let msys = gpg_exe().unwrap().to_string_lossy().contains(r"usr\bin");
        std::env::set_var("GNUPGHOME", if msys { format!("/{}{}", text[..1].to_lowercase(), &text[2..]) } else { text });
        let stop = || {
            let conf = gpg_exe().unwrap().with_file_name("gpgconf.exe");
            let _ = exec::command(&conf, false).args(["--kill", "gpg-agent"]).output();
        };
        let mut c = gpg();
        c.args(["--pinentry-mode", "loopback", "--passphrase", "", "--quick-generate-key", "Prueba <p@example.com>", "default", "default", "never"]);
        let o = exec::capture(c, None, Some(Duration::from_secs(60)), None).unwrap();
        if !o.ok() {
            // El de MSYS no siempre puede crear claves desde fuera de su consola.
            eprintln!("no se pudo crear la clave de prueba: {}", o.stderr_text());
            stop();
            return;
        }
        let keys = load_keys().unwrap();
        assert!(keys.len() == 1 && keys[0].own && keys[0].valid && keys[0].can_sign, "{keys:?}");
        let mode = Mode::Keys { recipients: vec![keys[0].fpr.clone()], sign: Some(keys[0].fpr.clone()) };
        let dir = t.path().join("cosas");
        std::fs::create_dir_all(dir.join("fotos/viaje 日")).unwrap();
        std::fs::write(dir.join("fotos/viaje 日/ñ.txt"), "dentro").unwrap();
        std::fs::write(dir.join("nota Ω.txt"), "hola").unwrap();
        let go = Task::default;
        for (what, name, inside) in [("nota Ω.txt", "nota Ω.txt.gpg", None), ("fotos", "fotos.tar.gpg", Some("viaje 日/ñ.txt"))] {
            let paths = [dir.join(what)];
            assert_eq!(suggested_name(&paths), name);
            let r = encrypt(&paths, name, &mode, &go());
            assert_eq!((r.errors.as_slice(), r.messages.as_slice()), (&[][..], &[format!("Cifrado en «{name}»")][..]));
            let packed = std::fs::read(&r.created[0]).unwrap();
            assert!(!packed.windows(4).any(|w| w == b"hola" || w == b"dent"), "está en claro");
            let r = decrypt(&r.created, &go());
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert!(r.messages[0].contains("Firma válida de Prueba"), "{:?}", r.messages);
            let got = inside.map_or(r.created[0].clone(), |i| r.created[0].join(i));
            assert_eq!(std::fs::read_to_string(&got).unwrap(), if inside.is_some() { "dentro" } else { "hola" }, "{got:?}");
            assert_ne!(r.created[0], paths[0], "no pisa el original");
        }
        // Lo que no está cifrado se dice, y no deja nada.
        std::fs::write(dir.join("falso.txt.gpg"), "no").unwrap();
        let r = decrypt(&[dir.join("falso.txt.gpg")], &go());
        assert!(r.created.is_empty() && r.errors[0].contains("falso.txt.gpg"), "{:?}", r.errors);
        assert!(!dir.join("falso.txt").exists());
        stop();
    }
}
