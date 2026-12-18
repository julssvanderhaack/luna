//! The freedesktop thumbnail cache on disk (THB-09 to 14), shared with
//! Nautilus and the others: `<cache>/<size>/<md5>.png`, each a PNG that says
//! in its text chunks which file it is of and when that file was modified.
//!
//! `cache` is always given by the caller (`~/.cache/thumbnails` on Linux, a
//! folder of Luna's own elsewhere), never looked up here.

use crate::uri::{file_uri, thumb_name};
use crate::Image;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

/// THB-13: thumbnails are made 256 pixels at most, the `large` size.
pub const SIZE: u32 = 256;
/// THB-11: where a thumbnail is looked for, best first.
pub const LOOKUP: [&str; 3] = ["large", "x-large", "normal"];
/// THB-14: where Luna leaves word that a file gave no thumbnail.
pub const FAIL_DIR: &str = "fail/luna-1.0";

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// THB-12: the `Thumb::MTime` of a thumbnail, from its first 64 KiB.
pub fn png_mtime(file: &Path) -> Option<i64> {
    let mut head = Vec::new();
    fs::File::open(file).ok()?.take(64 * 1024).read_to_end(&mut head).ok()?;
    png_mtime_in(&head)
}

/// The same, given the start of the file. Read by hand: the text chunks
/// come before the pixels, and nothing needs decoding to find them.
pub fn png_mtime_in(head: &[u8]) -> Option<i64> {
    if !head.starts_with(SIGNATURE) {
        return None;
    }
    let mut at = 8;
    while at + 12 <= head.len() {
        let len = u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]) as usize;
        let kind = &head[at + 4..at + 8];
        if kind == b"IDAT" || kind == b"IEND" || len > head.len() - at - 12 {
            break;
        }
        if kind == b"tEXt" || kind == b"iTXt" {
            let data = &head[at + 8..at + 8 + len];
            if let Some(nul) = data.iter().position(|b| *b == 0) {
                if &data[..nul] == b"Thumb::MTime" {
                    let mut value = &data[nul + 1..];
                    if kind == b"iTXt" {
                        // Compression flag (0: none), method, language\0,
                        // translated keyword\0, then the text.
                        if value.len() < 2 || value[0] != 0 {
                            return None;
                        }
                        let lang = 2 + value[2..].iter().position(|b| *b == 0)?;
                        let key = lang + 1 + value[lang + 1..].iter().position(|b| *b == 0)?;
                        value = &value[key + 1..];
                    }
                    return std::str::from_utf8(value).ok()?.trim().parse().ok();
                }
            }
        }
        at += 12 + len;
    }
    None
}

/// Where the thumbnail of `path` goes in the folder `size` of the cache.
pub fn file_for(cache: &Path, size: &str, path: &Path) -> PathBuf {
    cache.join(size).join(format!("{}.png", thumb_name(path)))
}

/// THB-11: the thumbnail somebody already made of `path` as it was at
/// `mtime`, whoever made it, and the file it came from. Not rescaled.
pub fn lookup(cache: &Path, path: &Path, mtime: i64) -> Option<(Image, PathBuf)> {
    for size in LOOKUP {
        let file = file_for(cache, size, path);
        if png_mtime(&file) != Some(mtime) {
            continue;
        }
        if let Ok(img) = image::open(&file) {
            let rgba = img.into_rgba8();
            let image = Image {
                width: rgba.width(),
                height: rgba.height(),
                rgba: rgba.into_raw(),
            };
            return Some((image, file));
        }
    }
    None
}

/// THB-14: did this very version of the file already fail? The date is
/// compared, so a file that changes is tried again (FALLO-34).
pub fn failed_before(cache: &Path, path: &Path, mtime: i64) -> bool {
    png_mtime(&file_for(cache, FAIL_DIR, path)) == Some(mtime)
}

/// THB-13: writes the thumbnail into `large` and says where.
pub fn store(cache: &Path, path: &Path, mtime: i64, size: u64, image: &Image) -> io::Result<PathBuf> {
    let dest = file_for(cache, "large", path);
    write_png(&dest, image, path, mtime, size)?;
    Ok(dest)
}

/// THB-14: leaves a 1×1 PNG with the same texts in `fail/luna-1.0`.
pub fn store_failure(cache: &Path, path: &Path, mtime: i64, size: u64) -> io::Result<PathBuf> {
    let dest = file_for(cache, FAIL_DIR, path);
    let dot = Image {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    };
    write_png(&dest, &dot, path, mtime, size)?;
    Ok(dest)
}

