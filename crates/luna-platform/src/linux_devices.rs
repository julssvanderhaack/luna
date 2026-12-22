//! Unidades y expulsión en Linux con las herramientas del escritorio: `lsblk`, `findmnt` y
//! `udisksctl`. Todo se ejecuta sin consola ni interacción.

use crate::{disk_space, Drive, DriveKind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn run(program: &str, args: &[&str], limit: Option<Duration>) -> Option<(bool, String, String)> {
    use std::io::Read;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let out = child.stdout.take();
    let err = child.stderr.take();
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let out = read(out.map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = read(err.map(|p| Box::new(p) as Box<dyn Read + Send>));
    let started = Instant::now();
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
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    Some((status?.success(), stdout, stderr))
}

fn text<'a>(v: &'a serde_json::Value, key: &str) -> &'a str {
    v.get(key).and_then(serde_json::Value::as_str).unwrap_or("")
}

fn truth(v: &serde_json::Value, key: &str) -> bool {
    match v.get(key) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_u64().is_some_and(|n| n != 0),
        Some(serde_json::Value::String(s)) => s == "1" || s == "true",
        _ => false,
    }
}

fn size(v: &serde_json::Value) -> u64 {
    match v.get("size") {
        Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(serde_json::Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn kind_of(v: &serde_json::Value) -> DriveKind {
    let ty = text(v, "type");
    let fstype = text(v, "fstype").to_ascii_lowercase();
    if ty == "rom" || matches!(fstype.as_str(), "iso9660" | "udf") {
        return DriveKind::CdRom;
    }
    if matches!(fstype.as_str(), "nfs" | "nfs4" | "cifs" | "smb3" | "sshfs" | "fuse.sshfs" | "fuse.smbnetfs") {
        return DriveKind::Network;
    }
    if truth(v, "rm") || truth(v, "hotplug") {
        return DriveKind::Removable;
    }
    if ty == "ram" {
        return DriveKind::Ram;
    }
    DriveKind::Fixed
}

fn collect(v: &serde_json::Value, out: &mut Vec<Drive>, seen: &mut Vec<PathBuf>) {
    if let Some(children) = v.get("children").and_then(serde_json::Value::as_array) {
        for c in children {
            collect(c, out, seen);
        }
    }
    let mount = text(v, "mountpoint");
    if mount.is_empty() || mount == "[SWAP]" || !mount.starts_with('/') {
        return;
    }
    let root = PathBuf::from(mount);
    // Cada paquete snap de Ubuntu va en su propia imagen montada: no son discos de nadie.
    if root.starts_with("/snap") || root.starts_with("/var/lib/snapd") {
        return;
    }
    if seen.iter().any(|p| p == &root) {
        return;
    }
    let listed = size(v);
    let (free, total) = disk_space(&root).unwrap_or((0, listed));
    let total = if total == 0 { listed } else { total };
    let label = text(v, "label").to_string();
    seen.push(root.clone());
    out.push(Drive { root, label, kind: kind_of(v), total, free, filesystem: text(v, "fstype").to_string() });
}

fn from_lsblk() -> Option<Vec<Drive>> {
    let (ok, stdout, _) = run("lsblk", &["-J", "-b", "-o", "PATH,LABEL,SIZE,MOUNTPOINT,FSTYPE,HOTPLUG,RM,TYPE"], Some(Duration::from_secs(3)))?;
    if !ok {
        return None;
    }
    let json: serde_json::Value = serde_json::from_str(&stdout).ok()?;
    let devices = json.get("blockdevices")?.as_array()?;
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for d in devices {
        collect(d, &mut out, &mut seen);
    }
    Some(out)
}

pub fn drives() -> Vec<Drive> {
    let mut out = from_lsblk().unwrap_or_default();
    if out.is_empty() {
        let (free, total) = disk_space(Path::new("/")).unwrap_or_default();
        out.push(Drive {
            root: PathBuf::from("/"),
            label: String::new(),
            kind: DriveKind::Fixed,
            total,
            free,
            filesystem: String::new(),
        });
    }
    out.sort_by(|a, b| a.root.cmp(&b.root));
    out
}

fn reason(stderr: &str) -> String {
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

fn is_device(device: &str) -> bool {
    device.strip_prefix("/dev/").is_some_and(|rest| !rest.is_empty() && !rest.split('/').any(|p| p == ".."))
}

fn device_for(root: &Path) -> Option<String> {
    // Primero lo que lsblk dice del punto de montaje; si no, findmnt.
    if let Some((true, stdout, _)) = run("lsblk", &["-J", "-b", "-o", "PATH,MOUNTPOINT,TYPE"], Some(Duration::from_secs(3))) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
            fn search(v: &serde_json::Value, root: &Path) -> Option<String> {
                let mount = text(v, "mountpoint");
                let ty = text(v, "type");
                if !mount.is_empty() && Path::new(mount) == root && matches!(ty, "part" | "disk" | "rom" | "crypt" | "lvm") {
                    let p = text(v, "path");
                    if is_device(p) {
                        return Some(p.to_string());
                    }
                }
                v.get("children")
                    .and_then(serde_json::Value::as_array)
                    .and_then(|list| list.iter().find_map(|c| search(c, root)))
            }
            if let Some(list) = json.get("blockdevices").and_then(serde_json::Value::as_array) {
                if let Some(device) = list.iter().find_map(|d| search(d, root)) {
                    return Some(device);
                }
            }
        }
    }
    let target = root.to_string_lossy();
    let Some((ok, stdout, _)) = run("findmnt", &["-n", "-o", "SOURCE", "--target", &target], Some(Duration::from_secs(2))) else {
        return None;
    };
    if !ok {
        return None;
    }
    let line = stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    let device = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')).unwrap_or(line);
    is_device(device).then(|| device.to_string())
}

fn hotplug_in(sys_block: &Path, device: &Path) -> bool {
    let Some(name) = std::fs::canonicalize(device).ok().and_then(|d| d.file_name().map(|n| n.to_owned())) else {
        return false;
    };
    let Ok(mut sys) = std::fs::canonicalize(sys_block.join(name)) else {
        return false;
    };
    if sys.join("partition").exists() {
        if let Some(disk) = sys.parent() {
            sys = disk.to_owned();
        }
    }
    if std::fs::read_to_string(sys.join("removable")).is_ok_and(|f| f.trim() == "1") {
        return true;
    }
    let path = sys.to_string_lossy();
    ["/usb", "/mmc", "/firewire"].iter().any(|bus| path.contains(bus))
}

pub fn eject_drive(root: &Path) -> Result<(), String> {
    if !root.is_absolute() {
        return Err("La unidad no es una ruta válida.".into());
    }
    if root == Path::new("/") {
        return Err("No se puede expulsar el sistema en marcha.".into());
    }
    if !root.is_dir() {
        return Err(format!("La unidad «{}» no está montada.", root.display()));
    }
    let device = device_for(root).ok_or_else(|| format!("No se encontró el dispositivo de «{}».", root.display()))?;
    let (ok, stdout, stderr) = run("udisksctl", &["unmount", "-b", &device, "--no-user-interaction"], None)
        .ok_or_else(|| format!("No se pudo expulsar {device}"))?;
    if !ok {
        let why = reason(&stderr);
        let why = if why.is_empty() { "udisksctl no pudo desmontarlo".to_string() } else { why };
        return Err(format!("No se pudo expulsar {device}:\n{why}"));
    }
    let _ = stdout;
    if hotplug_in(Path::new("/sys/class/block"), Path::new(&device)) {
        if let Ok(mut child) = Command::new("udisksctl")
            .args(["power-off", "-b", &device, "--no-user-interaction"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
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

    #[test]
    fn reject_non_absolute_and_root() {
        assert!(eject_drive(Path::new("relativo")).is_err());
        assert!(eject_drive(Path::new("/")).is_err());
        assert!(!is_device("/dev/../etc/passwd"));
        assert!(!is_device("/dev/"));
        assert!(is_device("/dev/sda1"));
    }

    #[test]
    fn los_paquetes_snap_no_son_discos() {
        let v = |s: &str| -> serde_json::Value { serde_json::from_str(s).unwrap() };
        let (mut out, mut seen) = (Vec::new(), Vec::new());
        for mount in ["/snap/core22/3177", "/var/lib/snapd/snap/firefox/1", "/mnt/snap"] {
            collect(&v(&format!(r#"{{"type":"loop","fstype":"squashfs","size":1,"mountpoint":"{mount}"}}"#)), &mut out, &mut seen);
        }
        assert_eq!(out.iter().map(|d| d.root.as_path()).collect::<Vec<_>>(), [Path::new("/mnt/snap")]);
    }

    #[test]
    fn kinds_are_classified() {
        let v = |s: &str| -> serde_json::Value { serde_json::from_str(s).unwrap() };
        assert_eq!(kind_of(&v(r#"{"type":"part","rm":true}"#)), DriveKind::Removable);
        assert_eq!(kind_of(&v(r#"{"type":"rom"}"#)), DriveKind::CdRom);
        assert_eq!(kind_of(&v(r#"{"type":"disk","fstype":"cifs"}"#)), DriveKind::Network);
        assert_eq!(kind_of(&v(r#"{"type":"part","fstype":"ext4"}"#)), DriveKind::Fixed);
    }

    #[test]
    fn reason_removes_prefixes() {
        let busy = "Error unmounting /dev/sdb1: GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: Error unmounting /dev/sdb1: target is busy\n";
        assert_eq!(reason(busy), "Error unmounting /dev/sdb1: target is busy");
    }
}
