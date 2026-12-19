//! Encrypting and decrypting with GnuPG (GPG-01 to 32): what `gpg` is asked,
//! how its answers are read, and the two jobs.
//!
//! Where this differs from REQUISITOS-RUST.md, on purpose:
//! - **The password goes down gpg's standard input** (`--passphrase-fd 0`),
//!   not down a pipe numbered 3 (GPG-03). Handing a child an extra descriptor
//!   takes `unsafe` on Unix and cannot be done the same way on Windows; the
//!   requirement's own note for Windows proposes descriptor 0. What GPG-03 is
//!   for holds everywhere: the password is never an argument, never in a
//!   file, never in a log. gpg reads it one byte at a time up to the end of
//!   the line and takes the rest of the same stream as the data, so a folder
//!   can still be packed straight into gpg with nothing in the clear on disk.
//! - Packing and unpacking the `.tar` is done here (see `archive`), not by
//!   `tar` and `bsdtar`: the same care with paths as «Extraer aquí».
//! - Whether decrypting worked is read from gpg's status lines and not from
//!   its exit code (FALLO-06): a file signed with a key you do not have is
//!   decrypted, and said to be so.
//! - A key with no validity given counts as usable (doubt 8 of part D).

use crate::archive;
use crate::i18n::{tr, Lang};
use crate::i18n_tools::fill;
use crate::jobs::Control;
use crate::ops::unique_name;
use crate::proc::{self, Cmd, RunError};
use std::ffi::OsString;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// GPG-20, GPG-30: how long a question to gpg may take.
pub const QUERY_TIMEOUT: Duration = Duration::from_secs(10);

/// GPG-32: what the file chooser for «Importar clave…» shows.
pub const KEY_FILE_PATTERNS: [&str; 4] = ["*.asc", "*.gpg", "*.pgp", "*.key"];

/// The gpg to call. `home` is only for the tests: everybody else inherits
/// `GNUPGHOME` with the rest of the environment (GPG-01).
#[derive(Clone, Debug)]
pub struct Gpg {
    pub program: OsString,
    pub home: Option<PathBuf>,
}

impl Default for Gpg {
    fn default() -> Gpg {
        Gpg {
            program: "gpg".into(),
            home: None,
        }
    }
}

/// GPG-01: is there a gpg? Without one the menu has no entries for it.
pub fn installed() -> bool {
    proc::find_program("gpg").is_some()
}

/// GPG-02: a name that says «encrypted». That it is a plain file is for
/// whoever has the entry to check.
pub fn is_encrypted_name(name: &str) -> bool {
    let n = name.to_lowercase();
    [".gpg", ".pgp", ".asc"].iter().any(|e| n.ends_with(e) && n.len() > e.len())
}

/// How the result is protected (GPG-10).
#[derive(Clone, PartialEq, Eq)]
pub enum Protect {
    Password(String),
    /// Fingerprints of who may open it, and of the key that signs it, if any.
    Keys {
        recipients: Vec<String>,
        sign_with: Option<String>,
    },
}

/// GPG-03: a password is not something to print, not even while debugging.
impl std::fmt::Debug for Protect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Protect::Password(_) => f.write_str("Password(…)"),
            Protect::Keys { recipients, sign_with } => f.debug_struct("Keys").field("recipients", recipients).field("sign_with", sign_with).finish(),
        }
    }
}

/// GPG-01: every call reads gpg's messages, so they must be in English.
fn gpg(args: &[&str]) -> Cmd {
    Cmd::new("gpg").env("LC_ALL", "C").args(args)
}

/// The arguments that tell gpg to take the password from its input.
const FROM_STDIN: [&str; 4] = ["--pinentry-mode", "loopback", "--passphrase-fd", "0"];

/// GPG-10: what gpg is asked to encrypt. With `input`, that file; without,
/// what comes down its input (the tar of a folder or of several items).
pub fn encrypt_cmd(output: &Path, protect: &Protect, input: Option<&Path>) -> Cmd {
    let mut c = gpg(&["--batch", "--yes", "--output"]).arg(output);
    match protect {
        Protect::Password(_) => c = c.args(FROM_STDIN).args(["--symmetric", "--cipher-algo", "AES256"]),
        Protect::Keys { recipients, sign_with } => {
            // Always trusted: the dialog already marks the keys nobody verified.
            c = c.args(["--trust-model", "always", "--encrypt"]);
            for r in recipients {
                c = c.args(["--recipient", r]);
            }
            if let Some(key) = sign_with {
                c = c.args(["--sign", "--local-user", key]);
            }
        }
    }
    match input {
        Some(path) => c.arg("--").arg(path),
        None => c,
    }
}

/// GPG-10, GPG-12: the name proposed for the result: `name.ext.gpg` for one
/// file, `folder.tar.gpg` for one folder, `archivo.tar.gpg` for several.
pub fn encrypted_name(sources: &[(String, bool)], lang: Lang) -> String {
    match sources {
        [(name, false)] => format!("{name}.gpg"),
        [(name, true)] => format!("{name}.tar.gpg"),
        _ => format!("{}.tar.gpg", tr(lang, "archivo")),
    }
}

/// GPG-12: the heading of the dialog.
pub fn encrypt_heading(names: &[String], lang: Lang) -> String {
    match names {
        [one] => fill(tr(lang, "Cifrar «%1»"), &[one]),
        many => fill(tr(lang, "Cifrar %1 elementos"), &[&many.len().to_string()]),
    }
}

/// Why the dialog «Comprimir y cifrar» does not go on (GPG-14).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormError {
    /// The name is empty or has a `/`: nothing is said, it just stays.
    Name,
    Passwords,
    Nobody,
}

impl FormError {
    pub fn text(&self, lang: Lang) -> &'static str {
        match self {
            FormError::Name => "",
            FormError::Passwords => tr(lang, "Las contraseñas no coinciden o están vacías."),
            FormError::Nobody => tr(lang, "Marca al menos una persona."),
        }
    }
}

/// GPG-14: what was typed in the dialog, checked. `password` and `repeat`
/// when it is by password; `recipients` when it is by keys.
pub fn check_encrypt_form(name: &str, password: Option<(&str, &str)>, recipients: usize) -> Result<(), FormError> {
    if name.trim().is_empty() || name.contains('/') || (cfg!(windows) && name.contains('\\')) {
        return Err(FormError::Name);
    }
    match password {
        Some((p, again)) if p.is_empty() || p != again => Err(FormError::Passwords),
        None if recipients == 0 => Err(FormError::Nobody),
        _ => Ok(()),
    }
}

/// GPG-11: the status bar after encrypting.
pub fn encrypted_text(output: &Path, lang: Lang) -> String {
    fill(tr(lang, "Cifrado en «%1»"), &[&archive::name_of(output)])
}

