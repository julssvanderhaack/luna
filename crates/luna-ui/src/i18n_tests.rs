//! Que Luna en inglés no se quede a medias: todos los textos que se enseñan están en alguno
//! de los dos catálogos (`i18n/`), el de la versión en C++ y el de los textos propios de esta.

use std::collections::BTreeSet;

/// Los que son iguales en los dos idiomas.
const SAME: [&str; 16] = ["ISO", "%1  (%2 bytes)", "Software", "manual", "%1 (%2)", "Error", "Linux", "Terminal", "PowerShell 7", "Windows", "macOS", "Windows XP", "GNOME", "KDE", "Omarchy", "Cid"];

#[test]
fn todo_traducido() {
    let sources = [
        include_str!("admin.rs"),
        include_str!("app.rs"),
        include_str!("transfers.rs"),
        include_str!("appearance.rs"),
        include_str!("batch_dlg.rs"),
        include_str!("chores.rs"),
        include_str!("columns.rs"),
        include_str!("compare_dlg.rs"),
        include_str!("context.rs"),
        include_str!("crypt_dlg.rs"),
        include_str!("dialogs.rs"),
        include_str!("disks.rs"),
        include_str!("dupes_dlg.rs"),
        include_str!("frame.rs"),
        include_str!("gestures.rs"),
        include_str!("git_dlg.rs"),
        include_str!("git_ui.rs"),
        include_str!("header.rs"),
        include_str!("jump.rs"),
        include_str!("markdown.rs"),
        include_str!("menus.rs"),
        include_str!("network.rs"),
        include_str!("own_actions.rs"),
        include_str!("pack.rs"),
        include_str!("palette.rs"),
        include_str!("pane.rs"),
        include_str!("pathbar.rs"),
        include_str!("picker.rs"),
        include_str!("pictures.rs"),
        include_str!("preview.rs"),
        include_str!("props.rs"),
        include_str!("search_panel.rs"),
        include_str!("servers.rs"),
        include_str!("sessions.rs"),
        include_str!("settings_dlg.rs"),
        include_str!("sidebar.rs"),
        include_str!("spaces.rs"),
        include_str!("statusbar.rs"),
        include_str!("term.rs"),
        include_str!("textview.rs"),
        include_str!("tiles.rs"),
        include_str!("topbar.rs"),
        include_str!("transfer.rs"),
        include_str!("typed.rs"),
        include_str!("views.rs"),
        include_str!("widgets.rs"),
        include_str!("winbtn.rs"),
        include_str!("../../luna-core/src/entry.rs"),
        include_str!("../../luna-core/src/format.rs"),
        include_str!("../../luna-core/src/mime.rs"),
        include_str!("../../luna-core/src/names.rs"),
        include_str!("../../luna-core/src/ops.rs"),
        include_str!("../../luna-core/src/places.rs"),
        include_str!("../../luna-core/src/undo.rs"),
        include_str!("../../luna-core/src/view.rs"),
        include_str!("../../luna-integrations/src/archive.rs"),
        include_str!("../../luna-integrations/src/git.rs"),
        include_str!("../../luna-integrations/src/gpg.rs"),
        include_str!("../../luna-integrations/src/images.rs"),
        include_str!("../../luna-integrations/src/media.rs"),
        include_str!("../../luna-integrations/src/office.rs"),
        include_str!("../../luna-integrations/src/tarball.rs"),
        include_str!("../../luna-term/src/lib.rs"),
        include_str!("../../luna-tools/src/actions.rs"),
        include_str!("../../luna-tools/src/compare.rs"),
        include_str!("../../luna-tools/src/dupes.rs"),
        include_str!("../../luna-tools/src/rename.rs"),
    ];
    let text = r#""((?:[^"\\]|\\.)*)""#;
    let calls = regex::Regex::new(&format!(r"\btrf?\({text}")).unwrap();
    let rows = regex::Regex::new(&format!(r"\brows\.(?:row|check|note)\(ui, {text}(?:, {text})?")).unwrap();
    let tests = regex::Regex::new(r"\n#\[cfg\(test\)\]\r?\n(?:pub )?mod tests").unwrap();
    let mut all = BTreeSet::new();
    for src in sources {
        // Sin las pruebas de cada archivo.
        let src = tests.split(src).next().unwrap();
        for c in calls.captures_iter(src).chain(rows.captures_iter(src)) {
            all.extend(c.iter().skip(1).flatten().map(|m| m.as_str().replace(r"\\", r"\").replace(r#"\""#, "\"").replace(r"\n", "\n")));
        }
    }
    all.extend(crate::settings_dlg::PAGES.iter().map(|s| s.to_string()));
    all.extend(crate::settings_dlg::APPEARANCE_SECTIONS.iter().map(|s| s.0.to_string()));
    all.extend(crate::settings_dlg::INDEX.iter().map(|s| s.2.to_string()));
    all.extend(crate::dialogs::SHORTCUTS.iter().map(|s| s.1.to_string()));
    all.extend(crate::winbtn::STYLES.iter().map(|s| s.2.to_string()));
    all.extend(luna_core::places::TAG_NAMES.iter().map(|s| s.to_string()));
    all.insert(crate::dialogs::WARRANTY.to_string());
    // Los nombres de los grupos de la vista de iconos.
    let groups = regex::Regex::new(&format!(r"(?:\(\d[\d_]*, |FileClass::\w+ => ){text}")).unwrap();
    for src in [include_str!("../../luna-core/src/view.rs"), include_str!("../../luna-core/src/mime.rs")] {
        let found: Vec<String> = groups.captures_iter(src).map(|c| c[1].to_string()).collect();
        assert!(found.len() >= 6, "{found:?}");
        all.extend(found);
    }
    assert!(all.len() > 300, "solo {} textos", all.len());
    let english = luna_core::i18n::english();
    let missing: Vec<&String> = all.iter().filter(|s| !s.is_empty() && !SAME.contains(&s.as_str()) && !english.contains_key(*s)).collect();
    assert!(missing.is_empty(), "{} sin traducir:\n{}", missing.len(), missing.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join("\n"));
}
