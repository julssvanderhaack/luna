//! Conexiones de disco de Windows (WIN32-27).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkShare {
    pub unc: PathBuf,
    /// Raíz de una unidad asignada, como Z:\, cuando la conexión tiene letra.
    pub drive: Option<PathBuf>,
}

impl NetworkShare {
    pub fn path(&self) -> &Path {
        self.drive.as_deref().unwrap_or(&self.unc)
    }
}

#[cfg(windows)]
pub use windows_network::{connect_share, connected_shares, disconnect_share};

#[cfg(target_os = "linux")]
pub use linux_network::{connect_share, connected_shares, disconnect_share};

#[cfg(target_os = "linux")]
pub(crate) use linux_network::unc_to_local;

#[cfg(not(any(windows, target_os = "linux")))]
pub fn connect_share(_root: &Path) -> Result<bool, String> {
    Err(String::new())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn disconnect_share(_share: &NetworkShare) -> Result<(), String> {
    Err(String::new())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn connected_shares() -> Result<Vec<NetworkShare>, String> {
    Ok(Vec::new())
}

#[cfg(windows)]
mod windows_network {
    use super::NetworkShare;
    use crate::{io_error_text, win::wide};
    use std::ffi::OsString;
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_INVALID_NAME, ERROR_MORE_DATA, ERROR_NOT_CONNECTED, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HANDLE, WIN32_ERROR};
    use windows::Win32::NetworkManagement::WNet::*;

    /// La ventana de credenciales, si hace falta, pertenece a Windows.
    /// `Ok(false)` indica que el usuario cerró esa ventana.
    pub fn connect_share(root: &Path) -> Result<bool, String> {
        let mut name = wide(root);
        let resource = NETRESOURCEW {
            dwType: RESOURCETYPE_DISK,
            lpRemoteName: PWSTR(name.as_mut_ptr()),
            ..Default::default()
        };
        let code = unsafe {
            WNetAddConnection3W(crate::extra::app_window(), &resource, PCWSTR::null(), PCWSTR::null(), CONNECT_INTERACTIVE)
        };
        match code {
            ERROR_SUCCESS => Ok(true),
            ERROR_CANCELLED => Ok(false),
            _ => Err(error(code)),
        }
    }

    pub fn disconnect_share(share: &NetworkShare) -> Result<(), String> {
        let name = match share.drive.as_deref() {
            Some(drive) => drive.components().next().map(|p| wide(p.as_os_str())).ok_or_else(|| error(ERROR_INVALID_NAME))?,
            None => wide(&share.unc),
        };
        let code = unsafe { WNetCancelConnection2W(PCWSTR(name.as_ptr()), NET_CONNECT_FLAGS(0), false) };
        match code {
            ERROR_SUCCESS | ERROR_NOT_CONNECTED => Ok(()),
            _ => Err(error(code)),
        }
    }

    fn error(code: WIN32_ERROR) -> String {
        io_error_text(&io::Error::from_raw_os_error(code.0 as i32))
    }

    struct Enumeration(HANDLE);

    impl Drop for Enumeration {
        fn drop(&mut self) {
            unsafe { let _ = WNetCloseEnum(self.0); }
        }
    }

    /// Solo enumera las conexiones de disco de esta sesión de Windows.
    pub fn connected_shares() -> Result<Vec<NetworkShare>, String> {
        let mut handle = HANDLE::default();
        let code = unsafe { WNetOpenEnumW(RESOURCE_CONNECTED, RESOURCETYPE_DISK, WNET_OPEN_ENUM_USAGE(0), None, &mut handle) };
        if code != ERROR_SUCCESS {
            return Err(error(code));
        }
        let handle = Enumeration(handle);
        // La API coloca estructuras alineadas y las cadenas a las que apuntan en el mismo búfer.
        let word = std::mem::size_of::<usize>();
        let mut data = vec![0usize; 16 * 1024 / word];
        let mut shares = Vec::new();
        loop {
            let mut count = u32::MAX;
            let capacity = data.len() * word;
            let mut size = capacity as u32;
            let code = unsafe { WNetEnumResourceW(handle.0, &mut count, data.as_mut_ptr().cast(), &mut size) };
            if code == ERROR_MORE_DATA && size as usize > capacity {
                data.resize((size as usize).div_ceil(word), 0);
                continue;
            }
            if code == ERROR_NO_MORE_ITEMS || (code == ERROR_SUCCESS && count == 0) {
                break;
            }
            if code != ERROR_SUCCESS {
                return Err(error(code));
            }
            if count as usize > capacity / std::mem::size_of::<NETRESOURCEW>() {
                return Err(error(ERROR_MORE_DATA));
            }
            let resources = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<NETRESOURCEW>(), count as usize) };
            for resource in resources.iter().filter(|r| !r.lpRemoteName.is_null()) {
                let unc = PathBuf::from(OsString::from_wide(unsafe { resource.lpRemoteName.as_wide() }));
                if unc.as_os_str().is_empty() {
                    continue;
                }
                let drive = (!resource.lpLocalName.is_null())
                    .then(|| unsafe { resource.lpLocalName.as_wide() })
                    .filter(|s| s.len() == 2 && s[1] == u16::from(b':') && u8::try_from(s[0]).is_ok_and(|c| c.is_ascii_alphabetic()))
                    .map(|s| PathBuf::from(OsString::from_wide(&[s[0], s[1], u16::from(b'\\')])));
                shares.push(NetworkShare { unc, drive });
            }
        }
        Ok(shares)
    }
}