/// GPG-20: what gpg is asked to tell what a file is locked with.
pub fn needs_passphrase_cmd(file: &Path) -> Cmd {
    gpg(&["--batch", "--pinentry-mode", "cancel", "--list-packets", "--"]).arg(file)
}

/// GPG-20: locked with a password and with no key.
pub fn needs_passphrase_from(output: &str) -> bool {
    output.contains("symkey enc packet") && !output.contains("pubkey enc packet")
}

/// GPG-20: «Contraseña de «X»:».
pub fn passphrase_question(name: &str, lang: Lang) -> String {
    fill(tr(lang, "Contraseña de «%1»:"), &[name])
}

/// What an encrypted file turns into (GPG-21).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plain {
    File(String),
    /// A tar inside: it is unpacked into a folder of this name.
    Folder(String),
}

/// GPG-21: the name without `.gpg`, `.pgp` or `.asc`; and when what is left
/// ends like a tar, without that too, as a folder.
pub fn plain_name(file_name: &str) -> Plain {
    const TARS: [&str; 8] = [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tar", ".tgz", ".txz", ".tbz2"];
    let name = if is_encrypted_name(file_name) {
        &file_name[..file_name.len() - 4]
    } else {
        file_name
    };
    let lower = name.to_lowercase();
    for ending in TARS {
        if lower.ends_with(ending) && lower.len() == name.len() && name.len() > ending.len() {
            return Plain::Folder(name[..name.len() - ending.len()].to_string());
        }
    }
    Plain::File(name.to_string())
}

/// GPG-21: what gpg is asked to decrypt: into `output`, or to its own
/// output when there is a tar to unpack. `--status-fd 2` puts what happened,
/// in words meant for programs, among its messages (FALLO-06).
pub fn decrypt_cmd(file: &Path, output: Option<&Path>, passphrase: bool) -> Cmd {
    let mut c = gpg(&["--batch", "--yes", "--status-fd", "2"]);
    if passphrase {
        c = c.args(FROM_STDIN);
    }
    if let Some(out) = output {
        c = c.arg("--output").arg(out);
    }
    c.arg("--decrypt").arg("--").arg(file)
}

/// What gpg found about who signed what it decrypted (GPG-24).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signature {
    None,
    /// The name on the key.
    Good(String),
    Bad,
    /// Signed with a key that is not in the keyring: it cannot be checked.
    UnknownKey,
}

/// What the status lines of a decryption say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub decrypted: bool,
    pub signature: Signature,
}

/// Reads the `[GNUPG:]` lines among gpg's messages.
pub fn parse_status(stderr: &str) -> Status {
    let mut status = Status {
        decrypted: false,
        signature: Signature::None,
    };
    for line in stderr.lines() {
        let Some(rest) = line.strip_prefix("[GNUPG:] ") else { continue };
        let (word, args) = rest.split_once(' ').unwrap_or((rest, ""));
        match word {
            "DECRYPTION_OKAY" => status.decrypted = true,
            "DECRYPTION_FAILED" => status.decrypted = false,
            // `GOODSIG <key id> <name on the key>`
            "GOODSIG" => status.signature = Signature::Good(args.split_once(' ').map_or("", |a| a.1).to_string()),
            "BADSIG" => status.signature = Signature::Bad,
            "ERRSIG" | "NO_PUBKEY" if status.signature == Signature::None => status.signature = Signature::UnknownKey,
            _ => {}
        }
    }
    status
}

/// gpg's own messages, without the lines meant for programs.
fn human(stderr: &str) -> String {
    stderr.lines().filter(|l| !l.starts_with("[GNUPG:]")).collect::<Vec<_>>().join("\n")
}

/// GPG-25: gpg's complaint in words for people, in this order of preference.
pub fn translate_error(stderr: &str, lang: Lang) -> String {
    let text = human(stderr);
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["Bad session key", "Bad passphrase", "bad passphrase"]) {
        tr(lang, "La contraseña no es correcta.").to_string()
    } else if has(&["No secret key"]) {
        tr(lang, "No tienes la clave privada con la que se cifró.").to_string()
    } else if has(&["Operation cancelled", "cancelled by user"]) {
        tr(lang, "Cancelado.").to_string()
    } else if has(&["no valid OpenPGP data"]) {
        tr(lang, "No es un archivo cifrado con GPG.").to_string()
    } else {
        let lines: Vec<&str> = text
            .lines()
            .map(|l| l.strip_prefix("gpg: ").unwrap_or(l).trim())
            .filter(|l| !l.is_empty())
            .collect();
        lines[lines.len().saturating_sub(3)..].join("\n")
    }
}

/// What «Descifrar aquí» made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decrypted {
    /// The file or the folder: what the view selects.
    pub path: PathBuf,
    pub signature: Signature,
}

/// GPG-24: the status bar after decrypting.
pub fn decrypted_text(done: &Decrypted, lang: Lang) -> String {
    let base = fill(tr(lang, "Descifrado en «%1»"), &[&archive::name_of(&done.path)]);
    let note = match &done.signature {
        Signature::None => return base,
        Signature::Good(who) => fill(tr(lang, "Firma válida de %1"), &[who]),
        Signature::Bad => tr(lang, "⚠ ¡La firma NO es válida: el archivo se ha modificado!").to_string(),
        Signature::UnknownKey => tr(lang, "Firmado con una clave que no tienes").to_string(),
    };
    format!("{base}  ·  {note}")
}

/// One key of the keyring (GPG-30).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub fingerprint: String,
    pub id: String,
    pub uid: String,
    /// There is a private key for it: it is yours.
    pub own: bool,
    /// Not revoked, expired or disabled, and able to encrypt.
    pub valid: bool,
    /// Its owner was checked (validity `f` or `u`).
    pub verified: bool,
}

/// GPG-30: the two questions, private keys first.
pub fn list_keys_cmds() -> [Cmd; 2] {
    [
        gpg(&["--batch", "--with-colons", "--list-secret-keys"]),
        gpg(&["--batch", "--with-colons", "--list-keys"]),
    ]
}

