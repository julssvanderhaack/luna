//! De quién es un archivo, qué puede hacer cada cuál con él y si viene de Internet (la hoja
//! «Permisos» de Propiedades, WIN32-32). Solo se mira: cambiar los permisos se deja a Windows.

use std::path::Path;

/// Lo que alguien puede hacer con un archivo, o con una carpeta.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Access {
    pub who: String,
    pub read: bool,
    pub write: bool,
    /// Ejecutarlo; una carpeta, pasar por ella.
    pub run: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rights {
    pub owner: String,
    /// Lo que puede hacer cada cual, en el orden de Windows.
    pub list: Vec<Access>,
    /// Lo que puede hacer, en total, quien usa Luna.
    pub mine: Access,
}

/// Lo que dice Windows de un archivo, si su disco guarda permisos y se dejan ver. Puede tardar, si
/// hay que preguntar a otro equipo cómo se llama alguien.
pub fn rights(path: &Path) -> Option<Rights> {
    imp::rights(path)
}

/// La marca que Windows pone a lo que viene de Internet (WIN32-08).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebMark {
    /// 3, Internet; 4, un sitio no recomendado.
    pub zone: u8,
    /// De dónde se descargó, si lo dice.
    pub from: String,
}

/// La marca de un archivo, si la lleva y Windows le hace caso.
pub fn web_mark(path: &Path) -> Option<WebMark> {
    let text = std::fs::read(stream(path)).ok().filter(|b| b.len() < 64 * 1024)?;
    parse_mark(&String::from_utf8_lossy(&text))
}

fn parse_mark(text: &str) -> Option<WebMark> {
    let get = |key: &str| text.lines().find_map(|l| l.trim().split_once('=').filter(|(k, _)| k.trim().eq_ignore_ascii_case(key)).map(|(_, v)| v.trim().to_string()));
    let zone = get("ZoneId")?.parse().ok().filter(|z| *z >= 3)?;
    // Los navegadores en privado dejan una dirección vacía: «about:internet».
    let from = ["HostUrl", "ReferrerUrl"].into_iter().filter_map(get).find(|u| u.contains("://"));
    Some(WebMark { zone, from: from.unwrap_or_default() })
}

/// Quita la marca: Windows deja de avisar al abrirlo. No cambia la fecha del archivo.
pub fn remove_web_mark(path: &Path) -> std::io::Result<()> {
    let when = std::fs::metadata(crate::long_path(path)).and_then(|m| m.modified());
    imp::delete(&stream(path))?;
    if let (Ok(t), Ok(f)) = (when, std::fs::OpenOptions::new().write(true).open(crate::long_path(path))) {
        let _ = f.set_modified(t);
    }
    Ok(())
}

/// Donde va la marca: un flujo aparte del mismo archivo.
fn stream(path: &Path) -> std::path::PathBuf {
    let mut s = crate::long_path(path).into_os_string();
    s.push(":Zone.Identifier");
    s.into()
}

