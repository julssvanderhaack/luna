//! Markdown as blocks the window can draw (PRV-39): headings, paragraphs,
//! lists, code, quotes, tables and rules, with the text of each cut into
//! runs that share a style. Parsed by `pulldown-cmark`; nothing of HTML is
//! interpreted, a tag in the text is shown as it is written.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

/// A run of text in one style.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// `inline code`: drawn in the monospace font.
    pub code: bool,
    /// Where it leads: clicked, it opens in the browser (PRV-39).
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// `level` is 1 to 6.
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Paragraph(Vec<Span>),
    /// A fenced or indented block; `lang` is what follows the fence.
    Code {
        lang: String,
        text: String,
    },
    /// `start` is the number of the first item of a numbered list. Each
    /// item is blocks again: a paragraph, a list inside…
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
    /// A row is its cells.
    Table {
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Rule,
}

enum Frame {
    Blocks(Vec<Block>),
    List { start: Option<u64>, items: Vec<Vec<Block>> },
}

#[derive(Default)]
struct Builder {
    /// What is open: the document, then quotes, lists and items inside it.
    stack: Vec<Frame>,
    spans: Vec<Span>,
    bold: u32,
    italic: u32,
    strike: u32,
    links: Vec<String>,
    code: Option<(String, String)>,
    row: Vec<Vec<Span>>,
    head: Vec<Vec<Span>>,
    rows: Vec<Vec<Vec<Span>>>,
}

impl Builder {
    fn push(&mut self, block: Block) {
        if let Some(Frame::Blocks(b)) = self.stack.last_mut() {
            b.push(block);
        }
    }

    /// Text outside a paragraph (an item of a tight list) is one all the same.
    fn flush(&mut self) {
        if !self.spans.is_empty() {
            let spans = std::mem::take(&mut self.spans);
            self.push(Block::Paragraph(spans));
        }
    }

