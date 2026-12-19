//! The setup of the portal, on a folder of each test's own: nothing here
//! reads or writes the user's `~/.config`, `~/.local/share` or `/usr`.

use super::*;

fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("luna-rs-chooser-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn setup(dir: &Path) -> Setup {
    Setup {
        config_dir: dir.join("config/xdg-desktop-portal"),
        system_dir: dir.join("usr/share/xdg-desktop-portal"),
        portal_dirs: vec![dir.join("usr/share/xdg-desktop-portal/portals")],
        service_dirs: vec![dir.join("local/share/dbus-1/services"), dir.join("usr/share/dbus-1/services")],
        desktop: "hyprland".into(),
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn set_19_offered_only_when_the_portal_knows_luna_and_dbus_can_start_it() {
    let dir = folder("works");
    let s = setup(&dir);
    assert!(!s.works(), "nothing installed");
    write(&s.portal_dirs[0].join(chooser::portal_name()), &chooser::portal_file());
    assert!(s.installed() && !s.works(), "no service");
    // A service whose program is not there does not count.
    let service = s.service_dirs[1].join(chooser::service_name());
    write(&service, &chooser::service_file(&dir.join("no-such-luna")));
    assert!(!s.startable());
    let exe = dir.join("luna-rs");
    write(&exe, "");
    write(&service, &chooser::service_file(&exe));
    assert!(s.startable() && s.works());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cho_17_20_21_turning_it_on_and_off_changes_only_the_line() {
    let dir = folder("onoff");
    let s = setup(&dir);
    let file = s.config_dir.join("hyprland-portals.conf");
    write(&file, "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=folio;gtk\n");
    assert_eq!(s.preferences(), file);
    assert!(!s.enabled());
    s.set_enabled(true, Lang::Es).unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=luna-rs;folio;gtk\n"
    );
    assert!(s.enabled());
    s.set_enabled(false, Lang::Es).unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=folio;gtk\n"
    );
    assert!(!s.enabled());
    // Nothing else was written: no service, no portal file, no leftovers.
    let mut names: Vec<_> = std::fs::read_dir(&s.config_dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, vec![std::ffi::OsString::from("hyprland-portals.conf")]);
    assert!(!dir.join("local").exists() && !dir.join("usr").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cho_17_portals_conf_when_the_desktop_has_none() {
    let dir = folder("shared");
    let s = setup(&dir);
    write(&s.config_dir.join("portals.conf"), "[preferred]\ndefault=gtk\n");
    assert_eq!(s.preferences(), s.config_dir.join("portals.conf"));
    s.set_enabled(true, Lang::Es).unwrap();
    assert_eq!(
        std::fs::read_to_string(s.config_dir.join("portals.conf")).unwrap(),
        "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=luna-rs\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cho_20_without_a_file_of_ones_own_the_systems_is_the_start() {
    let dir = folder("system");
    let s = setup(&dir);
    write(&s.system_dir.join("hyprland-portals.conf"), "[preferred]\ndefault=hyprland;gtk\n\n");
    s.set_enabled(true, Lang::Es).unwrap();
    assert_eq!(
        std::fs::read_to_string(s.config_dir.join("hyprland-portals.conf")).unwrap(),
        "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=luna-rs\n"
    );
    // The system's is left as it was.
    assert_eq!(
        std::fs::read_to_string(s.system_dir.join("hyprland-portals.conf")).unwrap(),
        "[preferred]\ndefault=hyprland;gtk\n\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn cho_20_a_file_that_cannot_be_written_is_said() {
    let dir = folder("refused");
    let s = setup(&dir);
    // Where the folder should be there is a file: nothing can go in it.
    write(&s.config_dir, "");
    let err = s.set_enabled(true, Lang::Es).unwrap_err();
    assert!(err.starts_with("No se pudo escribir ") && err.contains("hyprland-portals.conf"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
