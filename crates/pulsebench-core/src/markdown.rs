//! A small, bounded Markdown reader for the preview pane.
//!
//! It covers what the application contract lists: headings, bold, italic,
//! inline code, links, bullet and numbered lists with nesting, checklists,
//! tables, fenced code and rules. It is line based, never recurses and never
//! panics on malformed input; anything it does not recognise is plain text.

/// One run of inline text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    /// Plain text.
    Text(String),
    /// `**bold**`.
    Bold(String),
    /// `*italic*`.
    Italic(String),
    /// `` `code` ``.
    Code(String),
    /// `[label](url)`.
    Link {
        /// The visible text.
        label: String,
        /// The target, exactly as written.
        url: String,
    },
}

/// What introduces a list item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// `-` or `*`.
    Bullet,
    /// `1.`, with the written number.
    Number(u32),
    /// `- [ ]` (false) or `- [x]` (true).
    Check(bool),
}

/// One block of the document, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// `#` to `######`.
    Heading {
        /// 1 to 6.
        level: u8,
        /// The heading text.
        spans: Vec<Inline>,
    },
    /// Consecutive text lines, joined with spaces.
    Paragraph(Vec<Inline>),
    /// One list item.
    ListItem {
        /// Nesting depth, 0 for top level, capped at `MAX_DEPTH`.
        depth: u8,
        /// The item's marker.
        marker: Marker,
        /// The item text.
        spans: Vec<Inline>,
    },
    /// A fenced code block.
    Code {
        /// The text after the opening fence, possibly empty.
        lang: String,
        /// The lines between the fences, joined with `\n`.
        text: String,
    },
    /// A pipe table.
    Table {
        /// The first row.
        header: Vec<String>,
        /// The rows after the separator.
        rows: Vec<Vec<String>>,
    },
    /// `---` or `***`.
    Rule,
}

/// Deepest list nesting reported.
pub const MAX_DEPTH: u8 = 8;

