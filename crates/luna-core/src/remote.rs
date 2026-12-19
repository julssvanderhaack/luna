//! Remote servers (REM): the addresses of a server, the form of «Conectar
//! con un servidor», the names GVFS gives its mounts, the list of recent
//! servers and the conversation with `gio mount`. No system calls: starting
//! `gio` is `luna_platform::remote`'s, the window is `luna-ui`'s.
//!
//! A password never leaves this module but as an answer to a question of
//! `gio mount`: [`split_password`] takes it out of an address before the
//! address goes anywhere, and [`Talk`] keeps it in memory for the first
//! question that asks for it (REM-09).

use crate::settings::Ini;
use std::path::{Path, PathBuf};

/// REM-17: where the recent servers are kept, and how many.
pub const RECENT_KEY: &str = "remote/recent";
pub const RECENT_MAX: usize = 12;

/// An address split in its parts. `user` and `password` are decoded
/// (`%40` is `@`); `path` is as it was written.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    pub scheme: String,
    pub user: String,
    pub password: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
}

impl std::fmt::Debug for Address {
    // Never the password, not even in a test's failure.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Address")
            .field("scheme", &self.scheme)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "…"))
            .field("host", &self.host)
            .field("port", &self.port)
            .field("path", &self.path)
            .finish()
    }
}

/// `scheme://[user[:password]@]host[:port][/path]`. `None` when it is not an
/// address with a host (REM-08).
pub fn parse(uri: &str) -> Option<Address> {
    let (scheme, rest) = uri.split_once("://")?;
    let mut chars = scheme.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) || !chars.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let (userinfo, hostport) = match authority.rfind('@') {
        Some(at) => (Some(&authority[..at]), &authority[at + 1..]),
        None => (None, authority),
    };
    let (user, password) = match userinfo {
        Some(info) => match info.split_once(':') {
            Some((u, p)) => (decode(u), Some(decode(p))),
            None => (decode(info), None),
        },
        None => (String::new(), None),
    };
    // `[::1]:22` or `host:22`.
    let (host, port) = if let Some(v6) = hostport.strip_prefix('[') {
        let close = v6.find(']')?;
        let after = &v6[close + 1..];
        let port = match after.strip_prefix(':') {
            Some(p) => Some(p),
            None if after.is_empty() => None,
            None => return None,
        };
        (format!("[{}]", &v6[..close]), port)
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (hostport.to_string(), None),
        }
    };
    let port = match port {
        None | Some("") => None,
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => Some(p.parse::<u16>().ok()?),
        Some(_) => return None,
    };
    let bad = |c: char| c.is_whitespace() || c.is_control() || "<>\"{}|\\^`@/".contains(c);
    if host.is_empty() || host.contains(bad) {
        return None;
    }
    Some(Address {
        scheme: scheme.to_ascii_lowercase(),
        user,
        password,
        host: host.to_lowercase(),
        port,
        path: path.to_string(),
    })
}

/// REM-08, REM-09: what was typed, made an address to mount. Spaces cut,
/// `sftp://` in front when there is no scheme, and the password taken out.
/// `Err` with the text to show (without its password) when it is no valid
/// address with a host.
pub fn prepare(typed: &str) -> Result<(Address, String), String> {
    let mut uri = typed.trim().to_string();
    if !uri.contains("://") {
        uri.insert_str(0, "sftp://");
    }
    let (clean, _) = split_password(&uri);
    match parse(&uri) {
        Some(address) => Ok((address, clean)),
        None => Err(strip_password(typed.trim())),
    }
}

/// REM-18: the address without its password; byte for byte the same when it
/// had none.
pub fn strip_password(uri: &str) -> String {
    split_password(uri).0
}

