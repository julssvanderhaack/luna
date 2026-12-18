//! Devices of the sidebar, the part with no window (SID-08, SID-09, SID-22,
//! SID-24): the partitions plugged in and not mounted, mounting one,
//! and ejecting.
//!
//! On Linux this is done as Luna 1.5.1 does it, with the programs every
//! desktop has: `lsblk` to see, `udisksctl` to mount, unmount and power
//! off, `findmnt` to ask where. What each is called with, and what is made
//! of its answer, are plain functions with tests; only [`unmounted`],
//! [`mount`] and [`eject`] run anything, and they wait: they are for another
//! thread. Windows and macOS mount what is plugged in by themselves, and
//! ejecting there is not written yet: [`SUPPORTED`] says so and the three
//! functions answer with an error instead of doing nothing.
//!
//! Where SID-22 and SID-24 differ from Luna 1.5.1, this follows the code:
//! the mount point is read from what `udisksctl` prints (`findmnt` is the
//! second try), a failure is told with its reason, and only a disk that is
//! plugged in from outside is powered off.

use crate::Disk;
use luna_core::i18n::{tr, Lang};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Can devices be mounted and ejected from Luna on this system?
pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// A program and what it is called with. Nothing goes through a shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub program: &'static str,
    pub args: Vec<String>,
}

fn command(program: &'static str, args: &[&str]) -> Command {
    Command {
        program,
        args: args.iter().map(|a| a.to_string()).collect(),
    }
}

/// SID-09: every block device, as JSON, with sizes in bytes.
pub fn lsblk_command() -> Command {
    command("lsblk", &["-J", "-b", "-o", "PATH,LABEL,SIZE,MOUNTPOINT,FSTYPE,HOTPLUG,RM,TYPE"])
}

/// SID-22. `--no-user-interaction`: it never stops to ask for a password
/// on a terminal nobody sees.
pub fn mount_command(device: &str) -> Command {
    command("udisksctl", &["mount", "-b", device, "--no-user-interaction"])
}

/// SID-22: where a device is mounted, one mount point per line.
pub fn find_mount_command(device: &str) -> Command {
    command("findmnt", &["-n", "-o", "TARGET", "--source", device])
}

/// SID-24.
pub fn unmount_command(device: &str) -> Command {
    command("udisksctl", &["unmount", "-b", device, "--no-user-interaction"])
}

/// SID-24: after unmounting, so that the disk can be pulled out.
pub fn power_off_command(device: &str) -> Command {
    command("udisksctl", &["power-off", "-b", device, "--no-user-interaction"])
}

/// What a device is called in these commands: a path under `/dev`. It
/// comes from the system's own list, and is checked all the same.
pub fn is_device(device: &str) -> bool {
    device
        .strip_prefix("/dev/")
        .is_some_and(|rest| !rest.is_empty() && !rest.split('/').any(|part| part == ".."))
}

/// SID-08: a size in decimal gigabytes, with one decimal and a point.
pub fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// SID-08: the tip of a mounted volume: «%1 libres de %2» and, for all but
/// the system's own, its device on a second line.
pub fn tip(disk: &Disk, lang: Lang) -> String {
    let free = format!("{} {} {}", gb(disk.available), tr(lang, "libres de"), gb(disk.total));
    if disk.mount.parent().is_none() || disk.device.is_empty() {
        free
    } else {
        format!("{free}\n{}", disk.device)
    }
}

/// SID-09: a partition that is plugged in and not mounted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unmounted {
    pub device: String,
    /// The volume's label; empty when it has none.
    pub label: String,
    /// Bytes.
    pub size: u64,
}

impl Unmounted {
    /// The label, or «Volumen de %1 GB».
    pub fn name(&self, lang: Lang) -> String {
        if self.label.is_empty() {
            format!("{} {}", tr(lang, "Volumen de"), gb(self.size))
        } else {
            self.label.clone()
        }
    }