    fn text(&mut self, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        let span = Span {
            text: text.to_string(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            link: self.links.last().cloned(),
        };
        // Runs in the same style are one run.
        match self.spans.last_mut() {
            Some(last) if (last.bold, last.italic, last.strike, last.code) == (span.bold, span.italic, span.strike, span.code) && last.link == span.link => {
                last.text.push_str(&span.text);
            }
            _ => self.spans.push(span),
        }
    }

    fn close_blocks(&mut self) -> Vec<Block> {
        self.flush();
        match self.stack.pop() {
            Some(Frame::Blocks(b)) => b,
            _ => Vec::new(),
        }
    }
}

/// PRV-39: the blocks of a Markdown text.
pub fn parse(text: &str) -> Vec<Block> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut b = Builder {
        stack: vec![Frame::Blocks(Vec::new())],
        ..Builder::default()
    };
    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph | Tag::Heading { .. } | Tag::HtmlBlock | Tag::Table(_) => b.flush(),
                Tag::BlockQuote(_) | Tag::Item => {
                    b.flush();
                    b.stack.push(Frame::Blocks(Vec::new()));
                }
                Tag::List(start) => {
                    b.flush();
                    b.stack.push(Frame::List { start, items: Vec::new() });
                }
                Tag::CodeBlock(kind) => {
                    b.flush();
                    let lang = match kind {
                        // `rust,ignore` and the like: the first word is the language.
                        CodeBlockKind::Fenced(info) => info.split([' ', ',']).next().unwrap_or("").to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    b.code = Some((lang, String::new()));
                }
                Tag::Emphasis => b.italic += 1,
                Tag::Strong => b.bold += 1,
                Tag::Strikethrough => b.strike += 1,
                // A picture is not fetched: its description leads to it.
                Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => b.links.push(dest_url.to_string()),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph | TagEnd::HtmlBlock => b.flush(),
                TagEnd::Heading(level) => {
                    let spans = std::mem::take(&mut b.spans);
                    b.push(Block::Heading { level: level as u8, spans });
                }
                TagEnd::BlockQuote(_) => {
                    let inside = b.close_blocks();
                    b.push(Block::Quote(inside));
                }
                TagEnd::Item => {
                    let inside = b.close_blocks();
                    if let Some(Frame::List { items, .. }) = b.stack.last_mut() {
                        items.push(inside);
                    }
                }
                TagEnd::List(_) => {
                    if let Some(Frame::List { start, items }) = b.stack.pop() {
                        b.push(Block::List { start, items });
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some((lang, text)) = b.code.take() {
                        let text = text.strip_suffix('\n').unwrap_or(&text).to_string();
                        b.push(Block::Code { lang, text });
                    }
                }
                TagEnd::TableCell => {
                    let cell = std::mem::take(&mut b.spans);
                    b.row.push(cell);
                }
                TagEnd::TableHead => b.head = std::mem::take(&mut b.row),
                TagEnd::TableRow => {
                    let row = std::mem::take(&mut b.row);
                    b.rows.push(row);
                }
                TagEnd::Table => {
                    let (head, rows) = (std::mem::take(&mut b.head), std::mem::take(&mut b.rows));
                    b.push(Block::Table { head, rows });
                }
                TagEnd::Emphasis => b.italic = b.italic.saturating_sub(1),
                TagEnd::Strong => b.bold = b.bold.saturating_sub(1),
                TagEnd::Strikethrough => b.strike = b.strike.saturating_sub(1),
                TagEnd::Link | TagEnd::Image => {
                    b.links.pop();
                }
                _ => {}
            },
            Event::Text(t) => match b.code.as_mut() {
                Some((_, code)) => code.push_str(&t),
                None => b.text(&t, false),
            },
            Event::Code(t) => b.text(&t, true),
            Event::Html(t) | Event::InlineHtml(t) => b.text(&t, false),
            // A line break in the source is a space; two spaces before it,
            // or a backslash, a real break.
            Event::SoftBreak => b.text(" ", false),
            Event::HardBreak => b.text("\n", false),
            Event::Rule => {
                b.flush();
                b.push(Block::Rule);
            }
            Event::TaskListMarker(done) => b.text(if done { "☑ " } else { "☐ " }, false),
            Event::FootnoteReference(name) => b.text(&format!("[{name}]"), false),
            _ => {}
        }
    }
    b.flush();
    match b.stack.into_iter().next() {
        Some(Frame::Blocks(blocks)) => blocks,
        _ => Vec::new(),
    }
}

