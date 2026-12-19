//! The interface font, read from what the desktop says (THM-17 to THM-21).
//! Only the reading of texts: running `gsettings` and opening the files is
//! `luna-platform`'s, installing the font the window's.

/// `look/uiFont`: 0 the desktop's, 1 Omarchy's («como Files»).
pub const KEY: &str = "look/uiFont";

/// THM-18: the lines of `gsettings list-recursively
/// org.gnome.desktop.interface` (`schema key value…`), as `(key, value)`
/// with the outer single quotes taken off the value.
pub fn parse_gsettings(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().splitn(3, ' ');
            let (_schema, key, value) = (parts.next()?, parts.next()?, parts.next().unwrap_or(""));
            let value = value.trim();
            let value = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')).unwrap_or(value);
            Some((key.to_string(), value.to_string()))
        })
        .collect()
}

fn value<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// THM-17: `font-name` («Family Size», cut at the last space; the size in
/// points, with decimals). `None` if missing or the size is not a number
/// above 0: the toolkit's font stays.
pub fn desktop_font(pairs: &[(String, String)]) -> Option<(String, f32)> {
    let (family, size) = value(pairs, "font-name")?.trim().rsplit_once(' ')?;
    let size: f32 = size.parse().ok().filter(|s: &f32| *s > 0.0 && s.is_finite())?;
    let family = family.trim();
    (!family.is_empty()).then(|| (family.to_string(), size))
}

/// THM-19: how the text cursor blinks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blink {
    /// The toolkit's own.
    Usual,
    Never,
    /// A whole period, in ms.
    Every(u32),
}

pub fn cursor_blink(pairs: &[(String, String)]) -> Blink {
    if value(pairs, "cursor-blink") == Some("false") {
        return Blink::Never;
    }
    match value(pairs, "cursor-blink-time").and_then(|v| v.parse::<u32>().ok()) {
        Some(ms) if ms > 0 => Blink::Every(ms),
        _ => Blink::Usual,
    }
}

/// THM-21: the family `fonts.conf` gives to «monospace»: the first
/// `<string>monospace</string>` followed, on any later line, by an
/// `<edit … name="family" …>` and its `<string>FAMILY</string>`.
pub fn fonts_conf_monospace(text: &str) -> Option<String> {
    let at = text.find("<string>monospace</string>")?;
    let rest = &text[at + "<string>monospace</string>".len()..];
    let mut from = 0;
    while let Some(k) = rest[from..].find("<edit") {
        let start = from + k;
        let end = start + rest[start..].find('>')?;
        let tag = &rest[start..end];
        from = end;
        if !(tag.contains("name=\"family\"") || tag.contains("name='family'")) {
            continue;
        }
        let after = &rest[end..];
        let open = after.find("<string>")? + "<string>".len();
        let close = open + after[open..].find("</string>")?;
        let family = after[open..close].trim();
        return (!family.is_empty()).then(|| family.to_string());
    }
    None
}

/// THM-21: `base-size` inside the `[font]` section of Omarchy's
/// `shell.toml`, in points. One of another section does not count.
pub fn shell_toml_base_size(text: &str) -> Option<f32> {
    let mut in_font = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            in_font = line == "[font]";
            continue;
        }
        if !in_font {
            continue;
        }
        let Some((key, v)) = line.split_once('=') else { continue };
        if key.trim() == "base-size" {
            return v.trim().trim_matches('"').parse::<f32>().ok().filter(|s| *s > 0.0 && s.is_finite());
        }
    }
    None
}

/// Points to the pixels the window measures text in (96 dpi).
pub fn points_to_px(points: f32) -> f32 {
    points * 4.0 / 3.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const GSETTINGS: &str = "org.gnome.desktop.interface color-scheme 'prefer-dark'\n\
        org.gnome.desktop.interface cursor-blink true\n\
        org.gnome.desktop.interface cursor-blink-time 1200\n\
        org.gnome.desktop.interface font-name 'Adwaita Sans Semi-Bold 10.5'\n\
        org.gnome.desktop.interface icon-theme 'Yaru-blue'\n";

    /// THM-17, THM-18: one listing, the quotes off, the size after the last space.
    #[test]
    fn thm_17_18_the_desktop_font() {
        let pairs = parse_gsettings(GSETTINGS);
        assert_eq!(pairs.len(), 5);
        assert_eq!(value(&pairs, "icon-theme"), Some("Yaru-blue"));
        assert_eq!(desktop_font(&pairs), Some(("Adwaita Sans Semi-Bold".to_string(), 10.5)));
        let bad = |v: &str| desktop_font(&parse_gsettings(&format!("s font-name '{v}'")));
        assert_eq!(bad("Cantarell"), None);
        assert_eq!(bad("Cantarell 0"), None);
        assert_eq!(bad("Cantarell grande"), None);
        assert_eq!(bad("Noto Sans 11"), Some(("Noto Sans".to_string(), 11.0)));
        assert_eq!(desktop_font(&parse_gsettings("")), None);
    }

    #[test]
    fn thm_19_cursor_blink() {
        assert_eq!(cursor_blink(&parse_gsettings(GSETTINGS)), Blink::Every(1200));
        assert_eq!(cursor_blink(&parse_gsettings("s cursor-blink false\ns cursor-blink-time 1200")), Blink::Never);
        assert_eq!(cursor_blink(&parse_gsettings("s cursor-blink-time 0")), Blink::Usual);
        assert_eq!(cursor_blink(&[]), Blink::Usual);
    }

    /// THM-21: the family of fonts.conf and the size of shell.toml.
    #[test]
    fn thm_21_omarchy_font() {
        let conf = r#"<?xml version="1.0"?>
<fontconfig>
  <alias><family>sans-serif</family><prefer><family>Liberation Sans</family></prefer></alias>
  <match target="pattern">
    <test qual="any" name="family">
      <string>monospace</string>
    </test>
    <edit name="family" mode="assign" binding="strong">
      <string>JetBrainsMono Nerd Font</string>
    </edit>
  </match>
</fontconfig>"#;
        assert_eq!(fonts_conf_monospace(conf).as_deref(), Some("JetBrainsMono Nerd Font"));
        // An edit of another property in between is skipped.
        let other =
            "<string>monospace</string>\n<edit name=\"size\"><double>9</double></edit>\n<edit mode=\"assign\" name=\"family\">\n<string>Hack</string></edit>";
        assert_eq!(fonts_conf_monospace(other).as_deref(), Some("Hack"));
        assert_eq!(fonts_conf_monospace("<edit name=\"family\"><string>Hack</string></edit>"), None);
        assert_eq!(fonts_conf_monospace("<string>monospace</string>"), None);

        let toml = "[colors]\nbase-size = 20\n\n[font]\nfamily = \"x\"\nbase-size = 11.5 # pt\n";
        assert_eq!(shell_toml_base_size(toml), Some(11.5));
        // A base-size of another section is ignored.
        assert_eq!(shell_toml_base_size("[bar]\nbase-size = 14\n[font]\nfamily = \"x\"\n"), None);
        assert_eq!(shell_toml_base_size("base-size = 14\n"), None);
        assert_eq!(points_to_px(9.0), 12.0);
    }
}
