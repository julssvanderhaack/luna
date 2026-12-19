//! Folders only root can read (ADM): the paths `admin:///…` (ADM-01 to
//! 03), the few questions Luna asks of the helper that runs as root and
//! how they travel between them, and copying, moving and deleting over
//! whatever answers those questions ([`Ops`], ADM-10 to 18).
//!
//! Luna 1.5.1 reached root's files through GVFS's admin backend from its
//! own process (ADM-04). The Rust build has no GIO, so the same promise —
//! elevated access that serves only this Luna, never the rest of the
//! user's programs, and no password through Luna — is kept by a helper of
//! its own: `luna-rs --admin-helper`, started with `pkexec`, that talks
//! only through its standard input and output (`luna_platform::admin`).
//! It does nothing but the operations of [`Op`], each written as a list of
//! separate fields with the paths after `--`, all of them absolute; what is
//! not exactly that is refused.

use crate::i18n::{tr, Lang};
use crate::jobs::{Answer, Choice, Conflict, Control, Done, Kind, Outcome, Request, Stat};
use crate::ops::unique_name_where;
use crate::Entry;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

#[cfg(test)]
#[path = "admin_tests.rs"]
mod tests;

/// ADM-01: what an administrator's path starts with.
pub const PREFIX: &str = "admin://";

// ---- paths (ADM-01 to 03) ----

/// Is it `admin://…`?
pub fn is(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().starts_with(PREFIX.as_bytes())
}

/// The components of a path with `.`, `..` and repeated slashes taken out
/// as text alone does it (QDir::cleanPath): `..` never climbs over `/`.
fn clean_parts<'a>(parts: impl Iterator<Item = Component<'a>>) -> PathBuf {
    let mut out = PathBuf::new();
    let mut depth = 0usize;
    for c in parts {
        match c {
            Component::Prefix(_) | Component::RootDir => out.push(c),
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => {
                out.pop();
                depth -= 1;
            }
            Component::ParentDir => {
                if !out.has_root() {
                    out.push(".."); // a relative path keeps what it cannot take away
                }
            }
            Component::Normal(name) => {
                out.push(name);
                depth += 1;
            }
        }
    }
    out
}

/// ADM-01: `admin:///etc` → `/etc`, `admin://` → `/`; anything else as it
/// is. Always clean.
pub fn local_part(path: &Path) -> PathBuf {
    if !is(path) {
        return path.to_owned();
    }
    // The scheme reads as the first name (`admin:`); the rest hangs from `/`.
    clean_parts(Path::new("/").components().chain(path.components().skip(1)))
}

/// ADM-02: `/etc/ssl/` → `admin:///etc/ssl`; an administrator's path stays one.
pub fn to_admin(path: &Path) -> PathBuf {
    let local = if is(path) { local_part(path) } else { clean_parts(path.components()) };
    let mut s = OsString::from("admin://");
    s.push(local.as_os_str());
    PathBuf::from(s)
}

/// ADM-02, MOD-15: `admin:///etc//ssl/../x/` → `admin:///etc/x`; a local
/// path is cleaned the same way.
pub fn clean(path: &Path) -> PathBuf {
    if is(path) {
        to_admin(path)
    } else {
        clean_parts(path.components())
    }
}

/// ADM-02: the folder above, in the same form; `None` at the root.
pub fn parent(path: &Path) -> Option<PathBuf> {
    let local = local_part(path);
    let up = clean_parts(local.components()).parent()?.to_owned();
    Some(if is(path) { to_admin(&up) } else { up })
}