/// The address without its password, and the password (decoded).
pub fn split_password(uri: &str) -> (String, Option<String>) {
    let Some(start) = uri.find("://").map(|i| i + 3) else {
        return (uri.to_string(), None);
    };
    let rest = &uri[start..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let Some(at) = rest[..end].rfind('@') else {
        return (uri.to_string(), None);
    };
    let Some(colon) = rest[..at].find(':') else {
        return (uri.to_string(), None);
    };
    let password = decode(&rest[colon + 1..at]);
    let clean = format!("{}{}{}", &uri[..start], &rest[..colon], &rest[at..]);
    (clean, Some(password))
}

/// REM-12: who the password is asked for: `[user@]host`.
pub fn who(address: &Address) -> String {
    if address.user.is_empty() {
        address.host.clone()
    } else {
        format!("{}@{}", address.user, address.host)
    }
}

/// `%41` back to `A`; what is not a valid escape stays as it is.
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What may not go as it is in a part of an address.
fn encode(s: &str, keep: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "-._~!$&'()*+,;=".contains(c) || keep.contains(c) || !c.is_ascii() {
            out.push(c);
        } else {
            let mut buf = [0; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

// ---- the dialog (REM-20 to 22) ----

/// The types of server the dialog offers, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sftp,
    Ftp,
    Ftps,
    Smb,
    Nfs,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Sftp, Kind::Ftp, Kind::Ftps, Kind::Smb, Kind::Nfs];

    pub fn scheme(self) -> &'static str {
        match self {
            Kind::Sftp => "sftp",
            Kind::Ftp => "ftp",
            Kind::Ftps => "ftps",
            Kind::Smb => "smb",
            Kind::Nfs => "nfs",
        }
    }

    /// The name in the list, in Spanish (the window translates it).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Sftp => "SSH / SFTP",
            Kind::Ftp => "FTP",
            Kind::Ftps => "FTPS (FTP con TLS)",
            Kind::Smb => "Carpeta compartida de Windows (SMB)",
            Kind::Nfs => "NFS",
        }
    }

    pub fn from_scheme(scheme: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.scheme() == scheme)
    }

    /// «Recurso» only for SMB and NFS.
    pub fn has_share(self) -> bool {
        matches!(self, Kind::Smb | Kind::Nfs)
    }

    /// «Acceso anónimo» for FTP, FTPS and SMB.
    pub fn may_be_anonymous(self) -> bool {
        matches!(self, Kind::Ftp | Kind::Ftps | Kind::Smb)
    }

    /// «Usuario» but on NFS.
    pub fn has_user(self) -> bool {
        self != Kind::Nfs
    }
}

/// The fields of «Conectar con un servidor».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub kind: Kind,
    pub host: String,
    /// 0: the protocol's own.
    pub port: u16,
    pub share: String,
    pub user: String,
    pub anonymous: bool,
    pub folder: String,
}

impl Default for Form {
    fn default() -> Form {
        Form {
            kind: Kind::Sftp,
            host: String::new(),
            port: 0,
            share: String::new(),
            user: String::new(),
            anonymous: false,
            folder: String::new(),
        }
    }
}

impl Form {
    /// REM-21: «Conectar» does something only with a server.
    pub fn ready(&self) -> bool {
        !self.host.trim().is_empty()
    }

    /// REM-22: the address the fields make.
    pub fn uri(&self) -> String {
        let kind = self.kind;
        let mut out = format!("{}://", kind.scheme());
        let user = self.user.trim();
        if self.anonymous && matches!(kind, Kind::Ftp | Kind::Ftps) {
            out.push_str("anonymous@");
        } else if !self.anonymous && !user.is_empty() && kind.has_user() {
            out.push_str(&encode(user, ""));
            out.push('@');
        }
        let host = self.host.trim().to_lowercase();
        if host.contains(':') && !host.starts_with('[') {
            out.push_str(&format!("[{host}]")); // an IPv6 address
        } else {
            out.push_str(&host);
        }
        if self.port > 0 {
            out.push_str(&format!(":{}", self.port));
        }
        let folder = self.folder.trim();
        let mut path = if kind.has_share() {
            let rest = match folder {
                "" => String::new(),
                f if f.starts_with('/') => f.to_string(),
                f => format!("/{f}"),
            };
            format!("/{}{rest}", self.share.trim())
        } else {
            folder.to_string()
        };
        if !path.starts_with('/') {
            path.insert(0, '/');
        }
        out.push_str(&encode(&path, "/:@"));
        out
    }