    /// «%1 · sin montar (clic para montar)».
    pub fn tip(&self, lang: Lang) -> String {
        format!("{} · {}", self.device, tr(lang, "sin montar (clic para montar)"))
    }
}

/// A JSON value: what `lsblk -J` prints is small and has no need of more.
#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn parse(text: &str) -> Option<Json> {
        let mut reader = JsonReader { bytes: text.as_bytes(), at: 0 };
        let value = reader.value(0)?;
        reader.space();
        (reader.at == reader.bytes.len()).then_some(value)
    }

    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn text(&self, key: &str) -> &str {
        match self.get(key) {
            Some(Json::Text(s)) => s,
            _ => "",
        }
    }

    /// `true`, and the `"1"` older versions of lsblk wrote.
    fn truth(&self, key: &str) -> bool {
        match self.get(key) {
            Some(Json::Bool(b)) => *b,
            Some(Json::Number(n)) => *n != 0.0,
            Some(Json::Text(s)) => s == "1" || s == "true",
            _ => false,
        }
    }

    fn list(&self, key: &str) -> &[Json] {
        match self.get(key) {
            Some(Json::List(items)) => items,
            _ => &[],
        }
    }
}

struct JsonReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl JsonReader<'_> {
    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn take(&mut self, word: &str) -> bool {
        let found = self.bytes[self.at..].starts_with(word.as_bytes());
        if found {
            self.at += word.len();
        }
        found
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        // Block devices nest three or four deep; this is far beyond, and
        // keeps a broken answer from using up the stack.
        if depth > 64 {
            return None;
        }
        self.space();
        match *self.bytes.get(self.at)? {
            b'n' => self.take("null").then_some(Json::Null),
            b't' => self.take("true").then_some(Json::Bool(true)),
            b'f' => self.take("false").then_some(Json::Bool(false)),
            b'"' => self.string().map(Json::Text),
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.space();
                    if self.take("]") {
                        return Some(Json::List(items));
                    }
                    if !items.is_empty() && !self.take(",") {
                        return None;
                    }
                    items.push(self.value(depth + 1)?);
                }
            }
            b'{' => {
                self.at += 1;
                let mut pairs = Vec::new();
                loop {
                    self.space();
                    if self.take("}") {
                        return Some(Json::Object(pairs));
                    }
                    if !pairs.is_empty() && !self.take(",") {
                        return None;
                    }
                    self.space();
                    let key = self.string()?;
                    self.space();
                    if !self.take(":") {
                        return None;
                    }
                    pairs.push((key, self.value(depth + 1)?));
                }
            }
            _ => {
                let start = self.at;
                while self.bytes.get(self.at).is_some_and(|b| b.is_ascii_digit() || b"+-.eE".contains(b)) {
                    self.at += 1;
                }
                std::str::from_utf8(&self.bytes[start..self.at]).ok()?.parse().ok().map(Json::Number)
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let digits = std::str::from_utf8(self.bytes.get(self.at..self.at + 4)?).ok()?;
        self.at += 4;
        u32::from_str_radix(digits, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        if !self.take("\"") {
            return None;
        }
        let mut out: Vec<u8> = Vec::new();
        loop {
            let b = *self.bytes.get(self.at)?;
            self.at += 1;
            match b {
                b'"' => return Some(String::from_utf8_lossy(&out).into_owned()),
                b'\\' => {
                    let e = *self.bytes.get(self.at)?;
                    self.at += 1;
                    let c = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\x08',
                        b'f' => '\x0c',
                        b'u' => {
                            let mut code = self.hex4()?;
                            // Two halves of one character beyond U+FFFF.
                            if (0xD800..0xDC00).contains(&code) && self.take("\\u") {
                                let low = self.hex4()?;
                                code = 0x10000 + ((code - 0xD800) << 10) + (low.wrapping_sub(0xDC00) & 0x3FF);
                            }
                            char::from_u32(code).unwrap_or('\u{fffd}')
                        }
                        other => other as char, // `\"`, `\\`, `\/`
                    };
                    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                b => out.push(b),
            }
        }
    }
}