/// Folders of the cache are made for the user alone, as the standard asks
/// (Luna 1.5.1 made them with the usual permissions).
fn make_private_dirs(dir: &Path) -> io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        b.mode(0o700);
    }
    b.create(dir)
}

fn create_private(file: &Path) -> io::Result<fs::File> {
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        o.mode(0o600);
    }
    let f = o.open(file)?;
    #[cfg(unix)]
    {
        // A file left by a run that was killed keeps the mode it had.
        use std::os::unix::fs::PermissionsExt as _;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(f)
}

/// Written beside its place as `<dest>.luna-tmp`, readable by the user
/// only, and renamed over it: nobody ever reads half a thumbnail.
fn write_png(dest: &Path, image: &Image, path: &Path, mtime: i64, size: u64) -> io::Result<()> {
    if let Some(dir) = dest.parent() {
        make_private_dirs(dir)?;
    }
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(".luna-tmp");
    let tmp = PathBuf::from(tmp);
    let written = (|| -> io::Result<()> {
        let file = io::BufWriter::new(create_private(&tmp)?);
        let mut enc = png::Encoder::new(file, image.width, image.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        // Light compression: quick to write and still small.
        enc.set_compression(png::Compression::Fast);
        // `Thumb::Size` is not in THB-13: the standard recommends it, and
        // other programs may check it.
        let texts = [
            ("Thumb::URI", file_uri(path)),
            ("Thumb::MTime", mtime.to_string()),
            ("Thumb::Size", size.to_string()),
            ("Software", "Luna".to_string()),
        ];
        for (key, value) in texts {
            enc.add_text_chunk(key.to_string(), value).map_err(io::Error::other)?;
        }
        let mut w = enc.write_header().map_err(io::Error::other)?;
        w.write_image_data(&image.rgba).map_err(io::Error::other)?;
        w.finish().map_err(io::Error::other)
    })();
    let done = written.and_then(|()| fs::rename(&tmp, dest));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut v = (data.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(data);
        v.extend_from_slice(&[0; 4]); // the checksum is not looked at
        v
    }

    fn png_with(chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut v = SIGNATURE.to_vec();
        v.extend(chunk(b"IHDR", &[0; 13]));
        for c in chunks {
            v.extend_from_slice(c);
        }
        v.extend(chunk(b"IDAT", b"x"));
        v
    }

    #[test]
    fn thb_12_mtime_from_a_text_chunk() {
        let png = png_with(&[chunk(b"tEXt", b"Thumb::URI\0file:///a"), chunk(b"tEXt", b"Thumb::MTime\x001700000000")]);
        assert_eq!(png_mtime_in(&png), Some(1_700_000_000));
        // The key has colons in it: the whole of it is compared.
        let other = png_with(&[chunk(b"tEXt", b"Thumb\0:MTime 5")]);
        assert_eq!(png_mtime_in(&other), None);
        // Spaces around the number are let through, text is not.
        assert_eq!(png_mtime_in(&png_with(&[chunk(b"tEXt", b"Thumb::MTime\0 42\n")])), Some(42));
        assert_eq!(png_mtime_in(&png_with(&[chunk(b"tEXt", b"Thumb::MTime\0ayer")])), None);
    }

    #[test]
    fn thb_12_mtime_from_an_international_text_chunk() {
        let plain = chunk(b"iTXt", b"Thumb::MTime\0\0\0es\0Fecha\x001234");
        assert_eq!(png_mtime_in(&png_with(&[plain])), Some(1234));
        let no_lang = chunk(b"iTXt", b"Thumb::MTime\0\0\0\0\x0077");
        assert_eq!(png_mtime_in(&png_with(&[no_lang])), Some(77));
        // Compressed text is not read.
        let packed = chunk(b"iTXt", b"Thumb::MTime\0\x01\0\0\x001234");
        assert_eq!(png_mtime_in(&png_with(&[packed])), None);
    }

    #[test]
    fn thb_12_stops_where_it_must() {
        // Not a PNG.
        assert_eq!(png_mtime_in(b"GIF89a"), None);
        // A text chunk after the pixels is not looked for.
        let mut late = png_with(&[]);
        late.extend(chunk(b"tEXt", b"Thumb::MTime\x005"));
        assert_eq!(png_mtime_in(&late), None);
        // A chunk that says it is longer than what there is.
        let mut cut = SIGNATURE.to_vec();
        cut.extend_from_slice(&1000u32.to_be_bytes());
        cut.extend_from_slice(b"tEXtThumb::MTime\x005");
        assert_eq!(png_mtime_in(&cut), None);
        assert_eq!(png_mtime_in(SIGNATURE), None);
    }

    fn sample() -> Image {
        Image {
            width: 3,
            height: 2,
            rgba: (0..24).collect(),
        }
    }

    #[test]
    fn thb_13_written_with_its_texts_and_found_again() {
        let dir = TempDir::new("cache");
        let cache = dir.join("thumbnails");
        let path = dir.join("foto ñ.png");
        let dest = store(&cache, &path, 1_700_000_123, 4567, &sample()).unwrap();
        assert_eq!(dest, cache.join("large").join(format!("{}.png", thumb_name(&path))));
        assert!(!dest.with_extension("png.luna-tmp").exists());

        // The texts, read back with the PNG library.
        let decoder = png::Decoder::new(io::BufReader::new(fs::File::open(&dest).unwrap()));
        let reader = decoder.read_info().unwrap();
        let texts: Vec<(String, String)> = reader
            .info()
            .uncompressed_latin1_text
            .iter()
            .map(|t| (t.keyword.clone(), t.text.clone()))
            .collect();
        assert!(texts.contains(&("Thumb::URI".into(), file_uri(&path))));
        assert!(texts.contains(&("Thumb::MTime".into(), "1700000123".into())));
        assert!(texts.contains(&("Thumb::Size".into(), "4567".into())));
        assert!(texts.contains(&("Software".into(), "Luna".into())));

        // THB-11: valid for that date and for no other.
        let (img, file) = lookup(&cache, &path, 1_700_000_123).unwrap();
        assert_eq!(img, sample());
        assert_eq!(file, dest);
        assert!(lookup(&cache, &path, 1_700_000_124).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn thb_13_only_the_user_can_read_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TempDir::new("cache-mode");
        let cache = dir.join("deep").join("thumbnails");
        let dest = store(&cache, &dir.join("a.png"), 1, 1, &sample()).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dest), 0o600);
        assert_eq!(mode(&cache.join("large")), 0o700);
        assert_eq!(mode(&cache), 0o700);
        let fail = store_failure(&cache, &dir.join("b.png"), 1, 1).unwrap();
        assert_eq!(mode(&fail), 0o600);
        assert_eq!(mode(&cache.join("fail")), 0o700);
    }

    #[test]
    fn thb_11_any_size_of_any_program_is_taken_large_first() {
        let dir = TempDir::new("cache-sizes");
        let cache = dir.join("thumbnails");
        let path = dir.join("a.jpg");
        // One in `normal`, as another program would leave it.
        let made = store(&cache, &path, 50, 1, &sample()).unwrap();
        let normal = file_for(&cache, "normal", &path);
        fs::create_dir_all(normal.parent().unwrap()).unwrap();
        fs::rename(&made, &normal).unwrap();
        assert_eq!(lookup(&cache, &path, 50).unwrap().1, normal);
        // With one in `x-large` too, that one comes before `normal`…
        let xl = file_for(&cache, "x-large", &path);
        fs::create_dir_all(xl.parent().unwrap()).unwrap();
        fs::copy(&normal, &xl).unwrap();
        assert_eq!(lookup(&cache, &path, 50).unwrap().1, xl);
        // …and `large` before both.
        let large = store(&cache, &path, 50, 1, &sample()).unwrap();
        assert_eq!(lookup(&cache, &path, 50).unwrap().1, large);
        // An old one in `large` does not hide a good one further down.
        store(&cache, &path, 49, 1, &sample()).unwrap();
        assert_eq!(lookup(&cache, &path, 50).unwrap().1, xl);
    }

    #[test]
    fn thb_14_a_failure_is_remembered_for_that_date_only() {
        let dir = TempDir::new("cache-fail");
        let cache = dir.join("thumbnails");
        let path = dir.join("rota.png");
        assert!(!failed_before(&cache, &path, 10));
        let mark = store_failure(&cache, &path, 10, 3).unwrap();
        assert_eq!(mark, cache.join("fail").join("luna-1.0").join(format!("{}.png", thumb_name(&path))));
        assert_eq!(image::image_dimensions(&mark).unwrap(), (1, 1));
        assert!(failed_before(&cache, &path, 10));
        // FALLO-34: the file changed, so it is tried again.
        assert!(!failed_before(&cache, &path, 11));
        // A mark is not a thumbnail.
        assert!(lookup(&cache, &path, 10).is_none());
    }
}