    /// REM-21, REM-22: the fields from a recent address. On SMB and NFS the
    /// first part of the path is the share and the rest the folder.
    pub fn fill(&mut self, uri: &str) {
        let Some(a) = parse(uri) else { return };
        if let Some(kind) = Kind::from_scheme(&a.scheme) {
            self.kind = kind;
        }
        self.host = a.host.trim_start_matches('[').trim_end_matches(']').to_string();
        self.port = a.port.unwrap_or(0);
        self.user = a.user;
        self.anonymous = false;
        let path = decode(&a.path);
        let path = if self.kind.has_share() {
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            self.share = parts.first().map(|s| s.to_string()).unwrap_or_default();
            if parts.len() > 1 {
                format!("/{}", parts[1..].join("/"))
            } else {
                String::new()
            }
        } else {
            self.share.clear();
            path
        };
        self.folder = if path == "/" { String::new() } else { path };
    }
}

// ---- the mounts of GVFS (REM-01, REM-04, REM-05) ----

/// A server mounted by GVFS: a folder under its root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    /// `julio@example.org (SSH)`.
    pub label: String,
    /// `sftp://julio@example.org:2222/`.
    pub uri: String,
    /// `sftp`, `smb-share`…
    pub scheme: String,
    /// Where it is browsed.
    pub path: PathBuf,
}

impl Mount {
    /// REM-04, REM-05: from the name of its folder,
    /// `sftp:host=example.org,user=julio,port=2222`.
    pub fn from_dir(root: &Path, name: &str) -> Mount {
        let (scheme, rest) = name.split_once(':').unwrap_or((name, ""));
        let mut keys: Vec<(&str, String)> = Vec::new();
        for part in rest.split(',').filter(|p| !p.is_empty()) {
            if let Some((k, v)) = part.split_once('=').filter(|(k, _)| !k.is_empty()) {
                keys.push((k, decode(v)));
            }
        }
        let get = |key: &str| keys.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone());
        let host = get("host").or_else(|| get("server")).unwrap_or_default();
        let user = get("user").unwrap_or_default();
        let share = (scheme == "smb-share").then(|| get("share").unwrap_or_default());
        let user_at = if user.is_empty() { String::new() } else { format!("{user}@") };
        let mut who = format!("{user_at}{host}");
        if let Some(share) = &share {
            who.push('/');
            who.push_str(share);
        }
        let protocol = match scheme {
            "sftp" => "SSH".to_string(),
            "ftp" => "FTP".to_string(),
            "ftps" | "ftpis" => "FTPS".to_string(),
            "smb" | "smb-share" => "SMB".to_string(),
            "nfs" => "NFS".to_string(),
            other => other.to_uppercase(),
        };
        let shown_scheme = if scheme == "smb-share" { "smb" } else { scheme };
        let port = get("port").map(|p| format!(":{p}")).unwrap_or_default();
        let share_part = share.map(|s| format!("/{s}")).unwrap_or_default();
        Mount {
            label: format!("{who} ({protocol})"),
            uri: format!("{shown_scheme}://{user_at}{host}{port}{share_part}/"),
            scheme: scheme.to_string(),
            path: root.join(name),
        }
    }
}

/// REM-04: the mounts of the folders under the root, by name.
pub fn mounts(root: &Path, mut names: Vec<String>) -> Vec<Mount> {
    names.sort();
    names.iter().map(|n| Mount::from_dir(root, n)).collect()
}

/// REM-01: a path inside a mount.
pub fn is_remote(path: &Path, root: &Path) -> bool {
    path.starts_with(root) && path != root
}

/// PATH-08: the mount a path is in.
pub fn mount_of(path: &Path, root: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(root).ok()?;
    let first = rest.components().next()?;
    Some(root.join(first))
}

/// REM-02: is the FUSE bridge of GVFS serving `root`? From the text of
/// `/proc/self/mounts`.
pub fn fuse_running(mounts: &str, root: &Path) -> bool {
    mounts.contains(&format!(" {} fuse.gvfsd-fuse ", root.display()))
}

