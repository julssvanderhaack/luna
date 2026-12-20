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

#[cfg(not(windows))]
pub fn connect_share(_root: &Path) -> Result<bool, String> {
    Err(String::new())
}

#[cfg(not(windows))]
pub fn disconnect_share(_share: &NetworkShare) -> Result<(), String> {
    Err(String::new())
}

#[cfg(not(windows))]
pub fn connected_shares() -> Result<Vec<NetworkShare>, String> {
    Ok(Vec::new())
}