/// The last name of the path; empty at the root.
pub fn file_name(path: &Path) -> String {
    local_part(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The folder `dir` and the name `name` in it, in the form of `dir`.
pub fn join(dir: &Path, name: &OsStr) -> PathBuf {
    let local = local_part(dir).join(name);
    if is(dir) {
        to_admin(&local)
    } else {
        local
    }
}

/// VIRT-02: the root of the administrator's folders.
pub fn is_root(path: &Path) -> bool {
    is(path) && local_part(path) == Path::new("/")
}

/// WIN-81: what the session keeps of a folder: the plain one, so that no
/// password is asked for when Luna starts.
pub fn for_session(path: &Path) -> PathBuf {
    local_part(path)
}

#[cfg(unix)]
fn os_from_bytes(bytes: Vec<u8>) -> OsString {
    use std::os::unix::ffi::OsStringExt as _;
    OsString::from_vec(bytes)
}

#[cfg(not(unix))]
fn os_from_bytes(bytes: Vec<u8>) -> OsString {
    OsString::from(String::from_utf8_lossy(&bytes).into_owned())
}

/// Bytes that go in a URL as they are (as QUrl leaves them in a path).
fn plain_in_url(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&b)
}

/// ADM-03, OPS-50: the URL of a path, for the clipboard and drags:
/// `admin:///root/mis%20cosas` or `file:///…`.
pub fn url(path: &Path) -> String {
    let local = local_part(path);
    let mut out = String::from(if is(path) { "admin://" } else { "file://" });
    for &b in local.as_os_str().as_encoded_bytes() {
        if plain_in_url(b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn unescape(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// ADM-03: from a URL to a path: `file://` gives a local path, `admin:`
/// with no host an administrator's one; anything else nothing.
pub fn from_url(text: &str) -> Option<PathBuf> {
    let (admin, rest) = match text.strip_prefix("admin:") {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix("file:")?),
    };
    // `//host/path` or `/path`; only an empty host (or localhost for files).
    let path = match rest.strip_prefix("//") {
        Some(after) => {
            let at = after.find('/').unwrap_or(after.len());
            let host = &after[..at];
            if !(host.is_empty() || (!admin && host == "localhost")) {
                return None;
            }
            &after[at..]
        }
        None => rest,
    };
    let path = if path.is_empty() { "/" } else { path };
    if !path.starts_with('/') {
        return None;
    }
    let local = PathBuf::from(os_from_bytes(unescape(path)));
    Some(if admin { to_admin(&local) } else { clean(&local) })
}

// ---- what the helper is asked (ADM-08 to 13) ----

/// Everything the helper can be asked to do. Paths are local (`/etc`) and
/// absolute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// ADM-08: the items of a folder.
    List(PathBuf),
    /// ADM-09: the item itself (a link is not followed).
    Stat(PathBuf),
    /// ADM-10: a whole tree; links are removed, never followed.
    Remove(PathBuf),
    /// ADM-11, ADM-14: never over something that is there.
    Rename(PathBuf, PathBuf),
    /// ADM-12: fails if it exists.
    MakeDir(PathBuf),
    MakeFile(PathBuf),
    /// ADM-13: a link copied as a link.
    Symlink {
        target: PathBuf,
        at: PathBuf,
    },
    /// ADM-13: a plain file, created new with the default permissions and
    /// then given the source's (`& 0777`) and its modification time.
    CopyFile(PathBuf, PathBuf),
    /// ADM-13: a folder copied, once its contents are in: permissions
    /// (`& 01777`) and modification time.
    Finish {
        path: PathBuf,
        mode: u32,
        mtime: i64,
    },
    /// ADM-13: what is made outside an administrator's folder belongs to
    /// the user who asked, not to root.
    Give(PathBuf),
}

/// The most fields a frame may have and the longest one: a request has at
/// most 6; a reply's text can be longer than a path.
const MAX_FIELDS: usize = 16;
const MAX_FIELD: usize = 1 << 20;

/// What a frame breaks into.
pub type Fields = Vec<Vec<u8>>;

fn bad(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text.to_string())
}

/// A frame: how many fields, then each with its length (little-endian
/// `u32`) and its bytes. Nothing is ever read as a shell would.
pub fn write_frame(w: &mut dyn Write, fields: &[&[u8]]) -> io::Result<()> {
    if fields.len() > MAX_FIELDS || fields.iter().any(|f| f.len() > MAX_FIELD) {
        return Err(bad("frame too big"));
    }
    let mut buf = Vec::with_capacity(4 + fields.iter().map(|f| 4 + f.len()).sum::<usize>());
    buf.extend_from_slice(&(fields.len() as u32).to_le_bytes());
    for f in fields {
        buf.extend_from_slice(&(f.len() as u32).to_le_bytes());
        buf.extend_from_slice(f);
    }
    w.write_all(&buf)?;
    w.flush()
}

/// The next frame; `None` when the stream ends where a frame would begin.
pub fn read_frame(r: &mut dyn Read) -> io::Result<Option<Fields>> {
    let mut word = [0u8; 4];
    let mut got = 0;
    while got < 4 {
        match r.read(&mut word[got..])? {
            0 if got == 0 => return Ok(None),
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => got += n,
        }
    }
    let count = u32::from_le_bytes(word) as usize;
    if count > MAX_FIELDS {
        return Err(bad("too many fields"));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        r.read_exact(&mut word)?;
        let len = u32::from_le_bytes(word) as usize;
        if len > MAX_FIELD {
            return Err(bad("field too long"));
        }
        let mut field = vec![0u8; len];
        r.read_exact(&mut field)?;
        out.push(field);
    }
    Ok(Some(out))
}

fn path_bytes(p: &Path) -> &[u8] {
    p.as_os_str().as_encoded_bytes()
}

/// A path as the helper takes it: absolute, nothing odd in it.
fn absolute(field: &[u8]) -> Option<PathBuf> {
    (field.first() == Some(&b'/') && !field.contains(&0)).then(|| PathBuf::from(os_from_bytes(field.to_vec())))
}

impl Op {
    /// The fields of the request: its name, its numbers, `--`, its paths.
    pub fn fields(&self) -> Vec<Vec<u8>> {
        let (name, numbers, paths): (&str, Vec<String>, Vec<&Path>) = match self {
            Op::List(p) => ("list", vec![], vec![p]),
            Op::Stat(p) => ("stat", vec![], vec![p]),
            Op::Remove(p) => ("remove", vec![], vec![p]),
            Op::Rename(a, b) => ("rename", vec![], vec![a, b]),
            Op::MakeDir(p) => ("mkdir", vec![], vec![p]),
            Op::MakeFile(p) => ("mkfile", vec![], vec![p]),
            Op::Symlink { target, at } => ("symlink", vec![], vec![target, at]),
            Op::CopyFile(a, b) => ("copy", vec![], vec![a, b]),
            Op::Finish { path, mode, mtime } => ("finish", vec![format!("{mode:o}"), mtime.to_string()], vec![path]),
            Op::Give(p) => ("give", vec![], vec![p]),
        };
        let mut out = vec![name.as_bytes().to_vec()];
        out.extend(numbers.into_iter().map(String::into_bytes));
        out.push(b"--".to_vec());
        out.extend(paths.into_iter().map(|p| path_bytes(p).to_vec()));
        out
    }

    /// The helper's side: only exactly what [`Op::fields`] writes. The
    /// paths must be absolute (so none can pass for an option), and the
    /// link's target must have no NUL in it.
    pub fn parse(fields: &[Vec<u8>]) -> Option<Op> {
        let name = std::str::from_utf8(fields.first()?).ok()?;
        let numbers = match name {
            "finish" => 2,
            _ => 0,
        };
        if fields.get(1 + numbers)?.as_slice() != b"--" {
            return None;
        }
        let nums: Vec<&str> = fields[1..1 + numbers].iter().map(|f| std::str::from_utf8(f).ok()).collect::<Option<_>>()?;
        let paths = &fields[2 + numbers..];
        let one = || -> Option<PathBuf> {
            match paths {
                [p] => absolute(p),
                _ => None,
            }
        };
        let two = || -> Option<(PathBuf, PathBuf)> {
            match paths {
                [a, b] => Some((absolute(a)?, absolute(b)?)),
                _ => None,
            }
        };
        Some(match name {
            "list" => Op::List(one()?),
            "stat" => Op::Stat(one()?),
            "remove" => Op::Remove(one()?),
            "rename" => two().map(|(a, b)| Op::Rename(a, b))?,
            "mkdir" => Op::MakeDir(one()?),
            "mkfile" => Op::MakeFile(one()?),
            "symlink" => match paths {
                [target, at] if !target.is_empty() && !target.contains(&0) => Op::Symlink {
                    target: PathBuf::from(os_from_bytes(target.clone())),
                    at: absolute(at)?,
                },
                _ => return None,
            },
            "copy" => two().map(|(a, b)| Op::CopyFile(a, b))?,
            "finish" => {
                let mode = u32::from_str_radix(nums[0], 8).ok().filter(|m| *m <= 0o7777)?;
                let mtime = nums[1].parse().ok()?;
                Op::Finish { path: one()?, mode, mtime }
            }
            "give" => Op::Give(one()?),
            _ => return None,
        })
    }
}

/// The kind of thing an item is, not following links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Dir,
    File,
    Link,
    /// A device, a pipe, a socket.
    Other,
}

/// One item as the helper sees it (ADM-08): a link carries its target's
/// data, and is `broken` if there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: OsString,
    /// What it is itself.
    pub kind: Type,
    /// A folder, or a link to one.
    pub is_dir: bool,
    pub broken: bool,
    pub size: u64,
    pub mode: u32,
    pub uid: u32,
    pub mtime: i64,
    pub link_target: Option<PathBuf>,
}