/// REM-11: the `local path:` line of `gio info`.
pub fn local_path(info: &str) -> Option<PathBuf> {
    info.lines()
        .find_map(|l| l.strip_prefix("local path:"))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

// ---- recent servers (REM-17) ----

/// REM-17: the list as it is kept, without passwords nor repeated ones.
/// Says also whether the file must be written again.
pub fn recent(ini: &Ini) -> (Vec<String>, bool) {
    let stored = ini.list(RECENT_KEY);
    let mut clean: Vec<String> = Vec::new();
    for uri in &stored {
        let uri = strip_password(uri);
        if !clean.contains(&uri) {
            clean.push(uri);
        }
    }
    let changed = clean != stored;
    (clean, changed)
}

/// REM-15, REM-17: the newest first, once, twelve at most, no password.
pub fn add_recent(ini: &mut Ini, uri: &str) {
    let uri = strip_password(uri);
    let (mut list, _) = recent(ini);
    list.retain(|u| *u != uri);
    list.insert(0, uri);
    list.truncate(RECENT_MAX);
    ini.set_list(RECENT_KEY, &list);
}

// ---- the conversation with `gio mount` (REM-12 to 14) ----

/// What `gio mount` asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    User,
    Domain,
    Password,
    /// A question with numbered answers (the key of a new SSH host).
    Choice {
        text: String,
        choices: Vec<String>,
    },
}

/// What to do after some output.
#[derive(Clone, PartialEq, Eq)]
pub enum Step {
    /// Write this line: the password that was in the address (REM-09).
    Reply(String),
    /// Ask the user.
    Ask(Prompt),
}

impl std::fmt::Debug for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Step::Reply(_) => f.write_str("Reply(…)"),
            Step::Ask(p) => write!(f, "Ask({p:?})"),
        }
    }
}

/// The output of `gio mount` since the last answer, and the password of the
/// address until the first question for one.
#[derive(Default)]
pub struct Talk {
    buffer: String,
    password: Option<String>,
}

impl Talk {
    pub fn new(password: Option<String>) -> Talk {
        Talk {
            buffer: String::new(),
            password: password.filter(|p| !p.is_empty()),
        }
    }

    /// REM-12: more output. A question when the output, trimmed, ends in one.
    pub fn feed(&mut self, chunk: &str) -> Option<Step> {
        self.buffer.push_str(chunk);
        let b = self.buffer.trim();
        let prompt = if b.ends_with("User:") {
            Prompt::User
        } else if b.ends_with("Domain:") {
            Prompt::Domain
        } else if b.ends_with("Password:") {
            if let Some(p) = self.password.take() {
                self.buffer.clear();
                return Some(Step::Reply(p)); // once; asked again if it was wrong
            }
            Prompt::Password
        } else if b.ends_with("Choice:") {
            let (mut text, mut choices) = (String::new(), Vec::new());
            for line in b.lines() {
                let l = line.trim();
                match choice(l) {
                    Some(c) => choices.push(c.to_string()),
                    None if !l.ends_with("Choice:") => {
                        text.push_str(line);
                        text.push('\n');
                    }
                    None => {}
                }
            }
            Prompt::Choice {
                text: text.trim().to_string(),
                choices,
            }
        } else {
            return None;
        };
        Some(Step::Ask(prompt))
    }

    /// After each answer what was gathered goes.
    pub fn answered(&mut self) {
        self.buffer.clear();
    }

    /// REM-13, REM-14: how it ended. `Err` with the reason (empty when there
    /// is none to tell).
    pub fn outcome(&self, ok: bool) -> Result<(), String> {
        let out = self.buffer.trim();
        if ok || already_mounted(out) {
            return Ok(());
        }
        let last = out.lines().last().unwrap_or("").trim();
        let reason = last.rsplit(": ").next().unwrap_or("").trim();
        Err(reason.to_string())
    }
}

/// `[2] Cancel Login` → `Cancel Login`.
fn choice(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('[')?;
    let close = rest.find(']')?;
    let number = &rest[..close];
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(rest[close + 1..].trim())
}

/// REM-13: the daemon answers in the user's language whatever `LC_ALL` says.
pub fn already_mounted(output: &str) -> bool {
    let low = output.to_lowercase();
    low.contains("already mounted") || low.contains("ya está montad")
}

/// REM-12: the label of a button of a [`Prompt::Choice`], in Spanish.
pub fn choice_label(choice: &str) -> &str {
    match choice {
        "Log In Anyway" => "Conectar de todos modos",
        "Cancel Login" | "Cancel" => "Cancelar",
        other => other,
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
mod tests;
