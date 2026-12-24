//! Los discos en Linux: cuáles hay, montados o no, lo dicen `lsblk` y lo que apunta udev; montarlos
//! y quitarlos se le pide a UDisks2 por D-Bus, como hacen los escritorios.

use crate::{disk_space, DiskError, Disks, Drive, DriveKind, Volume};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zbus::blocking::{proxy, Connection, Proxy};
use zbus::proxy::CacheProperties;
use zbus::zvariant::{OwnedObjectPath, Value};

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

fn text(v: &serde_json::Value, key: &str) -> String {
    v.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_string()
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

/// Un dispositivo, como lo cuenta `lsblk`.
struct Device {
    path: PathBuf,
    /// Su nombre en el núcleo (`sda1`, `dm-0`) y el del que lo contiene.
    name: String,
    parent: String,
    /// `8:1`: con ese número lo apunta udev.
    number: String,
    label: String,
    uuid: String,
    filesystem: String,
    ty: String,
    size: u64,
    removable: bool,
    mounts: Vec<String>,
}

/// Las versiones viejas de `lsblk` meten unos dispositivos dentro de otros; las de ahora dan una
/// lista. Quién contiene a quién lo dice siempre `pkname`.
fn flatten(v: &serde_json::Value, out: &mut Vec<Device>) {
    let list = |key: &str| v.get(key).and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    out.push(Device {
        path: PathBuf::from(text(v, "path")),
        name: text(v, "kname"),
        parent: text(v, "pkname"),
        number: text(v, "maj:min").trim().to_string(),
        label: text(v, "label"),
        uuid: text(v, "uuid"),
        filesystem: text(v, "fstype"),
        ty: text(v, "type"),
        size: size(v),
        removable: truth(v, "rm") || truth(v, "hotplug"),
        mounts: list("mountpoints").iter().filter_map(|m| m.as_str().map(String::from)).collect(),
    });
    for child in list("children") {
        flatten(&child, out);
    }
}

fn parse(json: &str) -> Option<Vec<Device>> {
    let json: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut out = Vec::new();
    for d in json.get("blockdevices")?.as_array()? {
        flatten(d, &mut out);
    }
    Some(out)
}

fn devices() -> Option<Vec<Device>> {
    const COLUMNS: &str = "PATH,KNAME,PKNAME,MAJ:MIN,LABEL,UUID,SIZE,MOUNTPOINTS,FSTYPE,HOTPLUG,RM,TYPE";
    let (ok, stdout, _) = run("lsblk", &["-J", "-b", "-o", COLUMNS], Some(Duration::from_secs(3)))?;
    ok.then(|| parse(&stdout)).flatten()
}

fn kind_of(all: &[Device], d: &Device) -> DriveKind {
    let filesystem = d.filesystem.to_ascii_lowercase();
    if d.ty == "rom" || matches!(filesystem.as_str(), "iso9660" | "udf") {
        return DriveKind::CdRom;
    }
    if matches!(filesystem.as_str(), "nfs" | "nfs4" | "cifs" | "smb3" | "sshfs" | "fuse.sshfs" | "fuse.smbnetfs") {
        return DriveKind::Network;
    }
    // Lo cifrado no dice si se puede quitar: lo dice el disco en el que está.
    let above = std::iter::successors(Some(d), |d| all.iter().find(|x| !x.name.is_empty() && x.name == d.parent));
    if above.take(8).any(|d| d.removable) {
        return DriveKind::Removable;
    }
    if d.ty == "ram" {
        return DriveKind::Ram;
    }
    DriveKind::Fixed
}

/// Los sitios del propio sistema (el arranque, sus registros, los paquetes snap…) no son discos en
/// los que alguien guarde cosas.
fn is_system(mount: &Path) -> bool {
    const DIRS: [&str; 9] = ["/boot", "/efi", "/etc", "/gnu", "/nix", "/snap", "/tmp", "/usr", "/var"];
    DIRS.iter().any(|d| mount.starts_with(d)) || (mount.starts_with("/run") && !mount.starts_with("/run/media"))
}

/// Un disco puede estar montado en varios sitios (los subvolúmenes de btrfs): el más de arriba.
fn main_mount(mounts: &[String]) -> Option<PathBuf> {
    let paths = mounts.iter().map(PathBuf::from);
    paths.filter(|m| m.is_absolute() && !is_system(m)).min_by_key(|m| m.components().count())
}

/// Reparte los dispositivos entre los montados y los que se pueden montar. `udev` da lo que hay
/// apuntado de cada uno, por su número.
fn sort_out(all: &[Device], udev: &dyn Fn(&str) -> String) -> Disks {
    let mut out = Disks::default();
    for d in all {
        if let Some(root) = main_mount(&d.mounts) {
            if out.mounted.iter().any(|x| x.root == root) {
                continue;
            }
            let (free, total) = disk_space(&root).unwrap_or_default();
            let total = if total == 0 { d.size } else { total };
            out.mounted.push(Drive { root, label: d.label.clone(), kind: kind_of(all, d), total, free, filesystem: d.filesystem.clone() });
            continue;
        }
        // Los que tienen algo dentro (particiones, un cifrado ya abierto) o están en uso.
        if !d.mounts.is_empty() || all.iter().any(|x| !x.parent.is_empty() && x.parent == d.name) {
            continue;
        }
        // En btrfs varios discos pueden ser uno solo.
        let same = |x: &Device| x.path != d.path && x.uuid == d.uuid;
        if d.filesystem == "btrfs" && all.iter().any(|x| same(x) && (!x.mounts.is_empty() || out.unmounted.iter().any(|v| v.device == x.path))) {
            continue;
        }
        let notes = udev(&d.number);
        let says = |what: &str| notes.lines().any(|l| l.strip_prefix("E:") == Some(what));
        let locked = says("ID_FS_USAGE=crypto");
        // Lo que el escritorio no debe enseñar: el arranque, la recuperación de Windows…
        if says("UDISKS_IGNORE=1") || !(locked || says("ID_FS_USAGE=filesystem")) {
            continue;
        }
        out.unmounted.push(Volume { device: d.path.clone(), label: d.label.clone(), kind: kind_of(all, d), total: d.size, locked });
    }
    out.mounted.sort_by(|a, b| a.root.cmp(&b.root));
    out.unmounted.sort_by(|a, b| a.device.cmp(&b.device));
    out
}

pub fn disks() -> Disks {
    let udev = |number: &str| std::fs::read_to_string(Path::new("/run/udev/data").join(format!("b{number}"))).unwrap_or_default();
    let mut out = devices().map(|all| sort_out(&all, &udev)).unwrap_or_default();
    if out.mounted.is_empty() {
        let (free, total) = disk_space(Path::new("/")).unwrap_or_default();
        let root = PathBuf::from("/");
        out.mounted.push(Drive { root, label: String::new(), kind: DriveKind::Fixed, total, free, filesystem: String::new() });
    }
    out
}

/// Lo que dice un error de UDisks2, sin repetir de quién es.
fn reason(message: &str) -> String {
    let why = message.trim();
    let why = why.strip_prefix("Error ").and_then(|w| w.split_once(": ")).map_or(why, |w| w.1);
    why.trim().to_string()
}

fn explain(e: zbus::Error) -> DiskError {
    let zbus::Error::MethodError(name, text, _) = &e else { return DiskError::Failed(e.to_string()) };
    let text = reason(text.as_deref().unwrap_or_default());
    DiskError::Failed(match name.as_str().rsplit('.').next().unwrap_or_default() {
        "Cancelled" | "NotAuthorizedDismissed" => return DiskError::Cancelled,
        "NotAuthorized" | "NotAuthorizedCanObtain" => "No tienes permiso para hacerlo.".into(),
        "DeviceBusy" => "Hay un programa que lo está usando. Ciérralo y vuelve a intentarlo.".into(),
        "ServiceUnknown" => "Hace falta tener instalado «udisks2».".into(),
        _ if text.contains("ncorrect passphrase") || text.contains("Operation not permitted") => "La contraseña no es correcta.".into(),
        _ if text.starts_with("wrong fs type") => "No se puede leer. O falta lo necesario para su formato, o no se cerró bien: Windows, con el inicio rápido, lo deja a medias.".into(),
        _ if text.is_empty() => name.to_string(),
        _ => text,
    })
}

type Options = HashMap<&'static str, Value<'static>>;

/// UDisks2, el servicio que monta discos sin ser administrador. Si algo necesita permiso, lo pide
/// el escritorio con su ventana.
struct Udisks(Connection);

impl Udisks {
    fn new() -> Result<Udisks, DiskError> {
        Connection::system().map(Udisks).map_err(explain)
    }

    fn at(&self, object: &str, interface: &str) -> zbus::Result<Proxy<'static>> {
        proxy::Builder::new(&self.0)
            .destination("org.freedesktop.UDisks2")?
            .path(object.to_owned())?
            .interface(format!("org.freedesktop.UDisks2.{interface}"))?
            .cache_properties(CacheProperties::No)
            .build()
    }

    /// Pide algo que no lleva más que las opciones de siempre.
    fn ask(&self, object: &str, interface: &str, what: &str) -> zbus::Result<()> {
        self.at(object, interface)?.call(what, &Options::new())
    }

    /// El objeto de un dispositivo (`/dev/sdb1`).
    fn object(&self, device: &Path) -> Result<OwnedObjectPath, DiskError> {
        let spec = Options::from([("path", Value::from(device.to_string_lossy().into_owned()))]);
        let find = || -> zbus::Result<Vec<OwnedObjectPath>> { self.at("/org/freedesktop/UDisks2/Manager", "Manager")?.call("ResolveDevice", &(spec, Options::new())) };
        find().map_err(explain)?.into_iter().next().ok_or_else(|| DiskError::Failed(format!("Ya no está «{}».", device.display())))
    }

    /// Monta `device` y da la carpeta. Si está cifrado, `secret` lo abre y se monta lo de dentro.
    fn mount(&self, device: &Path, secret: Option<&str>) -> Result<PathBuf, DiskError> {
        let mut object = self.object(device)?;
        if let Some(secret) = secret {
            let open = || self.at(&object, "Encrypted")?.call("Unlock", &(secret, Options::new()));
            object = open().map_err(explain)?;
        }
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            let mount = || -> zbus::Result<String> { self.at(&object, "Filesystem")?.call("Mount", &Options::new()) };
            let e = match mount() {
                Ok(path) => return Ok(PathBuf::from(path)),
                Err(e) => e,
            };
            let why = if let zbus::Error::MethodError(name, ..) = &e { name.to_string() } else { String::new() };
            // Se ha adelantado otro programa.
            if why.ends_with(".AlreadyMounted") {
                if let Some(path) = self.mounted_at(&object) {
                    return Ok(path);
                }
            }
            if ![".UnknownMethod", ".UnknownInterface", ".UnknownObject"].iter().any(|x| why.ends_with(x)) {
                return Err(explain(e));
            }
            // Lo de dentro de un cifrado recién abierto tarda un momento en aparecer.
            if secret.is_none() || Instant::now() > limit {
                return Err(DiskError::Failed("No tiene archivos que Luna pueda enseñar.".into()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn mounted_at(&self, object: &str) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let all: Vec<Vec<u8>> = self.at(object, "Filesystem").ok()?.get_property("MountPoints").ok()?;
        let mut path = all.into_iter().next()?;
        path.truncate(path.iter().position(|b| *b == 0).unwrap_or(path.len()));
        Some(std::ffi::OsString::from_vec(path).into())
    }

    /// Desmonta `device`, vuelve a cerrar el cifrado en el que esté y suelta el disco, si es de los
    /// que se quitan. Dice si ya se puede desenchufar. `built_in`: va dentro del equipo.
    fn eject(&self, device: &Path, built_in: bool) -> Result<bool, DiskError> {
        let mut object = self.object(device)?;
        self.ask(&object, "Filesystem", "Unmount").map_err(explain)?;
        let other = |object: &str, what: &str| {
            let found: OwnedObjectPath = self.at(object, "Block").ok()?.get_property(what).ok()?;
            (found.as_str() != "/").then_some(found)
        };
        if let Some(container) = other(&object, "CryptoBackingDevice") {
            self.ask(&container, "Encrypted", "Lock").map_err(explain)?;
            object = container;
        }
        let Some(disk) = other(&object, "Drive") else { return Ok(false) };
        let is = |what: &str| self.at(&disk, "Drive").and_then(|d| d.get_property::<bool>(what)).unwrap_or(false);
        if !is("Removable") {
            return Ok(false);
        }
        // Un lector de tarjetas de dentro del equipo no se apaga: no volvería hasta reiniciar.
        let off = if is("CanPowerOff") && !built_in { "PowerOff" } else { "Eject" };
        // Si tiene otra partición montada, no se deja.
        Ok(self.ask(&disk, "Drive", off).is_ok())
    }
}

/// ¿Va dentro del equipo? Lo dice el USB en el que está, si es por USB.
fn is_built_in(sys: &Path) -> bool {
    // El `removable` de un disco es un número: el que vale es el del USB.
    let says = |d: &Path| std::fs::read_to_string(d.join("removable")).ok().filter(|s| s.trim().parse::<u8>().is_err());
    sys.ancestors().find_map(says).is_some_and(|s| s.trim() == "fixed")
}

fn device_for(root: &Path) -> Option<PathBuf> {
    // Primero, lo que dice lsblk; si no lo sabe, findmnt.
    if let Some(d) = devices().and_then(|all| all.into_iter().find(|d| d.mounts.iter().any(|m| Path::new(m) == root))) {
        return Some(d.path);
    }
    let target = root.to_string_lossy();
    let (ok, stdout, _) = run("findmnt", &["-n", "-o", "SOURCE", "--target", &target], Some(Duration::from_secs(2)))?;
    let device = stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    (ok && device.starts_with("/dev/")).then(|| PathBuf::from(device))
}

pub fn mount_volume(device: &Path, secret: Option<&str>) -> Result<PathBuf, DiskError> {
    Udisks::new()?.mount(device, secret)
}

pub fn eject_drive(root: &Path) -> Result<bool, DiskError> {
    let fail = |why: String| Err(DiskError::Failed(why));
    if !root.is_absolute() {
        return fail("La unidad no es una ruta válida.".into());
    }
    if root == Path::new("/") {
        return fail("No se puede expulsar el sistema en marcha.".into());
    }
    let Some(device) = device_for(root) else { return fail(format!("No se encontró el dispositivo de «{}».", root.display())) };
    let sys = std::fs::canonicalize(&device).ok().and_then(|d| std::fs::canonicalize(Path::new("/sys/class/block").join(d.file_name()?)).ok());
    Udisks::new()?.eject(&device, sys.is_some_and(|s| is_built_in(&s)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// Un `lsblk` con de todo: el sistema en btrfs dentro de un cifrado, Windows en otro disco y un
    /// USB con una partición cifrada.
    const DISKS: &str = r#"{"blockdevices":[
        {"path":"/dev/sda","kname":"sda","pkname":null,"maj:min":"8:0","size":500,"mountpoints":[],"rm":false,"type":"disk"},
        {"path":"/dev/sda1","kname":"sda1","pkname":"sda","maj:min":"8:1","size":2,"mountpoints":["/boot"],"fstype":"vfat","type":"part"},
        {"path":"/dev/sda2","kname":"sda2","pkname":"sda","maj:min":"8:2","size":498,"mountpoints":[],"fstype":"crypto_LUKS","type":"part"},
        {"path":"/dev/mapper/root","kname":"dm-0","pkname":"sda2","maj:min":"253:0","size":498,"mountpoints":["/home","/var/log","/"],"fstype":"btrfs","type":"crypt"},
        {"path":"/dev/zram0","kname":"zram0","maj:min":"252:0","size":8,"mountpoints":["[SWAP]"],"fstype":"swap","type":"disk"},
        {"path":"/dev/nvme0n1","kname":"nvme0n1","pkname":null,"maj:min":"259:0","size":1000,"mountpoints":[null],"type":"disk","children":[
            {"path":"/dev/nvme0n1p1","kname":"nvme0n1p1","pkname":"nvme0n1","maj:min":"259:1","size":1,"mountpoints":[null],"fstype":"vfat","type":"part"},
            {"path":"/dev/nvme0n1p2","kname":"nvme0n1p2","pkname":"nvme0n1","maj:min":"259:2","size":999,"label":"Windows","mountpoints":[null],"fstype":"ntfs","type":"part"}]},
        {"path":"/dev/sdb","kname":"sdb","pkname":null,"maj:min":"8:16","size":"64","mountpoints":[],"rm":"1","type":"disk"},
        {"path":"/dev/sdb1","kname":"sdb1","pkname":"sdb","maj:min":"8:17","size":"60","label":"FOTOS","mountpoints":["/run/media/ana/FOTOS"],"fstype":"exfat","type":"part"},
        {"path":"/dev/sdb2","kname":"sdb2","pkname":"sdb","maj:min":"8:18","size":"4","mountpoints":[],"fstype":"crypto_LUKS","type":"part"},
        {"path":"/dev/sdc","kname":"sdc","pkname":null,"maj:min":"8:32","size":0,"mountpoints":[],"rm":true,"type":"disk"}]}"#;

    fn udev(number: &str) -> String {
        match number {
            "8:1" | "259:1" => "E:ID_FS_USAGE=filesystem\nE:UDISKS_IGNORE=1\n",
            "8:2" | "8:18" => "E:ID_FS_USAGE=crypto\n",
            "8:17" | "253:0" | "259:2" | "9:0" | "9:1" => "S:disk/by-uuid/x\nE:ID_FS_USAGE=filesystem\n",
            "252:0" => "E:ID_FS_USAGE=other\nE:UDISKS_IGNORE=1\n",
            _ => "",
        }
        .into()
    }

    fn sorted(json: &str) -> Disks {
        sort_out(&parse(json).unwrap(), &udev)
    }

    #[test]
    fn montados_y_sin_montar() {
        let d = sorted(DISKS);
        let mounted: Vec<_> = d.mounted.iter().map(|d| (d.root.to_str().unwrap(), d.label.as_str(), d.kind)).collect();
        assert_eq!(mounted, [("/", "", DriveKind::Fixed), ("/run/media/ana/FOTOS", "FOTOS", DriveKind::Removable)], "ni /boot ni los subvolúmenes");
        let v = |device: &str, label: &str, kind, total, locked| Volume { device: device.into(), label: label.into(), kind, total, locked };
        assert_eq!(d.unmounted, [v("/dev/nvme0n1p2", "Windows", DriveKind::Fixed, 999, false), v("/dev/sdb2", "", DriveKind::Removable, 4, true)]);
    }

    #[test]
    fn lo_del_sistema_no_son_discos() {
        let at = |mounts: &str| sorted(&format!(r#"{{"blockdevices":[{{"path":"/dev/x","kname":"x","type":"loop","fstype":"squashfs","size":1,"mountpoints":[{mounts}]}}]}}"#));
        for system in ["/snap/core22/3177", "/var/lib/snapd/snap/firefox/1", "/boot/efi", "/run/timeshift/1/backup"] {
            let d = at(&format!("\"{system}\""));
            assert!(d.mounted.is_empty() && d.unmounted.is_empty(), "{system}");
        }
        assert_eq!(at("\"/mnt/snap\"").mounted[0].root, Path::new("/mnt/snap"));
        // Una partición solo para /home, y un disco montado en dos sitios.
        assert_eq!(at("\"/home\"").mounted[0].root, Path::new("/home"));
        assert_eq!(at("\"/srv/web/datos\",\"/mnt/datos\"").mounted[0].root, Path::new("/mnt/datos"));
    }

    /// Los discos de un mismo btrfs llevan el mismo identificador: es uno solo.
    #[test]
    fn un_btrfs_de_varios_discos() {
        let with = |mount: &str| {
            sorted(&format!(
                r#"{{"blockdevices":[
                {{"path":"/dev/sdx","kname":"sdx","maj:min":"9:0","uuid":"u","fstype":"btrfs","size":1,"type":"disk","mountpoints":[{mount}]}},
                {{"path":"/dev/sdy","kname":"sdy","maj:min":"9:1","uuid":"u","fstype":"btrfs","size":1,"type":"disk","mountpoints":[]}}]}}"#
            ))
        };
        let d = with("\"/mnt/datos\"");
        assert_eq!((d.mounted.len(), d.unmounted.len()), (1, 0));
        let d = with("");
        assert_eq!((d.mounted.len(), d.unmounted.len()), (0, 1));
    }

    #[test]
    fn kinds_are_classified() {
        let kind = |json: &str| {
            let all = parse(&format!(r#"{{"blockdevices":[{json}]}}"#)).unwrap();
            kind_of(&all, all.last().unwrap())
        };
        assert_eq!(kind(r#"{"type":"part","rm":true}"#), DriveKind::Removable);
        assert_eq!(kind(r#"{"type":"rom"}"#), DriveKind::CdRom);
        assert_eq!(kind(r#"{"type":"disk","fstype":"cifs"}"#), DriveKind::Network);
        assert_eq!(kind(r#"{"type":"part","fstype":"ext4"}"#), DriveKind::Fixed);
        // Dentro de un USB cifrado.
        assert_eq!(kind(r#"{"kname":"sdb","type":"disk","hotplug":true},{"kname":"dm-1","pkname":"sdb","type":"crypt"}"#), DriveKind::Removable);
    }

    #[test]
    fn lo_soldado_no_se_apaga() {
        let tmp = std::env::temp_dir().join(format!("luna-usb-{}", std::process::id()));
        let write = |at: &str, says: &str| {
            std::fs::create_dir_all(tmp.join(at)).unwrap();
            std::fs::write(tmp.join(at).join("removable"), says).unwrap();
        };
        // Un lector soldado y un lápiz enchufado a un concentrador soldado.
        write("usb1/1-1", "fixed\n");
        write("usb1/1-1/host/sdb", "1\n");
        write("usb1/1-1/1-1.2", "removable\n");
        write("usb1/1-1/1-1.2/host/sdc", "1\n");
        std::fs::create_dir_all(tmp.join("usb1/1-1/host/sdb/sdb1")).unwrap();
        assert!(is_built_in(&tmp.join("usb1/1-1/host/sdb/sdb1")));
        assert!(!is_built_in(&tmp.join("usb1/1-1/1-1.2/host/sdc")));
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn reject_non_absolute_and_root() {
        assert!(eject_drive(Path::new("relativo")).is_err());
        assert!(eject_drive(Path::new("/")).is_err());
    }

    #[test]
    fn reason_removes_prefixes() {
        assert_eq!(reason("Error unmounting /dev/sdb1: target is busy\n"), "target is busy");
        assert_eq!(reason("Otra cosa"), "Otra cosa");
    }

    /// Un UDisks2 de mentira, al otro lado de la conexión, que apunta lo que se le pide.
    mod fake {
        use super::*;
        use zbus::fdo;
        use zbus::zvariant::ObjectPath;

        pub type Log = Arc<Mutex<Vec<String>>>;
        type Args = HashMap<String, zbus::zvariant::OwnedValue>;
        pub const AT: &str = "/org/freedesktop/UDisks2/block_devices";

        #[derive(Debug, zbus::DBusError)]
        #[zbus(prefix = "org.freedesktop.UDisks2.Error")]
        pub enum Refused {
            #[zbus(error)]
            ZBus(zbus::Error),
            Failed(String),
            DeviceBusy(String),
            NotAuthorizedDismissed(String),
            AlreadyMounted(String),
        }

        fn object(path: &str) -> OwnedObjectPath {
            ObjectPath::try_from(path.to_owned()).unwrap().into()
        }

        pub struct Manager;
        #[zbus::interface(name = "org.freedesktop.UDisks2.Manager")]
        impl Manager {
            fn resolve_device(&self, spec: Args, _options: Args) -> Vec<OwnedObjectPath> {
                let device = String::try_from(spec["path"].try_clone().unwrap()).unwrap();
                let known = ["usb", "cifrado", "ocupado", "sin_permiso", "montado"];
                known.iter().filter(|k| device == format!("/dev/{k}")).map(|k| object(&format!("{AT}/{k}"))).collect()
            }
        }

        pub struct Block(pub &'static str, pub &'static str);
        #[zbus::interface(name = "org.freedesktop.UDisks2.Block")]
        impl Block {
            #[zbus(property)]
            fn crypto_backing_device(&self) -> OwnedObjectPath {
                object(self.0)
            }
            #[zbus(property)]
            fn drive(&self) -> OwnedObjectPath {
                object(self.1)
            }
        }

        pub struct Filesystem(pub &'static str, pub Log);
        #[zbus::interface(name = "org.freedesktop.UDisks2.Filesystem")]
        impl Filesystem {
            fn mount(&self, _options: Args) -> Result<String, Refused> {
                self.1.lock().unwrap().push(format!("montar {}", self.0));
                match self.0 {
                    "sin_permiso" => Err(Refused::NotAuthorizedDismissed("Not authorized".into())),
                    "montado" => Err(Refused::AlreadyMounted("Device is already mounted".into())),
                    name => Ok(format!("/run/media/ana/{name}")),
                }
            }
            fn unmount(&self, _options: Args) -> Result<(), Refused> {
                self.1.lock().unwrap().push(format!("desmontar {}", self.0));
                if self.0 == "ocupado" { Err(Refused::DeviceBusy("Error unmounting /dev/ocupado: target is busy".into())) } else { Ok(()) }
            }
            #[zbus(property)]
            fn mount_points(&self) -> Vec<Vec<u8>> {
                vec![format!("/media/{} ñ\0", self.0).into_bytes()]
            }
        }

        pub struct Encrypted(pub Log);
        #[zbus::interface(name = "org.freedesktop.UDisks2.Encrypted")]
        impl Encrypted {
            async fn unlock(&self, secret: String, _options: Args, #[zbus(object_server)] server: &zbus::ObjectServer) -> Result<OwnedObjectPath, Refused> {
                if secret != "sésamo" {
                    return Err(Refused::Failed("Error unlocking /dev/cifrado: Failed to activate device: Operation not permitted".into()));
                }
                self.0.lock().unwrap().push("abrir".into());
                // Lo de dentro aparece un poco después, como en un disco de verdad.
                let (server, log) = (server.clone(), self.0.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(250));
                    let inside = format!("{AT}/dentro");
                    zbus::block_on(async {
                        server.at(inside.as_str(), Block("/org/freedesktop/UDisks2/block_devices/cifrado", "/")).await.unwrap();
                        server.at(inside.as_str(), Filesystem("dentro", log)).await.unwrap();
                    });
                });
                Ok(object(&format!("{AT}/dentro")))
            }
            fn lock(&self, _options: Args) {
                self.0.lock().unwrap().push("cerrar".into());
            }
        }

        pub struct Drive(pub Log);
        #[zbus::interface(name = "org.freedesktop.UDisks2.Drive")]
        impl Drive {
            fn power_off(&self, _options: Args) -> fdo::Result<()> {
                self.0.lock().unwrap().push("apagar".into());
                Ok(())
            }
            fn eject(&self, _options: Args) -> fdo::Result<()> {
                self.0.lock().unwrap().push("sacar".into());
                Ok(())
            }
            #[zbus(property)]
            fn removable(&self) -> bool {
                true
            }
            #[zbus(property)]
            fn can_power_off(&self) -> bool {
                true
            }
        }
    }

    fn pretend() -> (Udisks, Connection, fake::Log) {
        use zbus::blocking::connection::Builder;
        const DISK: &str = "/org/freedesktop/UDisks2/drives/lapiz";
        let log = fake::Log::default();
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        let l = log.clone();
        let server = std::thread::spawn(move || {
            let mut b = Builder::async_io_unix_stream(theirs).server(zbus::Guid::generate()).unwrap().p2p();
            b = b.serve_at("/org/freedesktop/UDisks2/Manager", fake::Manager).unwrap();
            for name in ["usb", "ocupado", "sin_permiso", "montado"] {
                let at = format!("{}/{name}", fake::AT);
                b = b.serve_at(at.clone(), fake::Block("/", DISK)).unwrap().serve_at(at, fake::Filesystem(name, l.clone())).unwrap();
            }
            let at = format!("{}/cifrado", fake::AT);
            b = b.serve_at(at.clone(), fake::Block("/", DISK)).unwrap().serve_at(at, fake::Encrypted(l.clone())).unwrap();
            b.serve_at(DISK, fake::Drive(l)).unwrap().build().unwrap()
        });
        let client = Builder::async_io_unix_stream(ours).p2p().build().unwrap();
        (Udisks(client), server.join().unwrap(), log)
    }

    #[test]
    fn monta_y_quita() {
        let (u, _server, log) = pretend();
        let told = || std::mem::take(&mut *log.lock().unwrap());
        assert_eq!(u.mount(Path::new("/dev/usb"), None), Ok("/run/media/ana/usb".into()));
        assert_eq!(u.eject(Path::new("/dev/usb"), false), Ok(true));
        assert_eq!(told(), ["montar usb", "desmontar usb", "apagar"]);
        // El lector de tarjetas de dentro del equipo suelta la tarjeta, pero no se apaga.
        assert_eq!(u.eject(Path::new("/dev/usb"), true), Ok(true));
        assert_eq!(told(), ["desmontar usb", "sacar"]);
        // Con algo abierto no se toca nada más.
        assert!(matches!(u.eject(Path::new("/dev/ocupado"), false), Err(DiskError::Failed(why)) if why.contains("lo está usando")));
        assert_eq!(told(), ["desmontar ocupado"]);
        // Cerrar la ventana del permiso no es un fallo; que ya lo haya montado otro, tampoco.
        assert_eq!(u.mount(Path::new("/dev/sin_permiso"), None), Err(DiskError::Cancelled));
        assert_eq!(u.mount(Path::new("/dev/montado"), None), Ok("/media/montado ñ".into()));
        assert!(matches!(u.mount(Path::new("/dev/quitado"), None), Err(DiskError::Failed(_))));
    }

    #[test]
    fn abre_y_cierra_lo_cifrado() {
        let (u, _server, log) = pretend();
        let disk = Path::new("/dev/cifrado");
        assert_eq!(u.mount(disk, Some("otra")), Err(DiskError::Failed("La contraseña no es correcta.".into())));
        assert_eq!(u.mount(disk, Some("sésamo")), Ok("/run/media/ana/dentro".into()));
        assert_eq!(*log.lock().unwrap(), ["abrir", "montar dentro"]);
    }
}