impl Item {
    fn fields(&self) -> Vec<Vec<u8>> {
        let mut flags = String::from(match self.kind {
            Type::Dir => "d",
            Type::File => "f",
            Type::Link => "l",
            Type::Other => "o",
        });
        if self.is_dir {
            flags.push('D');
        }
        if self.broken {
            flags.push('b');
        }
        vec![
            b"item".to_vec(),
            self.name.as_encoded_bytes().to_vec(),
            flags.into_bytes(),
            self.size.to_string().into_bytes(),
            self.mode.to_string().into_bytes(),
            self.uid.to_string().into_bytes(),
            self.mtime.to_string().into_bytes(),
            self.link_target.as_deref().map(|t| path_bytes(t).to_vec()).unwrap_or_default(),
        ]
    }

    fn parse(f: &[Vec<u8>]) -> Option<Item> {
        if f.len() != 8 {
            return None;
        }
        let text = |i: usize| std::str::from_utf8(&f[i]).ok();
        let flags = text(2)?;
        let kind = match flags.chars().next()? {
            'd' => Type::Dir,
            'f' => Type::File,
            'l' => Type::Link,
            'o' => Type::Other,
            _ => return None,
        };
        let name = &f[1];
        // One name, never a path: nothing in a listing can point elsewhere.
        if name.is_empty() || name.contains(&b'/') || name.contains(&0) || name == b"." || name == b".." {
            return None;
        }
        Some(Item {
            name: os_from_bytes(name.clone()),
            kind,
            is_dir: flags.contains('D'),
            broken: flags.contains('b'),
            size: text(3)?.parse().ok()?,
            mode: text(4)?.parse().ok()?,
            uid: text(5)?.parse().ok()?,
            mtime: text(6)?.parse().ok()?,
            link_target: (!f[7].is_empty()).then(|| PathBuf::from(os_from_bytes(f[7].clone()))),
        })
    }

