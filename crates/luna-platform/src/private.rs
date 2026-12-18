//! Folders of Luna's own that the system places differently: where a file
//! taken out of an archive is put to be opened (ARC-07), and where the
//! user's own actions are (ACT-01).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// ARC-07: what is left in the folder of members for longer than this is
/// cleared the next time one is made.
pub const KEEP: Duration = Duration::from_secs(24 * 60 * 60);

/// ARC-07: where copies of members go: `~/.cache/luna/members` on Linux,
/// `%LOCALAPPDATA%\luna\members` on Windows, the caches folder on macOS.
pub fn members_root() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("luna").join("members"))
}

/// ACT-01: `$XDG_CONFIG_HOME/luna/acciones`, `%APPDATA%\luna\acciones`.
pub fn actions_folder() -> Option<PathBuf> {
    Some(luna_actions_folder(&dirs::config_dir()?))
}

fn luna_actions_folder(config_home: &Path) -> PathBuf {
    config_home.join("luna").join("acciones")
}

/// A folder only its owner may enter. On Windows a folder below the user's
/// own already is: it inherits an access list with nobody else in it.
fn make_private(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        // Forced each time: the cache may be shared with other tools that
        // made it open to others.
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// A name nobody can guess, without a crate for it: the standard library
/// seeds each of its hashers from the system's random numbers.
fn random_name() -> String {
    use std::hash::{BuildHasher as _, Hasher as _};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    let n = hasher.finish();
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    (0..6).map(|i| LETTERS[((n >> (i * 10)) % LETTERS.len() as u64) as usize] as char).collect()
}

/// ARC-07: a new folder of its own below `root` (see [`members_root`]),
/// with a random name of six characters, for its owner only; `root` and the
/// folder above it are made private too. The folders beside it that are
/// older than a day go first (never through a link). It is not removed when
/// done with: the application that was given the file is reading it.
pub fn private_folder(root: &Path) -> std::io::Result<PathBuf> {
    private_folder_at(root, SystemTime::now())
}

/// The same with the time given, for the tests.
pub fn private_folder_at(root: &Path, now: SystemTime) -> std::io::Result<PathBuf> {
    if let Some(parent) = root.parent() {
        make_private(parent)?;
    }
    make_private(root)?;
    for entry in std::fs::read_dir(root)?.flatten() {
        // `file_type` and `metadata` of an entry do not follow links.
        let old = entry
            .metadata()
            .is_ok_and(|m| m.is_dir() && m.modified().is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > KEEP)));
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    for _ in 0..100 {
        let dir = root.join(random_name());
        // `create_dir` fails on a name that is taken: never somebody else's folder.
        match new_private(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free name"))
}

fn new_private(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        // Private from the moment it exists, not a moment after.
        std::fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_07_private_folder_for_members() {
        let base = std::env::temp_dir().join(format!("luna-rs-members-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("luna").join("members");
        let first = private_folder(&root).unwrap();
        let second = private_folder(&root).unwrap();
        assert!(first.is_dir() && second.is_dir() && first != second);
        assert_eq!(first.parent(), Some(root.as_path()));
        let name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.len() == 6 && name.chars().all(|c| c.is_ascii_alphanumeric()), "{name}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            // The three levels, also when somebody had made them open.
            std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
            let third = private_folder(&root).unwrap();
            for dir in [&third, &root, &base.join("luna")] {
                assert_eq!(std::fs::metadata(dir).unwrap().permissions().mode() & 0o777, 0o700, "{}", dir.display());
            }
        }
        // A day later the old ones go, but not what a link points to, nor a file.
        std::fs::write(first.join("informe.pdf"), b"x").unwrap();
        let outside = base.join("fuera");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("no-tocar.txt"), b"x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("enlace")).unwrap();
        std::fs::write(root.join("suelto.txt"), b"x").unwrap();
        // Not yet: they are a moment old.
        let soon = private_folder_at(&root, SystemTime::now() + Duration::from_secs(3600)).unwrap();
        assert!(first.is_dir() && second.is_dir());
        let later = private_folder_at(&root, SystemTime::now() + KEEP + Duration::from_secs(60)).unwrap();
        assert!(!first.exists() && !second.exists() && !soon.exists() && later.is_dir());
        assert!(outside.join("no-tocar.txt").is_file() && root.join("suelto.txt").is_file());
        assert_eq!(KEEP, Duration::from_secs(86_400));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn act_01_where_the_actions_are() {
        assert_eq!(
            luna_actions_folder(Path::new("/home/ana/.config")),
            Path::new("/home/ana/.config/luna/acciones")
        );
    }
}