/// SID-09: what of `lsblk`'s answer the sidebar shows as «sin montar»:
/// what can be pulled out (`hotplug` or `rm`), holds a file system, is
/// mounted nowhere, is a partition or a whole disk, and is not among the
/// devices already shown as `mounted`. A disk's partitions come before the
/// disk. An answer that cannot be read gives nothing.
pub fn parse_lsblk(json: &str, mounted: &[String]) -> Vec<Unmounted> {
    fn walk(devices: &[Json], mounted: &[String], out: &mut Vec<Unmounted>) {
        for d in devices {
            walk(d.list("children"), mounted, out);
            let device = d.text("path");
            let pluggable = d.truth("hotplug") || d.truth("rm");
            let free = matches!(d.get("mountpoint"), None | Some(Json::Null));
            if !pluggable || d.text("fstype").is_empty() || !free || device.is_empty() || mounted.iter().any(|m| m == device) {
                continue;
            }
            if !matches!(d.text("type"), "part" | "disk") {
                continue;
            }
            let size = match d.get("size") {
                Some(Json::Number(n)) if *n > 0.0 => *n as u64,
                Some(Json::Text(s)) => s.parse().unwrap_or(0),
                _ => 0,
            };
            out.push(Unmounted {
                device: device.to_string(),
                label: d.text("label").to_string(),
                size,
            });
        }
    }
    let mut out = Vec::new();
    if let Some(root) = Json::parse(json) {
        walk(root.list("blockdevices"), mounted, &mut out);
    }
    out
}

/// SID-22: where `udisksctl mount` says it mounted the device
/// («Mounted /dev/sdb1 at /run/media/ana/FOTOS»; some versions end the
/// line with a full stop). `is_dir` says whether a folder is there.
pub fn mounted_at(stdout: &str, is_dir: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let line = stdout.trim();
    let place = line[line.find(" at ")? + 4..].trim();
    if is_dir(Path::new(place)) {
        return Some(PathBuf::from(place));
    }
    let place = place.strip_suffix('.')?;
    is_dir(Path::new(place)).then(|| PathBuf::from(place))
}

/// SID-22: the first line of `findmnt`'s answer, if it says anything.
pub fn first_mount(stdout: &str) -> Option<PathBuf> {
    stdout.lines().map(str::trim).find(|l| !l.is_empty()).map(PathBuf::from)
}

/// What `udisksctl` wrote when it failed, without the prefixes that mean
/// nothing to whoever reads it («Error unmounting /dev/sdb1:
/// GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: »).
pub fn reason(stderr: &str) -> String {
    let mut why = stderr.trim();
    if why.starts_with("Error ") {
        if let Some(at) = why.find(": ") {
            why = &why[at + 2..];
        }
    }
    if why.starts_with("GDBus.Error:") {
        if let Some(at) = why.find(' ') {
            why = &why[at + 1..];
        }
    }
    why.trim().to_string()
}

/// «No se pudo montar /dev/sdb1» and, on a second line, why.
fn failure(what: &'static str, device: &str, stderr: &str, lang: Lang) -> String {
    let said = format!("{} {device}", tr(lang, what));
    match reason(stderr) {
        why if why.is_empty() => said,
        why => format!("{said}:\n{why}"),
    }
}

/// Is the device one that is plugged in from outside (USB, a card), going
/// by what `/sys/class/block` (`sys_block`) says of the disk it is on: its
/// `removable` flag, or the bus it hangs from? An internal disk is never
/// powered off.
pub fn hotplug_in(sys_block: &Path, device: &Path) -> bool {
    let Some(name) = std::fs::canonicalize(device).ok().and_then(|d| d.file_name().map(|n| n.to_owned())) else {
        return false;
    };
    let Ok(mut sys) = std::fs::canonicalize(sys_block.join(name)) else {
        return false;
    };
    // A partition: the flag is the disk's.
    if sys.join("partition").exists() {
        if let Some(disk) = sys.parent() {
            sys = disk.to_owned();
        }
    }
    if std::fs::read_to_string(sys.join("removable")).is_ok_and(|flag| flag.trim() == "1") {
        return true;
    }
    let path = sys.to_string_lossy();
    ["/usb", "/mmc", "/firewire"].iter().any(|bus| path.contains(bus))
}