/// The text of some spans with no styles: for the tests, and for whoever
/// wants to search or copy it.
pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str) -> Span {
        Span {
            text: text.to_string(),
            ..Span::default()
        }
    }

    #[test]
    fn prv_39_headings_and_paragraphs() {
        let b = parse("# Título\n\nUn párrafo\nen dos líneas.\n\n### Tercero\n");
        assert_eq!(
            b,
            [
                Block::Heading {
                    level: 1,
                    spans: vec![span("Título")]
                },
                Block::Paragraph(vec![span("Un párrafo en dos líneas.")]),
                Block::Heading {
                    level: 3,
                    spans: vec![span("Tercero")]
                },
            ]
        );
        assert!(parse("").is_empty());
    }

    #[test]
    fn prv_39_styles_inside_a_paragraph() {
        let b = parse("normal *cursiva* **negrita** ***ambas*** `código` ~~tachado~~");
        let Block::Paragraph(spans) = &b[0] else {
            panic!("{b:?}");
        };
        let styled: Vec<(&str, bool, bool, bool, bool)> = spans
            .iter()
            .filter(|s| s.text.trim() != "")
            .map(|s| (s.text.as_str(), s.italic, s.bold, s.code, s.strike))
            .collect();
        assert_eq!(
            styled,
            [
                ("normal ", false, false, false, false),
                ("cursiva", true, false, false, false),
                ("negrita", false, true, false, false),
                ("ambas", true, true, false, false),
                ("código", false, false, true, false),
                ("tachado", false, false, false, true),
            ]
        );
        assert_eq!(plain(spans), "normal cursiva negrita ambas código tachado");
    }

    #[test]
    fn prv_39_links_carry_where_they_lead() {
        let b = parse("Ver [la **web**](https://example.org/a) y ![foto](img/a.png).");
        let Block::Paragraph(spans) = &b[0] else {
            panic!("{b:?}");
        };
        assert_eq!(spans[0], span("Ver "));
        assert_eq!((spans[1].text.as_str(), spans[1].link.as_deref()), ("la ", Some("https://example.org/a")));
        assert_eq!(
            (spans[2].text.as_str(), spans[2].bold, spans[2].link.as_deref()),
            ("web", true, Some("https://example.org/a"))
        );
        assert_eq!(spans[3], span(" y "));
        assert_eq!((spans[4].text.as_str(), spans[4].link.as_deref()), ("foto", Some("img/a.png")));
        assert_eq!(spans[5], span("."));
    }

    #[test]
    fn prv_39_lists() {
        let b = parse("- uno\n- dos\n  - dentro\n\n3. tres\n4. cuatro\n");
        let para = |t: &str| Block::Paragraph(vec![span(t)]);
        assert_eq!(
            b,
            [
                Block::List {
                    start: None,
                    items: vec![
                        vec![para("uno")],
                        vec![
                            para("dos"),
                            Block::List {
                                start: None,
                                items: vec![vec![para("dentro")]]
                            }
                        ],
                    ]
                },
                Block::List {
                    start: Some(3),
                    items: vec![vec![para("tres")], vec![para("cuatro")]]
                },
            ]
        );
        // Boxes of a task list are drawn as characters.
        let tasks = parse("- [x] hecho\n- [ ] por hacer\n");
        let Block::List { items, .. } = &tasks[0] else {
            panic!("{tasks:?}");
        };
        assert_eq!(items[0], [para("☑ hecho")]);
        assert_eq!(items[1], [para("☐ por hacer")]);
    }

    #[test]
    fn prv_39_code_blocks() {
        let b = parse("```rust,ignore\nfn main() {\n    let *a* = 1;\n}\n```\n\n    sangrado\n");
        assert_eq!(
            b,
            [
                Block::Code {
                    lang: "rust".into(),
                    text: "fn main() {\n    let *a* = 1;\n}".into()
                },
                Block::Code {
                    lang: String::new(),
                    text: "sangrado".into()
                },
            ]
        );
    }

    #[test]
    fn prv_39_quotes_rules_tables_and_breaks() {
        let b = parse("> cita\n> sigue\n\n---\n\n| a | b |\n|---|---|\n| 1 | **2** |\n\nuno  \ndos\n");
        assert_eq!(b[0], Block::Quote(vec![Block::Paragraph(vec![span("cita sigue")])]));
        assert_eq!(b[1], Block::Rule);
        let Block::Table { head, rows } = &b[2] else {
            panic!("{b:?}");
        };
        assert_eq!(head.iter().map(|c| plain(c)).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(plain(&rows[0][0]), "1");
        assert!(rows[0][1][0].bold);
        assert_eq!(b[3], Block::Paragraph(vec![span("uno\ndos")]));
    }

    #[test]
    fn prv_39_html_is_shown_not_run() {
        let b = parse("antes <b>no negrita</b>\n\n<script>alert(1)</script>\n");
        let all: String = b
            .iter()
            .map(|blk| match blk {
                Block::Paragraph(s) => plain(s),
                _ => String::new(),
            })
            .collect();
        assert!(all.contains("<b>no negrita</b>"));
        assert!(all.contains("<script>alert(1)</script>"));
        assert!(b.iter().all(|blk| matches!(blk, Block::Paragraph(s) if s.iter().all(|s| !s.bold))));
    }
}