#[cfg(target_os = "linux")]
mod linux_network {
    use super::NetworkShare;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    fn gvfs_root() -> Option<PathBuf> {
        let uid = rustix::process::getuid().as_raw();
        let root = PathBuf::from(format!("/run/user/{uid}/gvfs"));
        root.is_dir().then_some(root)
    }

    /// Separa `\\servidor\recurso\carpeta…` (también con `/`) en sus partes.
    fn split_unc(path: &Path) -> Option<(String, String, Vec<String>)> {
        let s = path.to_str()?;
        let body = s.strip_prefix("\\\\").or_else(|| s.strip_prefix("//"))?;
        let mut parts = body.split(['\\', '/']);
        let host = parts.next()?.trim().to_string();
        let share = parts.next()?.to_string();
        if host.is_empty() || share.is_empty() {
            return None;
        }
        let rest = parts.filter(|p| !p.is_empty()).map(str::to_string).collect();
        Some((host, share, rest))
    }

    /// La carpeta de GVFS de `\\servidor\recurso`, si está montada.
    fn mounted_dir(host: &str, share: &str) -> Option<PathBuf> {
        let root = gvfs_root()?;
        let want = |v: &str| v.to_ascii_lowercase();
        for entry in std::fs::read_dir(&root).ok()?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            let Some(params) = lower.strip_prefix("smb-share:server=") else { continue };
            let mut server = "";
            let mut s = "";
            for kv in params.split(',') {
                if let Some((k, v)) = kv.split_once('=') {
                    match k {
                        "server" => server = v,
                        "share" => s = v,
                        _ => {}
                    }
                }
            }
            if want(server) == want(host) && want(s) == want(share) {
                return Some(entry.path());
            }
        }
        None
    }

    /// La ruta local de `\\servidor\recurso\…`, cuando el recurso está montado.
    pub(crate) fn unc_to_local(path: &Path) -> Option<PathBuf> {
        let (host, share, rest) = split_unc(path)?;
        let mut local = mounted_dir(&host, &share)?;
        for part in rest {
            local.push(part);
        }
        Some(local)
    }

    fn smb_uri(host: &str, share: &str) -> String {
        format!("smb://{host}/{share}")
    }

    fn run(program: &str, args: &[&str]) -> Result<std::process::Output, String> {
        Command::new(program)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("No se encontró {program}: {e}"))
    }

    fn reason(output: &std::process::Output) -> String {
        let text = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if text.is_empty() {
            "gio no pudo montar el recurso".to_string()
        } else {
            text
        }
    }

    pub fn connect_share(root: &Path) -> Result<bool, String> {
        let Some((host, share, rest)) = split_unc(root) else {
            return Err("Escribe un servidor y un recurso compartido.".into());
        };
        let _ = rest;
        if mounted_dir(&host, &share).is_some() {
            return Ok(true);
        }
        let uri = smb_uri(&host, &share);
        let output = run("gio", &["mount", &uri])?;
        if output.status.success() {
            return Ok(true);
        }
        Err(reason(&output))
    }

    pub fn disconnect_share(share: &NetworkShare) -> Result<(), String> {
        let Some((host, s, _)) = split_unc(&share.unc) else {
            return Ok(());
        };
        let uri = smb_uri(&host, &s);
        let output = run("gio", &["mount", "-u", &uri])?;
        if output.status.success() {
            return Ok(());
        }
        Err(reason(&output))
    }

    pub fn connected_shares() -> Result<Vec<NetworkShare>, String> {
        let mut out = Vec::new();
        let Some(root) = gvfs_root() else { return Ok(out) };
        for entry in std::fs::read_dir(&root).map_err(|e| e.to_string())?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            let Some(params) = lower.strip_prefix("smb-share:server=") else { continue };
            let mut server = "";
            let mut s = "";
            for kv in params.split(',') {
                if let Some((k, v)) = kv.split_once('=') {
                    match k {
                        "server" => server = v,
                        "share" => s = v,
                        _ => {}
                    }
                }
            }
            if server.is_empty() || s.is_empty() {
                continue;
            }
            let unc = PathBuf::from(format!(r"\\{server}\{s}"));
            out.push(NetworkShare { unc, drive: None });
        }
        out.sort_by(|a, b| a.unc.cmp(&b.unc));
        Ok(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn separa_unc_y_busca_en_gvfs() {
            assert_eq!(split_unc(Path::new(r"\\nas\documentos\a b\ñ")).map(|(h, s, r)| (h, s, r)), Some(("nas".into(), "documentos".into(), vec!["a b".into(), "ñ".into()])));
            assert_eq!(split_unc(Path::new("//nas/documentos/x")), split_unc(Path::new(r"\\nas\documentos\x")));
            assert_eq!(split_unc(Path::new("/tmp/otro")), None);
            assert_eq!(smb_uri("nas", "documentos"), "smb://nas/documentos");
        }
    }
}