pub fn hotplug(device: &str) -> bool {
    cfg!(target_os = "linux") && hotplug_in(Path::new("/sys/class/block"), Path::new(device))
}

/// SID-08: does this mounted volume get an eject button? Not the system's
/// own; and under `/mnt`, where the internal disks of `fstab` usually are,
/// only what is plugged in from outside.
pub fn ejectable(disk: &Disk) -> bool {
    SUPPORTED && disk.mount.parent().is_some() && is_device(&disk.device) && (!disk.mount.starts_with("/mnt") || hotplug(&disk.device))
}

struct Output {
    ok: bool,
    stdout: String,
    stderr: String,
}

/// Runs a command and waits for it, `limit` at most (for ever with
/// `None`). `None` if it could not be started or did not end in time.
fn run(command: &Command, limit: Option<Duration>) -> Option<Output> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = std::process::Command::new(command.program)
        .args(&command.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    // Both are read while it runs: a full pipe would stop it for good.
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let stdout = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if limit.is_none_or(|l| started.elapsed() < l) => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let (stdout, stderr) = (stdout.join().unwrap_or_default(), stderr.join().unwrap_or_default());
    Some(Output {
        ok: status?.success(),
        stdout,
        stderr,
    })
}

fn unsupported(lang: Lang) -> String {
    tr(lang, "Montar y expulsar dispositivos no está disponible en este sistema.").to_string()
}

fn not_a_device(device: &str, lang: Lang) -> String {
    format!("«{device}» {}", tr(lang, "no es un dispositivo."))
}

/// SID-09: the partitions plugged in and not mounted, leaving out the
/// devices in `mounted`. It waits for `lsblk`, three seconds at most: call
/// it from another thread, and drop the answer if the sidebar was rebuilt
/// meanwhile. Nothing where there is no `lsblk`.
pub fn unmounted(mounted: &[String]) -> Vec<Unmounted> {
    if !SUPPORTED {
        return Vec::new();
    }
    match run(&lsblk_command(), Some(Duration::from_secs(3))) {
        Some(out) if out.ok => parse_lsblk(&out.stdout, mounted),
        _ => Vec::new(),
    }
}

/// SID-22: mounts a device and says where, for the panel to open it. It
/// waits for as long as mounting takes: call it from another thread.
pub fn mount(device: &str, lang: Lang) -> Result<PathBuf, String> {
    if !SUPPORTED {
        return Err(unsupported(lang));
    }
    if !is_device(device) {
        return Err(not_a_device(device, lang));
    }
    let out = run(&mount_command(device), None).ok_or_else(|| failure("No se pudo montar", device, "", lang))?;
    if !out.ok {
        return Err(failure("No se pudo montar", device, &out.stderr, lang));
    }
    mounted_at(&out.stdout, Path::is_dir)
        .or_else(|| {
            let found = run(&find_mount_command(device), Some(Duration::from_secs(2)))?;
            first_mount(&found.stdout).filter(|p| p.is_dir())
        })
        .ok_or_else(|| failure("No se pudo montar", device, "", lang))
}