/// Las propiedades de Windows, por la hoja «Seguridad».
pub fn show_security(path: &Path) {
    imp::show_security(path);
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::win::{from_wide_buf, pcw, wide, werr};
    use std::ffi::c_void;
    use windows::core::{w, BOOL, PWSTR};
    use windows::Win32::Foundation::*;
    use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows::Win32::Security::*;
    use windows::Win32::Storage::FileSystem::*;
    use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE};
    use windows::Win32::System::SystemServices::MAXIMUM_ALLOWED;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::Win32::UI::WindowsAndMessaging::LoadStringW;

    /// Lo que significan los permisos genéricos en un archivo.
    const MAP: GENERIC_MAPPING = GENERIC_MAPPING { GenericRead: FILE_GENERIC_READ.0, GenericWrite: FILE_GENERIC_WRITE.0, GenericExecute: FILE_GENERIC_EXECUTE.0, GenericAll: FILE_ALL_ACCESS.0 };

    /// Lo que Windows reserva y hay que devolverle.
    struct Local(*mut c_void);

    impl Drop for Local {
        fn drop(&mut self) {
            unsafe { LocalFree(Some(HLOCAL(self.0))) };
        }
    }

    struct Token(HANDLE);

    impl Drop for Token {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    fn access(who: String, mask: u32) -> Access {
        Access { who, read: mask & FILE_READ_DATA.0 != 0, write: mask & FILE_WRITE_DATA.0 != 0, run: mask & FILE_EXECUTE.0 != 0 }
    }

    pub fn rights(path: &Path) -> Option<Rights> {
        let w = wide(crate::long_path(path));
        let (mut owner, mut acl, mut sd) = (PSID::default(), std::ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
        let what = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        let r = unsafe { GetNamedSecurityInfoW(pcw(&w), SE_FILE_OBJECT, what, Some(&mut owner), None, Some(&mut acl), None, &mut sd) };
        if r != ERROR_SUCCESS {
            return None;
        }
        let _free = Local(sd.0);
        // Sin lista, o en un disco que no guarda permisos, todos pueden todo.
        let list = if acl.is_null() { Vec::new() } else { entries(acl) };
        Some(Rights { owner: name(owner), list, mine: access(String::new(), mine(sd).unwrap_or(0)) })
    }

    /// Cada cual, una vez, con todo lo que se le da menos lo que se le niega.
    fn entries(acl: *const ACL) -> Vec<Access> {
        let mut info = ACL_SIZE_INFORMATION::default();
        if unsafe { GetAclInformation(acl, &mut info as *mut _ as *mut c_void, size_of::<ACL_SIZE_INFORMATION>() as u32, AclSizeInformation) }.is_err() {
            return Vec::new();
        }
        let mut all: Vec<(PSID, u32, u32)> = Vec::new();
        for i in 0..info.AceCount {
            let mut ace = std::ptr::null_mut::<c_void>();
            if unsafe { GetAce(acl, i, &mut ace) }.is_err() || ace.is_null() {
                continue;
            }
            let head = unsafe { *(ace as *const ACE_HEADER) };
            // Los de dar y negar, también con condiciones; y no lo que solo es para lo de dentro.
            let denies = match head.AceType {
                0 | 9 => false,
                1 | 10 => true,
                _ => continue,
            };
            if u32::from(head.AceFlags) & INHERIT_ONLY_ACE.0 != 0 {
                continue;
            }
            let ace = ace as *const ACCESS_ALLOWED_ACE;
            let (mut mask, sid) = unsafe { ((*ace).Mask, PSID(std::ptr::addr_of!((*ace).SidStart) as *mut c_void)) };
            unsafe { MapGenericMask(&mut mask, &MAP) };
            let at = all.iter().position(|(s, ..)| unsafe { EqualSid(*s, sid) }.is_ok()).unwrap_or_else(|| {
                all.push((sid, 0, 0));
                all.len() - 1
            });
            if denies { all[at].2 |= mask } else { all[at].1 |= mask }
        }
        all.into_iter().map(|(sid, gives, denies)| access(name(sid), gives & !denies)).collect()
    }

    /// Lo que se le permite a quien ha abierto Luna, contando los grupos en los que está.
    fn mine(sd: PSECURITY_DESCRIPTOR) -> Option<u32> {
        unsafe {
            let (mut own, mut copy) = (HANDLE::default(), HANDLE::default());
            OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY, &mut own).ok()?;
            let own = Token(own);
            DuplicateToken(own.0, SecurityIdentification, &mut copy).ok()?;
            let copy = Token(copy);
            // Sitio para unos cuantos privilegios.
            let mut privileges = [0u64; 64];
            let mut len = size_of_val(&privileges) as u32;
            let (mut granted, mut ok) = (0u32, BOOL(0));
            AccessCheck(sd, copy.0, MAXIMUM_ALLOWED, &MAP, Some(privileges.as_mut_ptr() as *mut PRIVILEGE_SET), &mut len, &mut granted, &mut ok).ok()?;
            ok.as_bool().then_some(granted)
        }
    }

    /// Cómo se llama alguien: los de este equipo y los de Windows, sin decir de dónde son.
    fn name(sid: PSID) -> String {
        if sid.0.is_null() {
            return String::new();
        }
        let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
        let (mut n, mut d, mut kind) = (name.len() as u32, domain.len() as u32, SID_NAME_USE::default());
        let found = unsafe { LookupAccountSidW(None, sid, Some(PWSTR(name.as_mut_ptr())), &mut n, Some(PWSTR(domain.as_mut_ptr())), &mut d, &mut kind) };
        if found.is_ok() {
            let text = |b: &[u16]| from_wide_buf(b).to_string_lossy().into_owned();
            let (name, domain) = (text(&name), text(&domain));
            let here = std::env::var("COMPUTERNAME").is_ok_and(|c| c.eq_ignore_ascii_case(&domain));
            let known = kind == SidTypeAlias || kind == SidTypeWellKnownGroup;
            return if known || here || domain.is_empty() || name.is_empty() { if name.is_empty() { domain } else { name } } else { format!("{domain}\\{name}") };
        }
        // Alguien que ya no está: su número.
        let mut s = PWSTR::null();
        if unsafe { ConvertSidToStringSidW(sid, &mut s) }.is_err() || s.is_null() {
            return String::new();
        }
        let _free = Local(s.0 as *mut c_void);
        unsafe { s.to_string() }.unwrap_or_default()
    }

    pub fn delete(path: &Path) -> std::io::Result<()> {
        unsafe { DeleteFileW(pcw(&wide(path))) }.map_err(werr)
    }

    pub fn show_security(path: &Path) {
        // El nombre de la hoja, en el idioma de Windows.
        let mut page = [0u16; 128];
        unsafe {
            if let Ok(dll) = LoadLibraryExW(w!("rshx32.dll"), None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE) {
                LoadStringW(Some(HINSTANCE(dll.0)), 2, PWSTR(page.as_mut_ptr()), page.len() as i32);
                let _ = FreeLibrary(dll);
            }
        }
        crate::win::property_sheet(path, Some(&page).filter(|p| p[0] != 0).map(|p| p.as_slice()));
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn rights(_path: &Path) -> Option<Rights> {
        None
    }

    pub fn delete(path: &Path) -> std::io::Result<()> {
        std::fs::remove_file(path)
    }

    pub fn show_security(_path: &Path) {}
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn temp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("luna-permisos-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn de_quien_es() {
        let d = temp("dueño");
        let p = d.join("nota.txt");
        std::fs::write(&p, "hola").unwrap();
        let r = rights(&p).expect("permisos");
        assert!(!r.owner.is_empty() && !r.list.is_empty(), "{r:?}");
        assert!(r.mine.read && r.mine.write, "{r:?}");
        assert!(r.list.iter().all(|a| !a.who.is_empty()), "{r:?}");
        let acl = |args: &[&str]| {
            let out = crate::hidden_command("icacls").arg(&p).args(args).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        };
        // Los invitados, que en cada idioma se llaman de una forma, pueden leerlo y ejecutarlo.
        let before = r.list.len();
        acl(&["/grant", "*S-1-5-32-546:(RX)"]);
        let r = rights(&p).unwrap();
        let guests = Access { who: String::new(), read: true, write: false, run: true };
        assert!(r.list.len() == before + 1 && r.list.iter().any(|a| Access { who: String::new(), ..a.clone() } == guests), "{r:?}");
        // Lo que se niega cuenta más que lo que se da.
        acl(&["/deny", "*S-1-1-0:(W)"]);
        let r = rights(&p).unwrap();
        assert!(r.mine.read && !r.mine.write, "{r:?}");
        acl(&["/remove:d", "*S-1-1-0"]);
        assert!(rights(&d.join("no está")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn la_marca_de_internet() {
        let d = temp("marca");
        let p = d.join("programa.exe");
        std::fs::write(&p, "nada").unwrap();
        assert_eq!(web_mark(&p), None);
        std::fs::write(stream(&p), "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://ejemplo.org/\r\nHostUrl=https://ejemplo.org/programa.exe\r\n").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::OpenOptions::new().write(true).open(&p).unwrap().set_modified(old).unwrap();
        assert_eq!(web_mark(&p), Some(WebMark { zone: 3, from: "https://ejemplo.org/programa.exe".into() }));
        remove_web_mark(&p).unwrap();
        assert_eq!((web_mark(&p), std::fs::metadata(&p).unwrap().modified().unwrap()), (None, old));
        assert!(remove_web_mark(&p).is_err());
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(parse_mark("[ZoneTransfer]\nZoneId=1"), None);
        assert_eq!(parse_mark("[ZoneTransfer]\nzoneid = 4\nHostUrl=about:internet"), Some(WebMark { zone: 4, from: String::new() }));
    }
}