    /// What the conflict question shows of it (OPS-20).
    pub fn stat(&self) -> Stat {
        Stat {
            size: (self.kind == Type::File).then_some(self.size),
            mtime: self.mtime,
        }
    }

    /// ADM-08: the item of the view, inside the folder `dir` as Luna
    /// writes it (`admin:///etc`). Hidden = it starts with a dot.
    pub fn entry(&self, dir: &Path) -> Entry {
        Entry {
            hidden: self.name.as_encoded_bytes().first() == Some(&b'.'),
            path: join(dir, &self.name),
            name: self.name.clone(),
            is_dir: self.is_dir,
            is_link: self.kind == Type::Link,
            broken: self.broken,
            size: (!self.is_dir).then_some(self.size),
            items: None,
            mode: self.mode,
            uid: Some(self.uid),
            gid: None,
            mtime: self.mtime,
            link_target: self.link_target.clone(),
        }
    }
}

/// Why something failed, as far as the copy needs to know (ADM-07, ADM-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Denied,
    Exists,
    /// A rename across file systems, or a thing that cannot be done on it.
    NotSupported,
    NotFound,
    /// The password was not given (ADM-07).
    Cancelled,
    /// The helper could not be started or stopped answering.
    Helper,
    Other,
}

/// What Luna's side says when the helper itself fails.
pub const HELPER_CLOSED: &str = "El ayudante de administrador se cerró.";
pub const HELPER_SILENT: &str = "El ayudante de administrador no contesta.";
pub const HELPER_MISSING: &str = "No se pudo iniciar pkexec.";
const HELPER_TEXTS: [&str; 3] = [HELPER_CLOSED, HELPER_SILENT, HELPER_MISSING];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub why: Why,
    pub text: String,
}

impl Failure {
    pub fn new(why: Why, text: impl Into<String>) -> Failure {
        Failure { why, text: text.into() }
    }

    pub fn of(e: &io::Error) -> Failure {
        use io::ErrorKind as K;
        let why = match e.kind() {
            K::PermissionDenied => Why::Denied,
            K::AlreadyExists | K::DirectoryNotEmpty => Why::Exists,
            K::CrossesDevices | K::Unsupported => Why::NotSupported,
            K::NotFound => Why::NotFound,
            _ => Why::Other,
        };
        Failure { why, text: e.to_string() }
    }