/// SID-24: unmounts a device and, if that went well and it is plugged in
/// from outside, powers it off without waiting for it. It waits for the
/// unmounting, which writes what was pending first: call it from another
/// thread. Rebuilding the sidebar and leaving the folder is the window's.
pub fn eject(device: &str, lang: Lang) -> Result<(), String> {
    if !SUPPORTED {
        return Err(unsupported(lang));
    }
    if !is_device(device) {
        return Err(not_a_device(device, lang));
    }
    let out = run(&unmount_command(device), None).ok_or_else(|| failure("No se pudo expulsar", device, "", lang))?;
    if !out.ok {
        return Err(failure("No se pudo expulsar", device, &out.stderr, lang));
    }
    if hotplug(device) {
        let off = power_off_command(device);
        let child = std::process::Command::new(off.program)
            .args(&off.args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        // Nobody waits for the answer, but someone has to collect it.
        if let Ok(mut child) = child {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(c: &Command) -> String {
        format!("{} {}", c.program, c.args.join(" "))
    }

    /// What `lsblk -J -b -o PATH,LABEL,SIZE,MOUNTPOINT,FSTYPE,HOTPLUG,RM,TYPE` prints.
    const LSBLK: &str = r#"{
   "blockdevices": [
      {"path":"/dev/nvme0n1", "label":null, "size":512110190592, "mountpoint":null, "fstype":null, "hotplug":false, "rm":false, "type":"disk",
         "children": [
            {"path":"/dev/nvme0n1p1", "label":"EFI", "size":536870912, "mountpoint":"/boot", "fstype":"vfat", "hotplug":false, "rm":false, "type":"part"},
            {"path":"/dev/nvme0n1p2", "label":"datos internos", "size":511572271104, "mountpoint":null, "fstype":"ext4", "hotplug":false, "rm":false, "type":"part"}
         ]
      },
      {"path":"/dev/sdb", "label":null, "size":32010928128, "mountpoint":null, "fstype":null, "hotplug":true, "rm":true, "type":"disk",
         "children": [
            {"path":"/dev/sdb1", "label":"FOTOS de \"Ana\" ñ 😀", "size":29500000000, "mountpoint":null, "fstype":"exfat", "hotplug":true, "rm":true, "type":"part"},
            {"path":"/dev/sdb2", "label":null, "size":2510000000, "mountpoint":null, "fstype":"ext4", "hotplug":true, "rm":false, "type":"part"},
            {"path":"/dev/sdb3", "label":"montada", "size":1000, "mountpoint":"/run/media/ana/montada", "fstype":"ext4", "hotplug":true, "rm":true, "type":"part"},
            {"path":"/dev/sdb4", "label":"ya en la barra", "size":1000, "mountpoint":null, "fstype":"ext4", "hotplug":true, "rm":true, "type":"part"},
            {"path":"/dev/sdb5", "label":"sin formato", "size":1000, "mountpoint":null, "fstype":null, "hotplug":true, "rm":true, "type":"part"}
         ]
      },
      {"path":"/dev/sdc", "label":"INSTALADOR", "size":4000000000, "mountpoint":null, "fstype":"iso9660", "hotplug":false, "rm":true, "type":"disk"},
      {"path":"/dev/sr0", "label":"CD", "size":700000000, "mountpoint":null, "fstype":"udf", "hotplug":true, "rm":true, "type":"rom"},
      {"path":"/dev/mapper/cifrado", "label":"abierto", "size":1000, "mountpoint":null, "fstype":"ext4", "hotplug":true, "rm":true, "type":"crypt"}
   ]
}"#;

    #[test]
    fn sid_09_partitions_plugged_in_and_not_mounted() {
        assert_eq!(line(&lsblk_command()), "lsblk -J -b -o PATH,LABEL,SIZE,MOUNTPOINT,FSTYPE,HOTPLUG,RM,TYPE");
        let found = parse_lsblk(LSBLK, &["/dev/sdb4".to_string()]);
        let devices: Vec<&str> = found.iter().map(|u| u.device.as_str()).collect();
        // The partitions before their disk; nothing internal, mounted, already
        // shown, without a file system, or that is neither partition nor disk.
        assert_eq!(devices, ["/dev/sdb1", "/dev/sdb2", "/dev/sdc"]);
        assert_eq!(found[0].name(Lang::Es), "FOTOS de \"Ana\" ñ 😀");
        assert_eq!(found[1].name(Lang::Es), "Volumen de 2.5 GB");
        assert_eq!(found[1].name(Lang::En), "Volume of 2.5 GB");
        assert_eq!(found[1].tip(Lang::Es), "/dev/sdb2 · sin montar (clic para montar)");
        assert_eq!(
            found[2],
            Unmounted {
                device: "/dev/sdc".into(),
                label: "INSTALADOR".into(),
                size: 4_000_000_000
            }
        );
        // Older versions of lsblk wrote everything as text.
        let old = r#"{"blockdevices":[{"path":"/dev/sdd1","label":null,"size":"8000000000","mountpoint":null,"fstype":"vfat","hotplug":"1","rm":"0","type":"part"},
            {"path":"/dev/sde1","label":null,"size":"1","mountpoint":null,"fstype":"vfat","hotplug":"0","rm":"0","type":"part"}]}"#;
        assert_eq!(
            parse_lsblk(old, &[]),
            [Unmounted {
                device: "/dev/sdd1".into(),
                label: String::new(),
                size: 8_000_000_000
            }]
        );
        // An answer that is not what was expected shows nothing, and breaks nothing.
        for bad in [
            "",
            "lsblk: no encontrado",
            "{\"blockdevices\": [",
            "[1, 2]",
            "{\"blockdevices\": {\"path\": 3}}",
            "{} sobra",
        ] {
            assert_eq!(parse_lsblk(bad, &[]), [], "{bad}");
        }
        assert_eq!(parse_lsblk(&format!("{}1{}", "[".repeat(5000), "]".repeat(5000)), &[]), []);
    }

    #[test]
    fn sid_22_mounting() {
        assert_eq!(line(&mount_command("/dev/sdb1")), "udisksctl mount -b /dev/sdb1 --no-user-interaction");
        assert_eq!(line(&find_mount_command("/dev/sdb1")), "findmnt -n -o TARGET --source /dev/sdb1");
        // The device is one argument, whatever it has in it.
        assert_eq!(mount_command("/dev/disk/by-label/con espacio").args[2], "/dev/disk/by-label/con espacio");
        // Where udisksctl says it went, with and without the full stop.
        let there = |p: &Path| p == Path::new("/run/media/ana/FOTOS de Ana") || p == Path::new("/run/media/ana/v1.");
        assert_eq!(
            mounted_at("Mounted /dev/sdb1 at /run/media/ana/FOTOS de Ana\n", there),
            Some("/run/media/ana/FOTOS de Ana".into())
        );
        assert_eq!(
            mounted_at("Mounted /dev/sdb1 at /run/media/ana/FOTOS de Ana.\n", there),
            Some("/run/media/ana/FOTOS de Ana".into())
        );
        assert_eq!(
            mounted_at("Mounted /dev/sdb1 at /run/media/ana/v1.\n", there),
            Some("/run/media/ana/v1.".into())
        );
        assert_eq!(mounted_at("Mounted /dev/sdb1 at /no/esta\n", there), None);
        assert_eq!(mounted_at("otra cosa\n", there), None);
        // What findmnt says: the first line.
        assert_eq!(first_mount("/run/media/ana/FOTOS\n/mnt/otra\n"), Some("/run/media/ana/FOTOS".into()));
        assert_eq!(first_mount("\n"), None);
        // Nothing is run for what is not a device.
        assert!(is_device("/dev/sdb1") && is_device("/dev/mapper/datos"));
        for no in ["", "/dev/", "sdb1", "--help", "/dev/../etc/passwd", "/etc/passwd"] {
            assert!(!is_device(no), "{no}");
            assert!(mount(no, Lang::Es).is_err() && eject(no, Lang::Es).is_err());
        }
        if SUPPORTED {
            assert_eq!(mount("--help", Lang::Es), Err("«--help» no es un dispositivo.".to_string()));
        }
    }

    #[test]
    fn sid_24_ejecting() {
        assert_eq!(line(&unmount_command("/dev/sdb1")), "udisksctl unmount -b /dev/sdb1 --no-user-interaction");
        assert_eq!(line(&power_off_command("/dev/sdb1")), "udisksctl power-off -b /dev/sdb1 --no-user-interaction");
        // Why it could not be: what udisksctl says, without its prefixes.
        let busy = "Error unmounting /dev/sdb1: GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: Error unmounting /dev/sdb1: target is busy\n";
        assert_eq!(reason(busy), "Error unmounting /dev/sdb1: target is busy");
        assert_eq!(reason("  algo distinto \n"), "algo distinto");
        assert_eq!(
            failure("No se pudo expulsar", "/dev/sdb1", busy, Lang::Es),
            "No se pudo expulsar /dev/sdb1:\nError unmounting /dev/sdb1: target is busy"
        );
        assert_eq!(failure("No se pudo montar", "/dev/sdb1", "", Lang::En), "Could not mount /dev/sdb1");
    }

    /// Only what is plugged in from outside is powered off.
    #[cfg(unix)]
    #[test]
    fn sid_24_only_plug_in_disks_are_powered_off() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("luna-rs-devices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let root = {
            std::fs::create_dir_all(&root).unwrap();
            std::fs::canonicalize(&root).unwrap()
        };
        let (dev, class) = (root.join("dev"), root.join("class-block"));
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(&class).unwrap();
        // A disk as sysfs shows it: its folder under the bus, with one
        // partition inside; `class/block` has a link to each.
        let disk = |bus: &str, name: &str, removable: &str| {
            let at = root.join("devices").join(bus).join("block").join(name);
            let part = at.join(format!("{name}1"));
            std::fs::create_dir_all(&part).unwrap();
            std::fs::write(at.join("removable"), removable).unwrap();
            std::fs::write(part.join("partition"), "1\n").unwrap();
            for (n, target) in [(name.to_string(), &at), (format!("{name}1"), &part)] {
                symlink(target, class.join(&n)).unwrap();
                std::fs::write(dev.join(&n), "").unwrap();
            }
        };
        disk("pci0000/ata1", "sda", "0\n");
        disk("pci0000/ata2", "sdb", "1\n");
        disk("pci0000/bus-u/usb2/2-1", "sdc", "0\n");
        assert!(!hotplug_in(&class, &dev.join("sda")) && !hotplug_in(&class, &dev.join("sda1")));
        // Its own flag, read from the disk also for a partition.
        assert!(hotplug_in(&class, &dev.join("sdb")) && hotplug_in(&class, &dev.join("sdb1")));
        // The bus it hangs from.
        assert!(hotplug_in(&class, &dev.join("sdc1")));
        // By another name (`/dev/disk/by-label/…` is a link).
        symlink(dev.join("sdb1"), dev.join("por-etiqueta")).unwrap();
        assert!(hotplug_in(&class, &dev.join("por-etiqueta")));
        assert!(!hotplug_in(&class, &dev.join("no-existe")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sid_08_tips_and_eject_buttons() {
        let disk = |mount: &str, device: &str| Disk {
            name: String::new(),
            mount: PathBuf::from(mount),
            device: device.to_string(),
            total: 31_998_345_216,
            available: 1_240_000_000,
            removable: true,
        };
        assert_eq!(gb(31_998_345_216), "32.0 GB");
        assert_eq!(tip(&disk("/run/media/ana/FOTOS", "/dev/sdb1"), Lang::Es), "1.2 GB libres de 32.0 GB\n/dev/sdb1");
        assert_eq!(tip(&disk("/", "/dev/nvme0n1p2"), Lang::En), "1.2 GB free of 32.0 GB");
        // The system's own has no eject button; what is under /run/media has.
        assert!(!ejectable(&disk("/", "/dev/nvme0n1p2")));
        assert_eq!(ejectable(&disk("/run/media/ana/FOTOS", "/dev/sdb1")), SUPPORTED);
        assert!(!ejectable(&disk("/run/media/ana/FOTOS", "")));
        // Under /mnt, only what is plugged in: a device that is not there is not.
        assert!(!ejectable(&disk("/mnt/datos", "/dev/luna-no-existe")));
    }
}
