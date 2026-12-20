//! Sintaxis de las vistas previas. Como Cid, se conservan los ámbitos entre líneas
//! y los colores se toman del tema de Luna.

use std::{ops::Range, path::Path, str::FromStr, sync::OnceLock};
use syntect::easy::HighlightLines;
use syntect::highlighting::{Color, ScopeSelectors, StyleModifier, Theme, ThemeItem};
use syntect::parsing::SyntaxSet;

pub type Spans = Vec<Vec<(Range<usize>, u8)>>;

pub fn highlight(path: &Path, lines: &[String], cancelled: impl Fn() -> bool) -> Option<Spans> {
    static DATA: OnceLock<(SyntaxSet, Theme)> = OnceLock::new();
    let (syntax, theme) = DATA.get_or_init(|| {
        let mut theme = Theme::default();
        for (selector, index) in [
            ("comment", 1),
            ("string", 2),
            ("constant", 3),
            ("keyword, storage", 4),
            ("entity.name, support.type, variable.other.property", 5),
            ("support.function, entity.name.function", 6),
        ] {
            if let Ok(scope) = ScopeSelectors::from_str(selector) {
                theme.scopes.push(ThemeItem {
                    scope,
                    style: StyleModifier {
                        foreground: Some(Color {
                            r: index,
                            g: 0,
                            b: 0,
                            a: 255,
                        }),
                        ..Default::default()
                    },
                });
            }
        }
        theme.settings.foreground = Some(Color {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        });
        (two_face::syntax::extra_newlines(), theme)
    });
    let name = path.file_name()?.to_str()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let language = syntax
        .find_syntax_by_extension(name)
        .or_else(|| syntax.find_syntax_by_extension(&ext.to_ascii_lowercase()))
        .or_else(|| {
            matches!(ext, "cfg" | "conf")
                .then(|| syntax.find_syntax_by_extension("ini"))
                .flatten()
        })
        .or_else(|| syntax.find_syntax_by_first_line(lines.first()?))?;
    if language.name == "Plain Text" {
        return None;
    }
    let mut parser = HighlightLines::new(language, theme);
    let mut out = Vec::new();
    for line in lines.iter().take(4000) {
        if cancelled() {
            return None;
        }
        if line.len() > 4096 {
            break;
        }
        let source = format!("{line}\n");
        let ranges = match parser.highlight_line(&source, syntax) {
            Ok(ranges) => ranges,
            Err(_) => break,
        };
        let mut at = 0;
        out.push(
            ranges
                .into_iter()
                .filter_map(|(style, text)| {
                    let start = at;
                    at += text.len();
                    (start < line.len()).then_some((start..at.min(line.len()), style.foreground.r))
                })
                .collect(),
        );
    }
    Some(out)
}