    fn code(&self) -> &'static str {
        match self.why {
            Why::Denied => "denied",
            Why::Exists => "exists",
            Why::NotSupported => "unsupported",
            Why::NotFound => "notfound",
            Why::Cancelled => "cancelled",
            Why::Helper => "helper",
            Why::Other => "other",
        }
    }

    fn from_code(code: &str, text: String) -> Failure {
        let why = match code {
            "denied" => Why::Denied,
            "exists" => Why::Exists,
            "unsupported" => Why::NotSupported,
            "notfound" => Why::NotFound,
            "cancelled" => Why::Cancelled,
            "helper" => Why::Helper,
            _ => Why::Other,
        };
        Failure { why, text }
    }

    /// ADM-07: what the user is told. Not having the password is said
    /// in Luna's words; the rest as the system says it.
    pub fn message(&self, lang: Lang) -> String {
        match self.why {
            Why::Cancelled => tr(lang, "Cancelado.").to_string(),
            Why::Denied => tr(lang, "Sin la contraseña de administrador no se puede entrar.").to_string(),
            Why::Helper => match HELPER_TEXTS.iter().find(|t| **t == self.text) {
                Some(known) => tr(lang, known).to_string(),
                None => self.text.clone(),
            },
            _ => self.text.clone(),
        }
    }
}

/// What the helper writes back for each request: items or progress, then
/// `Done` or `Failed`. `Ready` is its first word, once it runs as root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Ready,
    Item(Item),
    /// ADM-17: bytes copied since the last one.
    Progress(u64),
    Done,
    Failed(Failure),
}

impl Reply {
    pub fn fields(&self) -> Vec<Vec<u8>> {
        match self {
            Reply::Ready => vec![b"ready".to_vec()],
            Reply::Item(item) => item.fields(),
            Reply::Progress(n) => vec![b"progress".to_vec(), n.to_string().into_bytes()],
            Reply::Done => vec![b"ok".to_vec()],
            Reply::Failed(f) => vec![b"fail".to_vec(), f.code().as_bytes().to_vec(), f.text.clone().into_bytes()],
        }
    }

    pub fn parse(f: &[Vec<u8>]) -> Option<Reply> {
        match f.first()?.as_slice() {
            b"ready" if f.len() == 1 => Some(Reply::Ready),
            b"ok" if f.len() == 1 => Some(Reply::Done),
            b"item" => Item::parse(f).map(Reply::Item),
            b"progress" if f.len() == 2 => std::str::from_utf8(&f[1]).ok()?.parse().ok().map(Reply::Progress),
            b"fail" if f.len() == 3 => {
                let code = std::str::from_utf8(&f[1]).ok()?;
                Some(Reply::Failed(Failure::from_code(code, String::from_utf8_lossy(&f[2]).into_owned())))
            }
            _ => None,
        }
    }
}

/// Whatever does the operations: the helper through its pipe, or the
/// files themselves (the helper's own side, and the tests). Paths are local.
pub trait Ops: Send + Sync {
    fn list(&self, dir: &Path) -> Result<Vec<Item>, Failure>;
    /// `Ok(None)`: nothing there (ADM-09: a broken link is something).
    fn stat(&self, path: &Path) -> Result<Option<Item>, Failure>;
    fn remove(&self, path: &Path) -> Result<(), Failure>;
    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure>;
    fn make_dir(&self, path: &Path) -> Result<(), Failure>;
    fn make_file(&self, path: &Path) -> Result<(), Failure>;
    fn symlink(&self, target: &Path, at: &Path) -> Result<(), Failure>;
    fn copy_file(&self, from: &Path, to: &Path, progress: &mut dyn FnMut(u64)) -> Result<(), Failure>;
    fn finish(&self, path: &Path, mode: u32, mtime: i64) -> Result<(), Failure>;
    fn give(&self, path: &Path) -> Result<(), Failure>;
}