/// `\x3a` and the like, as gpg writes what would break its columns.
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'x'))
            .then(|| field.get(i + 2..i + 4).and_then(|h| u8::from_str_radix(h, 16).ok()))
            .flatten();
        match hex {
            Some(b) => {
                out.push(b);
                i += 4;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// GPG-30: reads the answers to [`list_keys_cmds`].
pub fn parse_keys(secret: &str, public: &str) -> Vec<Key> {
    let field = |line: &str, n: usize| line.split(':').nth(n - 1).unwrap_or_default().to_string();
    // Yours: the first fingerprint after each `sec`.
    let mut own = Vec::new();
    let mut waiting = false;
    for line in secret.lines() {
        match line.split(':').next() {
            Some("sec") => waiting = true,
            Some("fpr") if waiting => {
                own.push(field(line, 10));
                waiting = false;
            }
            _ => {}
        }
    }
    let mut keys: Vec<Key> = Vec::new();
    let (mut need_fpr, mut need_uid) = (false, false);
    for line in public.lines() {
        match line.split(':').next() {
            Some("pub") => {
                let validity = field(line, 2);
                let bad = validity.starts_with(['r', 'i', 'd', 'e', 'o']);
                keys.push(Key {
                    fingerprint: String::new(),
                    id: field(line, 5),
                    uid: String::new(),
                    own: false,
                    valid: !bad && field(line, 12).contains('E'),
                    verified: validity.starts_with(['f', 'u']),
                });
                (need_fpr, need_uid) = (true, true);
            }
            Some("fpr") if need_fpr => {
                if let Some(k) = keys.last_mut() {
                    k.fingerprint = field(line, 10);
                    k.own = own.contains(&k.fingerprint);
                }
                need_fpr = false;
            }
            Some("uid") if need_uid => {
                if let Some(k) = keys.last_mut() {
                    k.uid = unescape(&field(line, 10));
                }
                need_uid = false;
            }
            _ => {}
        }
    }
    keys
}

/// GPG-13: a row of the list of keys.
pub fn key_label(key: &Key, lang: Lang) -> String {
    let short = &key.id[key.id.len().saturating_sub(8)..];
    let note = if key.own {
        format!("  · {}", tr(lang, "tú"))
    } else if !key.verified {
        format!("  · {}", tr(lang, "sin verificar"))
    } else {
        String::new()
    };
    format!("{}  ({short}){note}", key.uid)
}

/// GPG-13: the keys that start ticked: yours, when they can be used.
pub fn ticked_at_start(key: &Key) -> bool {
    key.own && key.valid
}

/// GPG-13: what the list says when it is empty.
pub fn no_keys_text(lang: Lang) -> &'static str {
    tr(lang, "Aún no hay claves: crea la tuya o importa la de quien vaya a abrirlo.")
}

/// GPG-31: what gpg is asked to make a pair of keys, good for three years.
/// The password comes down its input, like the others.
pub fn generate_key_cmd(name: &str, email: &str) -> Cmd {
    let who = if email.trim().is_empty() {
        name.trim().to_string()
    } else {
        format!("{} <{}>", name.trim(), email.trim())
    };
    gpg(&["--batch"])
        .args(FROM_STDIN)
        .arg("--quick-generate-key")
        .arg(who)
        .args(["default", "default", "3y"])
}

/// GPG-31: the form of «Crear mi par de claves»: a name, and the password twice.
pub fn check_new_key_form(name: &str, password: &str, repeat: &str) -> bool {
    !name.trim().is_empty() && !password.is_empty() && password == repeat
}

/// GPG-32: what gpg is asked to take somebody's public key in.
pub fn import_cmd(file: &Path) -> Cmd {
    gpg(&["--batch", "--import", "--"]).arg(file)
}

/// GPG-32: how many keys gpg says it took in: the number after `imported: `.
pub fn imported_count(stderr: &str) -> Option<u32> {
    let after = stderr.split("imported: ").nth(1)?;
    after.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

fn run_error(e: RunError, lang: Lang) -> String {
    match e {
        RunError::Missing(p) => fill(tr(lang, "Falta el programa «%1»."), &[&p]),
        RunError::Io(e) => e,
    }
}

/// A password as gpg reads it: one line.
fn line_of(password: &str) -> Vec<u8> {
    let mut line = password.lines().next().unwrap_or_default().as_bytes().to_vec();
    line.push(b'\n');
    line
}

impl Gpg {
    fn prepared(&self, mut cmd: Cmd) -> Cmd {
        cmd.program = self.program.clone();
        if let Some(home) = &self.home {
            cmd = cmd.env("GNUPGHOME", &home.to_string_lossy());
        }
        cmd
    }

    /// GPG-20: does `file` open with a password (and not with a key)? Off
    /// the window's thread: it may take up to ten seconds.
    pub fn needs_passphrase(&self, file: &Path) -> bool {
        proc::run(&self.prepared(needs_passphrase_cmd(file)), None, Some(QUERY_TIMEOUT), None)
            .is_ok_and(|out| needs_passphrase_from(&(out.stdout_text() + &out.stderr_text())))
    }

    /// GPG-30: the keys there are. Off the window's thread.
    pub fn keys(&self) -> Vec<Key> {
        let ask = |cmd: Cmd| {
            proc::run(&self.prepared(cmd), None, Some(QUERY_TIMEOUT), None)
                .map(|o| o.stdout_text())
                .unwrap_or_default()
        };
        let [secret, public] = list_keys_cmds();
        parse_keys(&ask(secret), &ask(public))
    }

    /// GPG-31: makes a pair of keys. The text for the status bar either way.
    pub fn generate_key(&self, name: &str, email: &str, password: &str, lang: Lang) -> Result<String, String> {
        let failed = |why: String| fill(tr(lang, "No se pudo crear la clave: %1"), &[&why]);
        let out = proc::run(&self.prepared(generate_key_cmd(name, email)), Some(line_of(password)), None, None).map_err(|e| failed(run_error(e, lang)))?;
        if out.ok() {
            Ok(fill(tr(lang, "Creado el par de claves de %1"), &[name.trim()]))
        } else {
            Err(failed(translate_error(&out.stderr_text(), lang)))
        }
    }

    /// GPG-32: takes a public key in. The text for the status bar either way.
    pub fn import_key(&self, file: &Path, lang: Lang) -> Result<String, String> {
        let failed = |why: String| fill(tr(lang, "No se pudo importar: %1"), &[&why]);
        let out = proc::run(&self.prepared(import_cmd(file)), None, Some(Duration::from_secs(60)), None).map_err(|e| failed(run_error(e, lang)))?;
        if out.ok() {
            Ok(fill(
                tr(lang, "Claves importadas: %1"),
                &[&imported_count(&out.stderr_text()).unwrap_or(0).to_string()],
            ))
        } else {
            Err(failed(translate_error(&out.stderr_text(), lang)))
        }
    }

    /// GPG-10, GPG-11: encrypts `sources` into `folder` under `name`, or a
    /// name like it that nothing has (GPG-14). One plain file goes as it is;
    /// a folder or several items are packed as a tar straight into gpg.
    /// Meant for a thread of its own; stopping it through `control` leaves
    /// nothing behind. The error is the whole line for the status bar.
    pub fn encrypt(&self, sources: &[PathBuf], folder: &Path, name: &str, protect: &Protect, lang: Lang, control: &Control) -> Result<PathBuf, String> {
        let failed = |why: String| fill(tr(lang, "No se pudo cifrar: %1"), &[&why]);
        if control.cancelled() {
            return Err(failed(tr(lang, "Cancelado.").to_string()));
        }
        let output = folder.join(unique_name(folder, name, lang));
        let single = match sources {
            [one] if fs::symlink_metadata(one).is_ok_and(|m| m.is_file()) => Some(one.as_path()),
            _ => None,
        };
        // What goes down gpg's input: the password first, then the data.
        let mut first = Vec::new();
        if let Protect::Password(p) = protect {
            first = line_of(p);
        }
        let mut items = Vec::new();
        if single.is_none() {
            let common = archive::common_folder(sources);
            for s in sources {
                let inside: Vec<String> = s
                    .strip_prefix(&common)
                    .unwrap_or(s)
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                archive::gather(s, inside.join("/"), &mut items, control).map_err(|e| failed(format!("«{}»: {e}", archive::name_of(s))))?;
            }
        }
        let cmd = self.prepared(encrypt_cmd(&output, protect, single));
        let feed = !first.is_empty() || single.is_none();
        let mut child = cmd
            .spawn(if feed { Stdio::piped() } else { Stdio::null() }, Stdio::null(), Stdio::piped())
            .map_err(|e| failed(run_error(e, lang)))?;
        let (stdin, stderr) = (child.stdin.take(), child.stderr.take());
        let (code, packed, said) = std::thread::scope(|scope| {
            let feeder = scope.spawn(move || -> std::io::Result<()> {
                let Some(mut pipe) = stdin else { return Ok(()) };
                pipe.write_all(&first)?;
                if single.is_none() {
                    archive::pack_tar(&mut pipe, &items, control)?;
                }
                Ok(())
            });
            let listener = scope.spawn(move || {
                let mut text = Vec::new();
                if let Some(mut s) = stderr {
                    let _ = s.read_to_end(&mut text);
                }
                String::from_utf8_lossy(&text).into_owned()
            });
            let (code, _, _) = proc::wait(&mut child, None, Some(control));
            (
                code,
                feeder.join().unwrap_or_else(|_| Err(std::io::Error::other("tar"))),
                listener.join().unwrap_or_default(),
            )
        });
        if code == Some(0) && packed.is_ok() && !control.cancelled() {
            return Ok(output);
        }
        // GPG-11: half a file is not left behind.
        let _ = fs::remove_file(&output);
        Err(failed(if control.cancelled() {
            tr(lang, "Cancelado.").to_string()
        } else {
            match (code, packed) {
                // gpg went well: what failed was reading what to pack.
                (Some(0), Err(e)) => e.to_string(),
                _ => translate_error(&said, lang),
            }
        }))
    }

    /// GPG-21 to 25: decrypts `file` beside itself, into a file or — when
    /// there is a tar inside — a folder, under a name nothing has. With
    /// `password` for a file locked with one; otherwise the agent asks for
    /// what it needs. Meant for a thread of its own. The error is the whole
    /// line for the status bar, and nothing made is left.
    pub fn decrypt(&self, file: &Path, password: Option<&str>, lang: Lang, control: &Control) -> Result<Decrypted, String> {
        let failed = |why: String| fill(tr(lang, "No se pudo descifrar: %1"), &[&why]);
        let folder = file.parent().unwrap_or(Path::new("."));
        let plain = plain_name(&archive::name_of(file));
        let (wanted, is_folder) = match &plain {
            Plain::File(n) => (n.clone(), false),
            Plain::Folder(n) => (n.clone(), true),
        };
        let path = folder.join(unique_name(folder, &wanted, lang));
        let remove = |path: &Path| {
            let _ = if is_folder { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        };
        if is_folder {
            fs::create_dir(&path).map_err(|e| failed(e.to_string()))?;
        }
        let cmd = self.prepared(decrypt_cmd(file, (!is_folder).then_some(path.as_path()), password.is_some()));
        let stdin = if password.is_some() { Stdio::piped() } else { Stdio::null() };
        let stdout = if is_folder { Stdio::piped() } else { Stdio::null() };
        let mut child = match cmd.spawn(stdin, stdout, Stdio::piped()) {
            Ok(child) => child,
            Err(e) => {
                remove(&path);
                return Err(failed(run_error(e, lang)));
            }
        };
        if let (Some(mut pipe), Some(p)) = (child.stdin.take(), password) {
            // A line fits in the pipe: no thread is needed to hand it over.
            let _ = pipe.write_all(&line_of(p));
        }
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let (unpacked, said) = std::thread::scope(|scope| {
            let listener = scope.spawn(move || {
                let mut text = Vec::new();
                if let Some(mut s) = stderr {
                    let _ = s.read_to_end(&mut text);
                }
                String::from_utf8_lossy(&text).into_owned()
            });
            let unpacked = match stdout {
                Some(data) if is_folder => archive::unpack_stream(data, &path, lang, control),
                _ => Vec::new(),
            };
            proc::wait(&mut child, None, Some(control));
            (unpacked, listener.join().unwrap_or_default())
        });
        let status = parse_status(&said);
        if control.cancelled() {
            remove(&path);
            return Err(failed(tr(lang, "Cancelado.").to_string()));
        }
        if !status.decrypted {
            remove(&path);
            return Err(failed(translate_error(&said, lang)));
        }
        if !unpacked.is_empty() {
            // GPG-23: gpg went well and the tar inside did not.
            remove(&path);
            return Err(failed(proc::last_lines(&unpacked.join("\n"), 3)));
        }
        if is_folder {
            // GPG-22: no `fotos/fotos`.
            let _ = archive::unnest(&path, &wanted);
        }
        Ok(Decrypted {
            path,
            signature: status.signature,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-gpg-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn gpg_01_02_what_counts_as_encrypted() {
        for yes in ["a.gpg", "a.txt.GPG", "carta.pgp", "clave.Asc", "fotos.tar.gpg"] {
            assert!(is_encrypted_name(yes), "{yes}");
        }
        for no in ["a.txt", "gpg", ".gpg", "a.gpg.txt", "a.gpgx"] {
            assert!(!is_encrypted_name(no), "{no}");
        }
        // GPG-01: every call is in English, whatever the user's language.
        for cmd in [
            needs_passphrase_cmd(Path::new("a")),
            import_cmd(Path::new("a")),
            generate_key_cmd("A", ""),
            decrypt_cmd(Path::new("a"), None, false),
        ]
        .iter()
        .chain(&list_keys_cmds())
        {
            assert_eq!(cmd.program, "gpg");
            assert_eq!(cmd.env, [("LC_ALL".to_string(), "C".to_string())]);
        }
        // …and the rest of the environment, `GNUPGHOME` with it, is inherited:
        // nothing is taken out.
        assert!(encrypt_cmd(Path::new("o"), &Protect::Password("x".into()), None).env_remove.is_empty());
    }

    /// GPG-03: the password is in no argument, no variable and no debug text.
    #[test]
    fn gpg_03_the_password_is_never_an_argument() {
        let secret = "s3cr3to con espacios";
        let protect = Protect::Password(secret.to_string());
        let cmds = [
            encrypt_cmd(Path::new("/d/a.txt.gpg"), &protect, Some(Path::new("/d/a.txt"))),
            encrypt_cmd(Path::new("/d/a.tar.gpg"), &protect, None),
            decrypt_cmd(Path::new("/d/a.txt.gpg"), Some(Path::new("/d/a.txt")), true),
            generate_key_cmd("Ana", "ana@example.org"),
        ];
        for c in &cmds {
            let all = format!("{c:?}");
            assert!(!all.contains(secret) && !all.contains("s3cr3to"), "{all}");
            // It is read from the input instead.
            let argv = c.argv();
            let at = argv.iter().position(|a| a == "--passphrase-fd").expect("reads it from a descriptor");
            assert_eq!(
                (argv[at + 1].as_str(), &argv[at - 2..at]),
                ("0", &["--pinentry-mode".to_string(), "loopback".to_string()][..])
            );
        }
        assert_eq!(format!("{protect:?}"), "Password(…)");
        // One line, however it was typed.
        assert_eq!(line_of("abc"), b"abc\n");
        assert_eq!(line_of("abc\ndef"), b"abc\n");
        assert_eq!(line_of(""), b"\n");
    }

    #[test]
    fn gpg_10_what_gpg_is_asked_to_encrypt() {
        let by_password = encrypt_cmd(Path::new("/d/a.txt.gpg"), &Protect::Password("x".into()), Some(Path::new("/d/-a.txt")));
        assert_eq!(
            by_password.argv(),
            [
                "--batch",
                "--yes",
                "--output",
                "/d/a.txt.gpg",
                "--pinentry-mode",
                "loopback",
                "--passphrase-fd",
                "0",
                "--symmetric",
                "--cipher-algo",
                "AES256",
                "--",
                "/d/-a.txt"
            ]
        );
        let keys = Protect::Keys {
            recipients: vec!["AAAA".into(), "BBBB".into()],
            sign_with: Some("CCCC".into()),
        };
        // Several items: no file, the tar comes down the input.
        assert_eq!(
            encrypt_cmd(Path::new("o.tar.gpg"), &keys, None).argv(),
            [
                "--batch",
                "--yes",
                "--output",
                "o.tar.gpg",
                "--trust-model",
                "always",
                "--encrypt",
                "--recipient",
                "AAAA",
                "--recipient",
                "BBBB",
                "--sign",
                "--local-user",
                "CCCC"
            ]
        );
        let unsigned = Protect::Keys {
            recipients: vec!["AAAA".into()],
            sign_with: None,
        };
        assert!(!encrypt_cmd(Path::new("o"), &unsigned, None).argv().contains(&"--sign".to_string()));
        // The names proposed.
        assert_eq!(encrypted_name(&[("carta.txt".into(), false)], Lang::Es), "carta.txt.gpg");
        assert_eq!(encrypted_name(&[("fotos".into(), true)], Lang::Es), "fotos.tar.gpg");
        assert_eq!(encrypted_name(&[("a".into(), false), ("b".into(), true)], Lang::Es), "archivo.tar.gpg");
        assert_eq!(encrypted_name(&[("a".into(), false), ("b".into(), true)], Lang::En), "archive.tar.gpg");
    }

    #[test]
    fn gpg_11_12_14_the_dialog() {
        assert_eq!(encrypt_heading(&["a.txt".into()], Lang::Es), "Cifrar «a.txt»");
        assert_eq!(encrypt_heading(&["a".into(), "b".into(), "c".into()], Lang::Es), "Cifrar 3 elementos");
        assert_eq!(check_encrypt_form("a.gpg", Some(("x", "x")), 0), Ok(()));
        assert_eq!(check_encrypt_form("  ", Some(("x", "x")), 0), Err(FormError::Name));
        assert_eq!(check_encrypt_form("a/b.gpg", Some(("x", "x")), 0), Err(FormError::Name));
        assert_eq!(check_encrypt_form("a.gpg", Some(("", "")), 0), Err(FormError::Passwords));
        assert_eq!(check_encrypt_form("a.gpg", Some(("x", "y")), 0), Err(FormError::Passwords));
        assert_eq!(check_encrypt_form("a.gpg", None, 0), Err(FormError::Nobody));
        assert_eq!(check_encrypt_form("a.gpg", None, 2), Ok(()));
        assert_eq!(FormError::Passwords.text(Lang::Es), "Las contraseñas no coinciden o están vacías.");
        assert_eq!(FormError::Nobody.text(Lang::Es), "Marca al menos una persona.");
        assert_eq!(FormError::Name.text(Lang::Es), "");
        assert_eq!(encrypted_text(Path::new("/d/a.txt.gpg"), Lang::Es), "Cifrado en «a.txt.gpg»");
    }

    #[test]
    fn gpg_20_21_what_gpg_is_asked_to_decrypt() {
        assert_eq!(
            needs_passphrase_cmd(Path::new("/d/a.gpg")).argv(),
            ["--batch", "--pinentry-mode", "cancel", "--list-packets", "--", "/d/a.gpg"]
        );
        assert!(needs_passphrase_from(":symkey enc packet: version 4, cipher 9\n:encrypted data packet:"));
        assert!(!needs_passphrase_from(":pubkey enc packet: version 3\n:symkey enc packet: version 4"));
        assert!(!needs_passphrase_from(":pubkey enc packet: version 3"));
        assert!(!needs_passphrase_from("gpg: no valid OpenPGP data found."));
        assert_eq!(passphrase_question("a.gpg", Lang::Es), "Contraseña de «a.gpg»:");

        assert_eq!(
            decrypt_cmd(Path::new("/d/a.txt.gpg"), Some(Path::new("/d/a.txt")), true).argv(),
            [
                "--batch",
                "--yes",
                "--status-fd",
                "2",
                "--pinentry-mode",
                "loopback",
                "--passphrase-fd",
                "0",
                "--output",
                "/d/a.txt",
                "--decrypt",
                "--",
                "/d/a.txt.gpg"
            ]
        );
        // With a key the agent asks: nothing about passwords. A tar goes to gpg's output.
        assert_eq!(
            decrypt_cmd(Path::new("f.tar.gpg"), None, false).argv(),
            ["--batch", "--yes", "--status-fd", "2", "--decrypt", "--", "f.tar.gpg"]
        );

        assert_eq!(plain_name("carta.txt.gpg"), Plain::File("carta.txt".into()));
        assert_eq!(plain_name("carta.PGP"), Plain::File("carta".into()));
        assert_eq!(plain_name("fotos.tar.gpg"), Plain::Folder("fotos".into()));
        assert_eq!(plain_name("fotos.tar.gz.asc"), Plain::Folder("fotos".into()));
        for ending in [".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.zst", ".tar.bz2", ".tbz2"] {
            assert_eq!(plain_name(&format!("x{ending}.gpg")), Plain::Folder("x".into()), "{ending}");
        }
        assert_eq!(plain_name("Fotos.TAR.gpg"), Plain::Folder("Fotos".into()));
        assert_eq!(plain_name(".tar.gpg"), Plain::File(".tar".into()));
    }

    /// GPG-24 and FALLO-06: a signature that cannot be checked is a note,
    /// not a failure.
    #[test]
    fn gpg_24_fallo_06_signatures() {
        let good = "[GNUPG:] DECRYPTION_OKAY\n[GNUPG:] GOODSIG 1122334455667788 Ana López <ana@example.org>\ngpg: Good signature\n";
        assert_eq!(
            parse_status(good),
            Status {
                decrypted: true,
                signature: Signature::Good("Ana López <ana@example.org>".into())
            }
        );
        // What gpg says, and exits with 2, when the signer's key is missing.
        let unknown = "gpg: encrypted with 1 passphrase\n[GNUPG:] DECRYPTION_OKAY\n[GNUPG:] ERRSIG 1122334455667788 1 10 00 1700000000 9 -\n[GNUPG:] NO_PUBKEY 1122334455667788\ngpg: Can't check signature: No public key\n";
        assert_eq!(
            parse_status(unknown),
            Status {
                decrypted: true,
                signature: Signature::UnknownKey
            }
        );
        let bad = "[GNUPG:] DECRYPTION_OKAY\n[GNUPG:] BADSIG 1122334455667788 Ana\n";
        assert_eq!(parse_status(bad).signature, Signature::Bad);
        assert!(!parse_status("gpg: decryption failed: Bad session key\n[GNUPG:] DECRYPTION_FAILED\n").decrypted);
        assert!(!parse_status("").decrypted);

        let done = |signature| Decrypted {
            path: PathBuf::from("/d/carta.txt"),
            signature,
        };
        assert_eq!(decrypted_text(&done(Signature::None), Lang::Es), "Descifrado en «carta.txt»");
        assert_eq!(
            decrypted_text(&done(Signature::Good("Ana".into())), Lang::Es),
            "Descifrado en «carta.txt»  ·  Firma válida de Ana"
        );
        assert_eq!(
            decrypted_text(&done(Signature::Bad), Lang::Es),
            "Descifrado en «carta.txt»  ·  ⚠ ¡La firma NO es válida: el archivo se ha modificado!"
        );
        assert_eq!(
            decrypted_text(&done(Signature::UnknownKey), Lang::Es),
            "Descifrado en «carta.txt»  ·  Firmado con una clave que no tienes"
        );
    }

    #[test]
    fn gpg_25_errors_in_words() {
        let t = |s: &str| translate_error(s, Lang::Es);
        assert_eq!(t("gpg: decryption failed: Bad session key\n"), "La contraseña no es correcta.");
        assert_eq!(
            t("gpg: public key decryption failed: Bad passphrase\ngpg: decryption failed: No secret key\n"),
            "La contraseña no es correcta."
        );
        assert_eq!(t("gpg: decryption failed: No secret key"), "No tienes la clave privada con la que se cifró.");
        assert_eq!(t("gpg: public key decryption failed: Operation cancelled"), "Cancelado.");
        assert_eq!(t("gpg: cancelled by user"), "Cancelado.");
        assert_eq!(t("gpg: no valid OpenPGP data found.\n"), "No es un archivo cifrado con GPG.");
        // Anything else: its last three lines, without `gpg: ` nor the lines for programs.
        assert_eq!(t("gpg: uno\n\ngpg: dos\n[GNUPG:] FAILURE x 1\ngpg: tres\ngpg: cuatro\n"), "dos\ntres\ncuatro");
        assert_eq!(t(""), "");
    }

    #[test]
    fn gpg_13_30_keys() {
        let secret = "sec:u:255:22:AAAAAAAA11111111:1700000000:::u:::scESC:::+::ed25519:::0:\n\
                      fpr:::::::::0000000000000000000000000000AAAAAAAA11111111:\n\
                      grp:::::::::ABCDEF:\n\
                      uid:u::::1700000000::X::Yo <yo@example.org>::::::::::0:\n\
                      ssb:u:255:18:CCCCCCCC33333333:1700000000::::::e:::+::cv25519::\n\
                      fpr:::::::::0000000000000000000000000000CCCCCCCC33333333:\n";
        let public = "tru::1:1700000000:0:3:1:5\n\
                      pub:u:255:22:AAAAAAAA11111111:1700000000:::u:::scESC::::::23::0:\n\
                      fpr:::::::::0000000000000000000000000000AAAAAAAA11111111:\n\
                      uid:u::::1700000000::X::Yo <yo@example.org>::::::::::0:\n\
                      uid:u::::1700000000::Y::Otro nombre::::::::::0:\n\
                      sub:u:255:18:CCCCCCCC33333333:1700000000::::::e::::::23:\n\
                      fpr:::::::::0000000000000000000000000000CCCCCCCC33333333:\n\
                      pub:-:4096:1:BBBBBBBB22222222:1600000000:::-:::scESC::::::23::0:\n\
                      fpr:::::::::0000000000000000000000000000BBBBBBBB22222222:\n\
                      uid:-::::1600000000::Z::Ana\\x3a la de contabilidad <ana@example.org>::::::::::0:\n\
                      pub:e:2048:1:DDDDDDDD44444444:1500000000:1600000000::-:::sc::::::23::0:\n\
                      fpr:::::::::0000000000000000000000000000DDDDDDDD44444444:\n\
                      uid:e::::1500000000::W::Caducada::::::::::0:\n\
                      pub:f:2048:1:EEEEEEEE55555555:1500000000:::-:::scSC::::::23::0:\n\
                      fpr:::::::::0000000000000000000000000000EEEEEEEE55555555:\n\
                      uid:f::::1500000000::V::Solo firma::::::::::0:\n\
                      pub::255:22:FFFFFFFF66666666:1700000000:::-:::scESC::::::23::0:\n\
                      fpr:::::::::0000000000000000000000000000FFFFFFFF66666666:\n\
                      uid:::::1700000000::U::Sin validez::::::::::0:\n";
        let keys = parse_keys(secret, public);
        let brief: Vec<(&str, bool, bool, bool)> = keys.iter().map(|k| (k.uid.as_str(), k.own, k.valid, k.verified)).collect();
        assert_eq!(
            brief,
            [
                ("Yo <yo@example.org>", true, true, true),
                ("Ana: la de contabilidad <ana@example.org>", false, true, false),
                ("Caducada", false, false, false),
                // It cannot encrypt: `E` in capitals is missing.
                ("Solo firma", false, false, true),
                // Doubt 8 of part D: no validity given is not «not valid».
                ("Sin validez", false, true, false),
            ]
        );
        assert_eq!(keys[0].fingerprint, "0000000000000000000000000000AAAAAAAA11111111");
        assert_eq!(keys[1].id, "BBBBBBBB22222222");
        assert_eq!(key_label(&keys[0], Lang::Es), "Yo <yo@example.org>  (11111111)  · tú");
        assert_eq!(
            key_label(&keys[1], Lang::Es),
            "Ana: la de contabilidad <ana@example.org>  (22222222)  · sin verificar"
        );
        assert_eq!(key_label(&keys[3], Lang::Es), "Solo firma  (55555555)");
        assert_eq!(keys.iter().map(ticked_at_start).collect::<Vec<_>>(), [true, false, false, false, false]);
        assert!(parse_keys("", "").is_empty());
        assert_eq!(no_keys_text(Lang::Es), "Aún no hay claves: crea la tuya o importa la de quien vaya a abrirlo.");
        let [s, p] = list_keys_cmds();
        assert_eq!(s.argv(), ["--batch", "--with-colons", "--list-secret-keys"]);
        assert_eq!(p.argv(), ["--batch", "--with-colons", "--list-keys"]);
        assert_eq!(QUERY_TIMEOUT, Duration::from_secs(10));
    }

    #[test]
    fn gpg_31_32_making_and_importing_keys() {
        assert_eq!(
            generate_key_cmd(" Ana López ", "ana@example.org").argv(),
            [
                "--batch",
                "--pinentry-mode",
                "loopback",
                "--passphrase-fd",
                "0",
                "--quick-generate-key",
                "Ana López <ana@example.org>",
                "default",
                "default",
                "3y"
            ]
        );
        assert_eq!(generate_key_cmd("Ana", "  ").argv()[6], "Ana");
        assert!(check_new_key_form("Ana", "x", "x"));
        assert!(!check_new_key_form(" ", "x", "x") && !check_new_key_form("Ana", "", "") && !check_new_key_form("Ana", "x", "y"));
        assert_eq!(import_cmd(Path::new("-clave.asc")).argv(), ["--batch", "--import", "--", "-clave.asc"]);
        assert_eq!(
            imported_count("gpg: key 1122: public key imported\ngpg: Total number processed: 2\ngpg:               imported: 2\n"),
            Some(2)
        );
        assert_eq!(imported_count("gpg: Total number processed: 1\ngpg:              unchanged: 1\n"), None);
        assert_eq!(KEY_FILE_PATTERNS, ["*.asc", "*.gpg", "*.pgp", "*.key"]);
    }

    /// GPG-01: with no gpg, each job says so and leaves nothing.
    #[test]
    fn gpg_01_without_the_program() {
        let d = temp("missing");
        fs::write(d.join("a.txt"), b"hola").unwrap();
        fs::write(d.join("b.txt.gpg"), b"x").unwrap();
        fs::write(d.join("c.tar.gpg"), b"x").unwrap();
        let none = Gpg {
            program: "luna-rs-no-such-gpg".into(),
            home: None,
        };
        let control = Control::default();
        let e = none.encrypt(&[d.join("a.txt")], &d, "a.txt.gpg", &Protect::Password("x".into()), Lang::Es, &control);
        assert_eq!(e, Err("No se pudo cifrar: Falta el programa «luna-rs-no-such-gpg».".into()));
        assert_eq!(
            none.decrypt(&d.join("b.txt.gpg"), Some("x"), Lang::Es, &control),
            Err("No se pudo descifrar: Falta el programa «luna-rs-no-such-gpg».".into())
        );
        assert!(none.decrypt(&d.join("c.tar.gpg"), None, Lang::Es, &control).is_err());
        assert!(!none.needs_passphrase(&d.join("b.txt.gpg")) && none.keys().is_empty());
        assert!(none
            .import_key(&d.join("a.txt"), Lang::Es)
            .unwrap_err()
            .starts_with("No se pudo importar: Falta"));
        assert!(none
            .generate_key("A", "", "x", Lang::Es)
            .unwrap_err()
            .starts_with("No se pudo crear la clave: Falta"));
        let left: Vec<_> = fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left.len(), 3, "{left:?}");
        fs::remove_dir_all(&d).unwrap();
    }

    /// The whole of it against a real gpg, in a keyring of its own that is
    /// thrown away (HOOK-10). Ignored because gpg may not be installed:
    /// `cargo test -p luna-core -- --ignored gpg_real`.
    #[test]
    #[ignore = "needs gpg; uses a throwaway GNUPGHOME"]
    fn gpg_real_round_trips() {
        // A short path: gpg's agent listens on a socket below it.
        let d = std::env::temp_dir().join(format!("lrg{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("home")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(d.join("home"), fs::Permissions::from_mode(0o700)).unwrap();
        }
        let gpg = Gpg {
            program: "gpg".into(),
            home: Some(d.join("home")),
        };
        let control = Control::default();
        let work = d.join("work");
        fs::create_dir_all(work.join("fotos/roma")).unwrap();
        fs::write(work.join("carta.txt"), "querida Ana\n".repeat(5000)).unwrap();
        fs::write(work.join("fotos/a.jpg"), vec![3u8; 200_000]).unwrap();
        fs::write(work.join("fotos/roma/b.jpg"), b"bbb").unwrap();
        let secret = "correcta caballo batería";

        // GPG-10, GPG-03: one file, by password.
        let out = gpg
            .encrypt(
                &[work.join("carta.txt")],
                &work,
                "carta.txt.gpg",
                &Protect::Password(secret.into()),
                Lang::Es,
                &control,
            )
            .unwrap();
        assert_eq!(out, work.join("carta.txt.gpg"));
        let cipher = fs::read(&out).unwrap();
        assert!(!cipher.is_empty() && !cipher.windows(11).any(|w| w == b"querida Ana"));
        // GPG-20.
        assert!(gpg.needs_passphrase(&out));
        // GPG-14: never over what is there.
        let again = gpg
            .encrypt(
                &[work.join("carta.txt")],
                &work,
                "carta.txt.gpg",
                &Protect::Password(secret.into()),
                Lang::Es,
                &control,
            )
            .unwrap();
        assert_eq!(again, work.join("carta (copia).txt.gpg"));
        // GPG-21: back, beside the original, under a free name.
        let back = gpg.decrypt(&out, Some(secret), Lang::Es, &control).unwrap();
        assert_eq!((back.path.clone(), back.signature.clone()), (work.join("carta (copia).txt"), Signature::None));
        assert_eq!(fs::read(&back.path).unwrap(), fs::read(work.join("carta.txt")).unwrap());
        // GPG-23, GPG-25: the wrong password, and nothing is left.
        let before = fs::read_dir(&work).unwrap().count();
        assert_eq!(
            gpg.decrypt(&out, Some("otra"), Lang::Es, &control),
            Err("No se pudo descifrar: La contraseña no es correcta.".into())
        );
        assert_eq!(fs::read_dir(&work).unwrap().count(), before);
        fs::write(work.join("falso.gpg"), b"esto no es nada").unwrap();
        assert_eq!(
            gpg.decrypt(&work.join("falso.gpg"), Some("x"), Lang::Es, &control),
            Err("No se pudo descifrar: No es un archivo cifrado con GPG.".into())
        );
        assert!(!work.join("falso").exists());

        // GPG-10: a folder goes as a tar, straight into gpg: no `.tar` on disk at any time.
        let tar = gpg
            .encrypt(
                &[work.join("fotos")],
                &work,
                "fotos.tar.gpg",
                &Protect::Password(secret.into()),
                Lang::Es,
                &control,
            )
            .unwrap();
        assert!(!work.join("fotos.tar").exists());
        // GPG-21, GPG-22: a folder of its own, without `fotos/fotos`.
        let folder = gpg.decrypt(&tar, Some(secret), Lang::Es, &control).unwrap();
        assert_eq!(folder.path, work.join("fotos (copia)"));
        assert_eq!(fs::read(folder.path.join("a.jpg")).unwrap(), vec![3u8; 200_000]);
        assert_eq!(fs::read(folder.path.join("roma/b.jpg")).unwrap(), b"bbb");
        assert_eq!(
            gpg.decrypt(&tar, Some("otra"), Lang::Es, &control),
            Err("No se pudo descifrar: La contraseña no es correcta.".into())
        );
        assert!(!work.join("fotos (copia 2)").exists());
        // Several items: the tar holds each by its name.
        let two = gpg
            .encrypt(
                &[work.join("carta.txt"), work.join("fotos")],
                &work,
                "archivo.tar.gpg",
                &Protect::Password(secret.into()),
                Lang::Es,
                &control,
            )
            .unwrap();
        let both = gpg.decrypt(&two, Some(secret), Lang::Es, &control).unwrap();
        assert!(both.path.join("carta.txt").is_file() && both.path.join("fotos/roma/b.jpg").is_file());

        // GPG-31, GPG-30: a pair of keys (with no password, so that nothing
        // has to ask for one here), and it is listed as yours.
        assert!(gpg.keys().is_empty());
        assert_eq!(
            gpg.generate_key("Prueba de Luna", "luna@example.org", "", Lang::Es),
            Ok("Creado el par de claves de Prueba de Luna".into())
        );
        let keys = gpg.keys();
        assert_eq!(keys.len(), 1);
        assert!(
            keys[0].own && keys[0].valid && keys[0].verified && keys[0].uid == "Prueba de Luna <luna@example.org>",
            "{keys:?}"
        );
        // GPG-10: for a key, signed.
        let protect = Protect::Keys {
            recipients: vec![keys[0].fingerprint.clone()],
            sign_with: Some(keys[0].fingerprint.clone()),
        };
        let signed = gpg
            .encrypt(&[work.join("carta.txt")], &work, "firmada.txt.gpg", &protect, Lang::Es, &control)
            .unwrap();
        assert!(!gpg.needs_passphrase(&signed));
        let opened = gpg.decrypt(&signed, None, Lang::Es, &control).unwrap();
        assert_eq!(opened.signature, Signature::Good("Prueba de Luna <luna@example.org>".into()));
        assert_eq!(
            decrypted_text(&opened, Lang::Es),
            "Descifrado en «firmada.txt»  ·  Firma válida de Prueba de Luna <luna@example.org>"
        );
        let signed_tar = gpg
            .encrypt(&[work.join("fotos")], &work, "firmadas.tar.gpg", &protect, Lang::Es, &control)
            .unwrap();
        // GPG-22: the folder inside is called otherwise, so it stays inside.
        let opened_tar = gpg.decrypt(&signed_tar, None, Lang::Es, &control).unwrap();
        assert_eq!(opened_tar.path, work.join("firmadas"));
        assert!(opened_tar.path.join("fotos/roma/b.jpg").is_file());

        // GPG-32: the public key, out and into another keyring.
        let exported = proc::run(&gpg.prepared(super::gpg(&["--batch", "--armor", "--export"])), None, None, None).unwrap();
        fs::write(d.join("clave.asc"), &exported.stdout).unwrap();
        fs::create_dir_all(d.join("home2")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(d.join("home2"), fs::Permissions::from_mode(0o700)).unwrap();
        }
        let other = Gpg {
            program: "gpg".into(),
            home: Some(d.join("home2")),
        };
        assert_eq!(other.import_key(&d.join("clave.asc"), Lang::Es), Ok("Claves importadas: 1".into()));
        let theirs = other.keys();
        assert!(theirs.len() == 1 && !theirs[0].own && theirs[0].valid && !theirs[0].verified, "{theirs:?}");
        assert!(key_label(&theirs[0], Lang::Es).ends_with("  · sin verificar"));
        // FALLO-06: in that keyring the file opens with the password, and
        // its signer is unknown: decrypted, with the note, not thrown away.
        let mixed = Cmd::new("gpg")
            .env("LC_ALL", "C")
            .args(["--batch", "--yes", "--pinentry-mode", "loopback", "--passphrase-fd", "0"]);
        let mixed = gpg.prepared(
            mixed
                .args(["--symmetric", "--sign", "--output"])
                .arg(work.join("mixta.txt.gpg"))
                .arg("--")
                .arg(work.join("carta.txt")),
        );
        assert!(proc::run(&mixed, Some(line_of(secret)), None, None).unwrap().ok());
        fs::create_dir_all(d.join("work2")).unwrap();
        fs::copy(work.join("mixta.txt.gpg"), d.join("work2/mixta.txt.gpg")).unwrap();
        // The second keyring has the public key: forget it there first.
        let third = Gpg {
            program: "gpg".into(),
            home: Some(d.join("home3")),
        };
        fs::create_dir_all(d.join("home3")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(d.join("home3"), fs::Permissions::from_mode(0o700)).unwrap();
        }
        let unknown = third.decrypt(&d.join("work2/mixta.txt.gpg"), Some(secret), Lang::Es, &control).unwrap();
        assert_eq!(unknown.signature, Signature::UnknownKey);
        assert_eq!(fs::read(&unknown.path).unwrap(), fs::read(work.join("carta.txt")).unwrap());
        assert_eq!(
            decrypted_text(&unknown, Lang::Es),
            "Descifrado en «mixta.txt»  ·  Firmado con una clave que no tienes"
        );

        // A job that was stopped leaves nothing.
        let stopped = Control::default();
        stopped.cancel();
        assert_eq!(
            gpg.encrypt(
                &[work.join("fotos")],
                &work,
                "no.tar.gpg",
                &Protect::Password(secret.into()),
                Lang::Es,
                &stopped
            ),
            Err("No se pudo cifrar: Cancelado.".into())
        );
        assert!(!work.join("no.tar.gpg").exists());

        // The agents gpg started for these keyrings go with them.
        for home in ["home", "home2", "home3"] {
            let _ = proc::run(
                &Cmd::new("gpgconf").env("GNUPGHOME", &d.join(home).to_string_lossy()).args(["--kill", "all"]),
                None,
                Some(QUERY_TIMEOUT),
                None,
            );
        }
        fs::remove_dir_all(&d).unwrap();
    }
}