/// A selectable plain-text preview for toolkit text views.
pub fn plain_document(source: &str) -> String {
    parse(source)
        .into_iter()
        .map(|block| match block {
            Block::Heading { spans, .. } | Block::Paragraph(spans) => plain(&spans),
            Block::ListItem { depth, marker, spans } => {
                let prefix = match marker {
                    Marker::Bullet => "•".to_owned(),
                    Marker::Number(number) => format!("{number}."),
                    Marker::Check(true) => "☑".to_owned(),
                    Marker::Check(false) => "☐".to_owned(),
                };
                format!("{}{prefix} {}", "  ".repeat(usize::from(depth)), plain(&spans))
            }
            Block::Code { text, .. } => text,
            Block::Rule => "────────".to_owned(),
            Block::Table { header, rows } => std::iter::once(header)
                .chain(rows)
                .map(|row| row.join(" │ "))
                .collect::<Vec<_>>()
                .join("\n"),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The text of a span list without any markup.
pub fn plain(spans: &[Inline]) -> String {
    let mut out = String::new();
    for span in spans {
        out.push_str(match span {
            Inline::Text(t) | Inline::Bold(t) | Inline::Italic(t) | Inline::Code(t) => t,
            Inline::Link { label, .. } => label,
        });
    }
    out
}

fn push_text(spans: &mut Vec<Inline>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text(last)) = spans.last_mut() {
        last.push_str(text);
    } else {
        spans.push(Inline::Text(text.to_string()));
    }
}

/// `[label](url)` at the start of `rest`: the span and the bytes consumed.
fn link_at(rest: &str) -> Option<(Inline, usize)> {
    let close = rest.find(']')?;
    let after = rest.get(close + 1..)?;
    if !after.starts_with('(') {
        return None;
    }
    let end = after.find(')')?;
    let label = rest.get(1..close)?;
    let url = after.get(1..end)?;
    Some((
        Inline::Link {
            label: label.to_string(),
            url: url.to_string(),
        },
        close + 1 + end + 1,
    ))
}

/// A span delimited by `mark` at the start of `rest`: the inner text and the
/// bytes consumed. Empty inner text is not a span.
fn delimited<'a>(rest: &'a str, mark: &str) -> Option<(&'a str, usize)> {
    let inner_start = mark.len();
    let close = rest.get(inner_start..)?.find(mark)?;
    if close == 0 {
        return None;
    }
    let inner = rest.get(inner_start..inner_start + close)?;
    Some((inner, inner_start + close + mark.len()))
}

/// Splits one line of text into inline spans.
pub fn inline(text: &str) -> Vec<Inline> {
    let mut spans = Vec::new();
    let mut plain_from = 0usize;
    let mut at = 0usize;
    while at < text.len() {
        let rest = &text[at..];
        let found = if rest.starts_with("**") {
            delimited(rest, "**").map(|(t, n)| (Inline::Bold(t.to_string()), n))
        } else if rest.starts_with('*') {
            delimited(rest, "*").map(|(t, n)| (Inline::Italic(t.to_string()), n))
        } else if rest.starts_with('`') {
            delimited(rest, "`").map(|(t, n)| (Inline::Code(t.to_string()), n))
        } else if rest.starts_with('[') {
            link_at(rest)
        } else {
            None
        };
        match found {
            Some((span, consumed)) => {
                push_text(&mut spans, &text[plain_from..at]);
                spans.push(span);
                at += consumed;
                plain_from = at;
            }
            None => {
                // Advance one whole character so slicing stays on boundaries.
                at += rest.chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    push_text(&mut spans, &text[plain_from..]);
    spans
}

fn heading(line: &str) -> Option<Block> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = line.get(level..)?;
    let text = rest.strip_prefix(' ')?;
    Some(Block::Heading {
        level: level as u8,
        spans: inline(text.trim()),
    })
}

fn list_item(line: &str) -> Option<Block> {
    let indent = line.bytes().take_while(|b| *b == b' ').count();
    let rest = line.get(indent..)?;
    let depth = u8::try_from(indent / 2).unwrap_or(MAX_DEPTH).min(MAX_DEPTH);
    if let Some(body) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* ")) {
        let (marker, text) = if let Some(t) = body.strip_prefix("[ ] ") {
            (Marker::Check(false), t)
        } else if let Some(t) = body
            .strip_prefix("[x] ")
            .or_else(|| body.strip_prefix("[X] "))
        {
            (Marker::Check(true), t)
        } else {
            (Marker::Bullet, body)
        };
        return Some(Block::ListItem {
            depth,
            marker,
            spans: inline(text.trim()),
        });
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let number: u32 = rest.get(..digits)?.parse().ok()?;
    let text = rest.get(digits..)?.strip_prefix(". ")?;
    Some(Block::ListItem {
        depth,
        marker: Marker::Number(number),
        spans: inline(text.trim()),
    })
}

fn cells(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(|cell| cell.trim().to_string()).collect()
}

fn is_separator(row: &[String]) -> bool {
    !row.is_empty()
        && row
            .iter()
            .all(|cell| !cell.is_empty() && cell.bytes().all(|b| b == b'-' || b == b':'))
}

fn is_rule(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 3 && (t.bytes().all(|b| b == b'-') || t.bytes().all(|b| b == b'*'))
}

/// Parses a whole document into blocks.
pub fn parse(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph = String::new();
    let mut lines = source.lines().peekable();

    fn flush(paragraph: &mut String, blocks: &mut Vec<Block>) {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(inline(paragraph)));
            paragraph.clear();
        }
    }

    while let Some(line) = lines.next() {
        if let Some(lang) = line.trim_start().strip_prefix("```") {
            flush(&mut paragraph, &mut blocks);
            let mut text = String::new();
            for code_line in lines.by_ref() {
                if code_line.trim_start().starts_with("```") {
                    break;
                }
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(code_line);
            }
            blocks.push(Block::Code {
                lang: lang.trim().to_string(),
                text,
            });
        } else if line.trim().is_empty() {
            flush(&mut paragraph, &mut blocks);
        } else if let Some(block) = heading(line) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(block);
        } else if is_rule(line) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Rule);
        } else if line.trim_start().starts_with('|') {
            flush(&mut paragraph, &mut blocks);
            let header = cells(line);
            let mut rows = Vec::new();
            while let Some(next) = lines.peek() {
                if !next.trim_start().starts_with('|') {
                    break;
                }
                let row = cells(next);
                lines.next();
                if !(rows.is_empty() && is_separator(&row)) {
                    rows.push(row);
                }
            }
            blocks.push(Block::Table { header, rows });
        } else if let Some(block) = list_item(line) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(block);
        } else {
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(line.trim());
        }
    }
    flush(&mut paragraph, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{generate, Profile, DEFAULT_SEED};

    #[test]
    fn inline_spans() {
        assert_eq!(
            inline("a **b** *c* `d` [e](f) g"),
            vec![
                Inline::Text("a ".into()),
                Inline::Bold("b".into()),
                Inline::Text(" ".into()),
                Inline::Italic("c".into()),
                Inline::Text(" ".into()),
                Inline::Code("d".into()),
                Inline::Text(" ".into()),
                Inline::Link {
                    label: "e".into(),
                    url: "f".into()
                },
                Inline::Text(" g".into()),
            ]
        );
    }

    #[test]
    fn unclosed_markup_is_plain_text() {
        for text in ["**open", "*", "`tick", "[label](", "[x", "****", "a * b"] {
            assert_eq!(plain(&inline(text)), text, "{text:?}");
        }
    }

    #[test]
    fn non_ascii_never_splits_a_character() {
        let text = "日本語 **太字** 👩‍💻 `コード` مرحبا";
        let spans = inline(text);
        assert!(spans.contains(&Inline::Bold("太字".into())));
        assert!(spans.contains(&Inline::Code("コード".into())));
    }

    #[test]
    fn blocks_of_a_fixture_note() {
        let fixture = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        let blocks = parse(&fixture.notes[0].body);
        assert!(matches!(blocks[0], Block::Heading { level: 1, .. }));
        assert!(blocks.iter().any(|b| matches!(b, Block::Heading { level: 2, .. })));
        assert!(blocks.iter().any(|b| matches!(
            b,
            Block::ListItem { depth: 1, marker: Marker::Bullet, .. }
        )));
        assert!(blocks.iter().any(|b| matches!(
            b,
            Block::ListItem { marker: Marker::Number(2), .. }
        )));
        assert!(blocks.iter().any(|b| matches!(
            b,
            Block::ListItem { marker: Marker::Check(true), .. }
        )));
        assert!(blocks.iter().any(|b| matches!(
            b,
            Block::ListItem { marker: Marker::Check(false), .. }
        )));
        let table = blocks.iter().find_map(|b| match b {
            Block::Table { header, rows } => Some((header, rows)),
            _ => None,
        });
        let (header, rows) = table.unwrap();
        assert_eq!(header, &vec!["Metric".to_string(), "Value".to_string()]);
        assert_eq!(rows.len(), 2);
        assert!(blocks.iter().any(|b| matches!(b, Block::Code { lang, .. } if lang == "rust")));
        assert!(blocks.iter().any(|b| match b {
            Block::Paragraph(spans) => spans.iter().any(|s| matches!(s, Inline::Link { .. })),
            _ => false,
        }));
    }

    #[test]
    fn every_fixture_note_parses() {
        let fixture = generate(Profile::Bench, DEFAULT_SEED).unwrap();
        for note in &fixture.notes {
            assert!(!parse(&note.body).is_empty(), "{}", note.id);
        }
    }

    #[test]
    fn hostile_input_does_not_panic() {
        let deep = " ".repeat(10_000) + "- deep";
        let long = "*".repeat(50_000);
        for source in [
            "", "```", "```\nnever closed", "|", "||||", "| a |\n| --- |", "######## too many",
            "1234567890123. overflow", "\u{0}\u{1}\u{2}", deep.as_str(), long.as_str(),
        ] {
            let _ = parse(source);
        }
        assert!(matches!(
            parse(&deep)[0],
            Block::ListItem { depth: MAX_DEPTH, .. }
        ));
    }
}