/// The helper's side: does one request with `ops` and says how it went.
pub fn perform(ops: &dyn Ops, op: &Op, out: &mut dyn FnMut(Reply)) {
    let result = match op {
        Op::List(dir) => ops.list(dir).map(|items| items.into_iter().for_each(|i| out(Reply::Item(i)))),
        Op::Stat(p) => ops.stat(p).map(|item| {
            if let Some(i) = item {
                out(Reply::Item(i));
            }
        }),
        Op::Remove(p) => ops.remove(p),
        Op::Rename(a, b) => ops.rename(a, b),
        Op::MakeDir(p) => ops.make_dir(p),
        Op::MakeFile(p) => ops.make_file(p),
        Op::Symlink { target, at } => ops.symlink(target, at),
        Op::CopyFile(a, b) => ops.copy_file(a, b, &mut |n| out(Reply::Progress(n))),
        Op::Finish { path, mode, mtime } => ops.finish(path, *mode, *mtime),
        Op::Give(p) => ops.give(p),
    };
    out(match result {
        Ok(()) => Reply::Done,
        Err(f) => Reply::Failed(f),
    })
}

/// Something that sends a request and hands each reply to `each` until
/// the last (`Done` or `Failed`, which it returns as the result).
pub trait Wire: Send + Sync {
    fn ask(&self, op: &Op, each: &mut dyn FnMut(&Reply)) -> Result<(), Failure>;
}

/// The operations done by asking through a [`Wire`].
pub struct ByWire<W: Wire>(pub W);

impl<W: Wire> ByWire<W> {
    fn items(&self, op: Op) -> Result<Vec<Item>, Failure> {
        let mut items = Vec::new();
        self.0.ask(&op, &mut |r| {
            if let Reply::Item(i) = r {
                items.push(i.clone());
            }
        })?;
        Ok(items)
    }

    fn plain(&self, op: Op) -> Result<(), Failure> {
        self.0.ask(&op, &mut |_| {})
    }
}

impl<W: Wire> Ops for ByWire<W> {
    fn list(&self, dir: &Path) -> Result<Vec<Item>, Failure> {
        self.items(Op::List(dir.to_owned()))
    }
    fn stat(&self, path: &Path) -> Result<Option<Item>, Failure> {
        Ok(self.items(Op::Stat(path.to_owned()))?.into_iter().next())
    }
    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.plain(Op::Remove(path.to_owned()))
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.plain(Op::Rename(from.to_owned(), to.to_owned()))
    }
    fn make_dir(&self, path: &Path) -> Result<(), Failure> {
        self.plain(Op::MakeDir(path.to_owned()))
    }
    fn make_file(&self, path: &Path) -> Result<(), Failure> {
        self.plain(Op::MakeFile(path.to_owned()))
    }
    fn symlink(&self, target: &Path, at: &Path) -> Result<(), Failure> {
        self.plain(Op::Symlink {
            target: target.to_owned(),
            at: at.to_owned(),
        })
    }
    fn copy_file(&self, from: &Path, to: &Path, progress: &mut dyn FnMut(u64)) -> Result<(), Failure> {
        self.0.ask(&Op::CopyFile(from.to_owned(), to.to_owned()), &mut |r| {
            if let Reply::Progress(n) = r {
                progress(*n);
            }
        })
    }
    fn finish(&self, path: &Path, mode: u32, mtime: i64) -> Result<(), Failure> {
        self.plain(Op::Finish {
            path: path.to_owned(),
            mode,
            mtime,
        })
    }
    fn give(&self, path: &Path) -> Result<(), Failure> {
        self.plain(Op::Give(path.to_owned()))
    }
}

// ---- names (ADM-11) ----

/// ADM-11: a name that can be given: not empty, not `.` or `..`, no `/`.
pub fn valid_name(name: &str) -> bool {
    !(name.is_empty() || name == "." || name == ".." || name.contains('/'))
}

/// OPS-25 in a folder of `ops`: `name` or the first free copy of it.
pub fn free_name(ops: &dyn Ops, dir: &Path, name: &str, lang: Lang) -> String {
    let local = local_part(dir);
    unique_name_where(name, lang, |n| exists(ops, &local.join(n)))
}

/// ADM-09: is there anything there? A broken link is; any error is not.
pub fn exists(ops: &dyn Ops, local: &Path) -> bool {
    matches!(ops.stat(local), Ok(Some(_)))
}

// ---- copying, moving and deleting (ADM-13 to 18, OPS-70) ----

