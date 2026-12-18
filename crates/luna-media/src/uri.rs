//! The name of a file in the shared thumbnail cache (THB-09, THB-10): the
//! md5 of its `file://` URI, which has to match byte for byte what Nautilus
//! and the others compute, or nobody finds the other's thumbnails.

use md5::{Digest as _, Md5};
use std::path::Path;

/// The bytes of a path as the system holds them, with `/` between parts.
pub(crate) fn path_bytes(path: &Path) -> Vec<u8> {
    // Made absolute by prefixing the working folder: links are not resolved
    // (THB-10), and the file need not exist.
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        abs.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        // `C:\Users\x` → `/C:/Users/x`, as file URIs are written there.
        let s = abs.to_string_lossy().replace('\\', "/");
        if s.starts_with('/') {
            s.into_bytes()
        } else {
            format!("/{s}").into_bytes()
        }
    }
}

/// THB-10: `file://` and the path, with `%XX` in capitals for everything but
/// letters, digits and `! $ & ' ( ) * + , - . / : = @ _ ~`.
pub fn file_uri(path: &Path) -> String {
    encode(&path_bytes(path))
}

fn encode(path: &[u8]) -> String {
    let mut uri = String::with_capacity(path.len() + 7);
    uri.push_str("file://");
    for &b in path {
        if b.is_ascii_alphanumeric() || b"!$&'()*+,-./:=@_~".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

pub(crate) fn md5_hex(data: &[u8]) -> String {
    Md5::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// THB-09: the 32 lowercase hexadecimal digits that name the thumbnail.
pub fn thumb_name(path: &Path) -> String {
    md5_hex(file_uri(path).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thb_09_md5_of_the_uri() {
        // RFC 1321's own examples, to know the hash is the right one.
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        // The example of the freedesktop thumbnail standard.
        assert_eq!(md5_hex(b"file:///home/jens/photos/me.png"), "c6ee772d9e49320e97ec29a7eb5b1697");
    }

    #[cfg(unix)]
    #[test]
    fn thb_09_name_of_a_path() {
        assert_eq!(file_uri(Path::new("/home/jens/photos/me.png")), "file:///home/jens/photos/me.png");
        assert_eq!(thumb_name(Path::new("/home/jens/photos/me.png")), "c6ee772d9e49320e97ec29a7eb5b1697");
    }

    #[test]
    fn thb_10_what_is_escaped() {
        assert_eq!(encode("/a b/ñ.png".as_bytes()), "file:///a%20b/%C3%B1.png");
        // Every character the requirement lists as escaped…
        assert_eq!(encode(b"/\"#%;<>?[\\]^{|}`"), "file:///%22%23%25%3B%3C%3E%3F%5B%5C%5D%5E%7B%7C%7D%60");
        // …and as left alone.
        assert_eq!(encode(b"/!$&'()*+,-./:=@_~aZ09"), "file:///!$&'()*+,-./:=@_~aZ09");
        // Control characters and bytes that are not UTF-8 at all.
        assert_eq!(encode(b"/a\n\x7f\xff"), "file:///a%0A%7F%FF");
    }
}