/// OPS-70: a job that touches an administrator's folder, with the same
/// rules as the others. `admin` does what involves one; `local` what
/// does not (a plain item that came in the same request).
pub fn run(request: &Request, control: &Control, admin: &dyn Ops, local: &dyn Ops, ask: &mut dyn FnMut(&Conflict) -> Answer) -> Outcome {
    let mut job = Job {
        lang: request.lang,
        control,
        ask,
        for_all: None,
        out: Outcome::default(),
        give: false,
    };
    // OPS-05: each item counts one, with no bytes, and is not walked first.
    control.update(|p| {
        p.files_total = request.sources.len() as u64;
        p.bytes_total = 0;
    });
    for source in &request.sources {
        if control.cancelled() {
            break;
        }
        let touches = is(source) || (request.kind != Kind::Delete && is(&request.dest));
        let ops = if touches { admin } else { local };
        let name = file_name(source);
        control.update(|p| p.current = name.clone());
        match request.kind {
            Kind::Delete => {
                if let Err(f) = ops.remove(&local_part(source)) {
                    job.out
                        .errors
                        .push(format!("{} «{name}»: {}", tr(job.lang, "No se pudo eliminar"), f.message(job.lang)));
                } else {
                    job.out.done.push(Done {
                        from: source.clone(),
                        to: PathBuf::new(),
                        merged: false,
                    });
                }
            }
            // ADM-23: links need a local path.
            Kind::Link => job
                .out
                .errors
                .push(tr(job.lang, "Eso no está disponible en una carpeta de administrador.").to_string()),
            Kind::Copy | Kind::Move => {
                // What the helper makes in a plain folder goes to the user.
                job.give = touches && !is(&request.dest);
                job.source(ops, source, &request.dest, request.kind == Kind::Move)
            }
        }
        control.update(|p| p.files_done += 1);
    }
    if control.cancelled() {
        job.out.cancelled = true; // ADM-16: stopped where it was, with no error for it
    }
    job.out
}

struct Job<'a> {
    lang: Lang,
    control: &'a Control,
    ask: &'a mut dyn FnMut(&Conflict) -> Answer,
    for_all: Option<Choice>,
    out: Outcome,
    /// What is made goes to the user (the destination is not root's).
    give: bool,
}

impl Job<'_> {
    fn t(&self, es: &'static str) -> &'static str {
        tr(self.lang, es)
    }

    /// ADM-16: «nombre»: mensaje.
    fn fail(&mut self, name: &str, f: &Failure) {
        if f.why != Why::Cancelled || !self.control.cancelled() {
            self.out.errors.push(format!("«{name}»: {}", f.message(self.lang)));
        }
    }

    /// One source into the folder `dest` (OPS-10, Job::adminItem of 1.5.1).
    fn source(&mut self, ops: &dyn Ops, source: &Path, dest: &Path, moving: bool) {
        let name = file_name(source);
        let (from, folder) = (local_part(source), local_part(dest));
        let mut to = folder.join(&name);
        let mut to_shown = join(dest, OsStr::new(&name));
        // Already in that folder (by its real path, whatever the prefix).
        if from.parent() == Some(folder.as_path()) {
            if moving {
                return;
            }
            let free = free_name(ops, dest, &name, self.lang);
            to = folder.join(&free);
            to_shown = join(dest, OsStr::new(&free));
        }
        // ADM-18: never into itself.
        if to.starts_with(&from) {
            self.out
                .errors
                .push(format!("{} «{name}» {}", self.t("No se puede copiar"), self.t("dentro de sí misma.")));
            return;
        }
        let item = match ops.stat(&from) {
            Ok(Some(item)) => item,
            Ok(None) => {
                self.out.errors.push(format!("«{}» {}", source.display(), self.t("ya no existe.")));
                return;
            }
            Err(f) => {
                self.fail(&name, &f);
                return;
            }
        };
        let Some(at) = self.resolve(ops, &item, to) else { return };
        let merged = at == folder.join(&name) && item.kind == Type::Dir && exists(ops, &at);
        if at != folder.join(&name) {
            to_shown = join(dest, at.file_name().unwrap_or_default());
        }
        let same_side = is(source) == is(dest);
        if self.item(ops, &from, &item, &at, moving, same_side) {
            self.out.done.push(Done {
                from: source.to_owned(),
                to: to_shown,
                merged,
            });
        }
    }

    /// ADM-15, Job::resolveAdmin: where `item` goes when `dst` is taken.
    /// `None` leaves it out (skipped, cancelled, or the old one could not
    /// be removed).
    fn resolve(&mut self, ops: &dyn Ops, item: &Item, dst: PathBuf) -> Option<PathBuf> {
        let Ok(Some(old)) = ops.stat(&dst) else { return Some(dst) };
        if old.kind == Type::Dir && item.kind == Type::Dir {
            return Some(dst); // a folder over a folder: merged
        }
        let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let choice = match self.for_all {
            Some(choice) => choice,
            None => {
                let answer = (self.ask)(&Conflict {
                    name: name.clone(),
                    new: item.stat(),
                    old: old.stat(),
                });
                if answer.for_all {
                    self.for_all = Some(answer.choice);
                }
                answer.choice
            }
        };
        match choice {
            Choice::Replace => match ops.remove(&dst) {
                Ok(()) => Some(dst),
                Err(f) => {
                    // OPS-70: noted, and that one is left out.
                    self.out
                        .errors
                        .push(format!("{} «{name}»: {}", self.t("No se pudo eliminar"), f.message(self.lang)));
                    None
                }
            },
            Choice::KeepBoth => {
                let dir = dst.parent().unwrap_or(Path::new("/"));
                Some(dir.join(unique_name_where(&name, self.lang, |n| exists(ops, &dir.join(n)))))
            }
            Choice::Skip => None,
            Choice::Cancel => {
                self.control.cancel();
                None
            }
        }
    }

    fn made(&mut self, ops: &dyn Ops, path: &Path) {
        if self.give {
            let _ = ops.give(path);
        }
    }

    /// ADM-13, ADM-14: copies (or moves) one item, a whole tree for a
    /// folder. `true` when all of it went.
    fn item(&mut self, ops: &dyn Ops, src: &Path, item: &Item, dst: &Path, moving: bool, same_side: bool) -> bool {
        if self.control.cancelled() {
            return false;
        }
        let name = item.name.to_string_lossy().into_owned();
        // ADM-14: first a rename with no copy behind it; only within the
        // same kind of place, or what moves out of root's folders would
        // still be root's.
        if moving && same_side {
            match ops.rename(src, dst) {
                Ok(()) => return true,
                Err(f) if matches!(f.why, Why::NotSupported | Why::Exists) => {}
                Err(f) => {
                    self.fail(&name, &f);
                    return false;
                }
            }
        }
        match item.kind {
            Type::Dir => {
                match ops.make_dir(dst) {
                    Ok(()) => self.made(ops, dst),
                    Err(f) if f.why == Why::Exists => {} // merged into it
                    Err(f) => {
                        self.fail(&dst.file_name().unwrap_or_default().to_string_lossy(), &f);
                        return false;
                    }
                }
                let children = match ops.list(src) {
                    Ok(children) => children,
                    Err(f) => {
                        self.fail(&name, &f);
                        return false;
                    }
                };
                let mut whole = true;
                for child in children {
                    let (cs, cd) = (src.join(&child.name), dst.join(&child.name));
                    let Some(cd) = self.resolve(ops, &child, cd) else {
                        whole = false;
                        if self.control.cancelled() {
                            break;
                        }
                        continue;
                    };
                    whole &= self.item(ops, &cs, &child, &cd, moving, same_side);
                    if self.control.cancelled() {
                        return false;
                    }
                }
                let _ = ops.finish(dst, item.mode & 0o1777, item.mtime);
                // A folder goes only once everything in it went.
                if whole && moving {
                    if let Err(f) = ops.remove(src) {
                        self.fail(&name, &f);
                        return false;
                    }
                }
                whole
            }
            Type::Link => {
                let Some(target) = &item.link_target else {
                    self.fail(&name, &Failure::new(Why::Other, "?"));
                    return false;
                };
                if let Err(f) = ops.symlink(target, dst) {
                    self.fail(&name, &f);
                    return false;
                }
                self.made(ops, dst);
                self.moved(ops, src, &name, moving)
            }
            Type::File | Type::Other => {
                let control = self.control;
                let copied = ops.copy_file(src, dst, &mut |n| control.update(|p| p.bytes_done += n));
                if let Err(f) = copied {
                    self.fail(&name, &f);
                    return false;
                }
                self.made(ops, dst);
                self.moved(ops, src, &name, moving)
            }
        }
    }

    fn moved(&mut self, ops: &dyn Ops, src: &Path, name: &str, moving: bool) -> bool {
        if !moving {
            return true;
        }
        match ops.remove(src) {
            Ok(()) => true,
            Err(f) => {
                self.fail(name, &f);
                false
            }
        }
    }
}
