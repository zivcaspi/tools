use std::{fmt::Write as _, io};

use pulldown_cmark::{
    Alignment, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, html,
};

fn parser(text: &str) -> Parser<'_> {
    Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES)
}

pub fn looks_like_markdown(text: &str) -> bool {
    let mut list_items = Vec::new();
    for (event, span) in parser(text).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { .. })
                if text[span.start..span.end].trim_start().starts_with('#') =>
            {
                return true;
            }
            Event::Start(Tag::Strong | Tag::Strikethrough | Tag::Table(_)) => return true,
            Event::Start(Tag::Link {
                link_type:
                    LinkType::Inline | LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut,
                ..
            }) => return true,
            Event::Start(Tag::List(_)) => list_items.push(0),
            Event::End(TagEnd::List(_)) => {
                list_items.pop();
            }
            Event::Start(Tag::Item) => {
                if let Some(count) = list_items.last_mut() {
                    *count += 1;
                    if *count == 2 {
                        return true;
                    }
                }
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => {
                let mut lines = text[span].trim_end().lines();
                if let (Some(first), Some(last)) = (lines.next(), lines.next_back()) {
                    let opener = first.trim_start();
                    let Some(&fence) = opener.as_bytes().first() else {
                        continue;
                    };
                    let width = opener.bytes().take_while(|&b| b == fence).count();
                    let closer = last.trim();
                    if matches!(fence, b'`' | b'~')
                        && closer.len() >= width
                        && closer.bytes().all(|b| b == fence)
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn safe_link(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "mailto"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    })
}

pub fn render_html(text: &str) -> io::Result<Vec<u8>> {
    let mut fragment = String::from("<div>");
    let mut links = Vec::new();
    html::push_html(
        &mut fragment,
        parser(text).filter_map(|event| match event {
            Event::Html(text) | Event::InlineHtml(text) => Some(Event::Text(text)),
            Event::Start(Tag::Link { ref dest_url, .. }) => {
                let keep = safe_link(dest_url);
                links.push(keep);
                keep.then_some(event)
            }
            Event::End(TagEnd::Link) => links.pop().unwrap_or(false).then_some(event),
            Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
            _ => Some(event),
        }),
    );
    fragment.push_str("</div>");
    wrap_cf_html(&fragment)
}

fn wrap_cf_html(fragment: &str) -> io::Result<Vec<u8>> {
    const BEFORE: &str = "<html><head><meta charset=\"utf-8\"></head><body><!--StartFragment-->";
    const AFTER: &str = "<!--EndFragment--></body></html>";
    let header = |html, end, start_fragment, end_fragment| {
        format!(
            "Version:1.0\r\nStartHTML:{html:010}\r\nEndHTML:{end:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n"
        )
    };
    let start_html = header(0, 0, 0, 0).len();
    let start_fragment = start_html + BEFORE.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + AFTER.len();
    if end_html as u64 > 9_999_999_999 {
        return Err(io::Error::other(
            "HTML exceeds the CF_HTML offset field width",
        ));
    }
    let mut bytes = header(start_html, end_html, start_fragment, end_fragment).into_bytes();
    bytes.extend_from_slice(BEFORE.as_bytes());
    bytes.extend_from_slice(fragment.as_bytes());
    bytes.extend_from_slice(AFTER.as_bytes());
    bytes.push(0);
    Ok(bytes)
}

pub fn render_rtf(text: &str) -> Vec<u8> {
    let mut rtf = Rtf {
        output: String::from(
            r"{\rtf1\ansi\ansicpg1252\deff0\uc1{\fonttbl{\f0 Calibri;}{\f1 Consolas;}}\f0\fs22 ",
        ),
        ..Rtf::default()
    };
    for event in parser(text) {
        rtf.event(event);
    }
    rtf.output.push('}');
    let mut bytes = rtf.output.into_bytes();
    bytes.push(0);
    bytes
}

#[derive(Default)]
struct Rtf {
    output: String,
    paragraph: bool,
    quotes: usize,
    lists: Vec<Option<u64>>,
    table: RtfTable,
}

#[derive(Default)]
struct RtfTable {
    alignments: Vec<Alignment>,
    column: usize,
    header: bool,
}

impl Rtf {
    fn start_paragraph(&mut self, list_item: bool) {
        if self.paragraph {
            return;
        }
        self.paragraph = true;
        let indent = (self.quotes + self.lists.len()) * 360;
        write!(self.output, "\\pard\\li{indent}").unwrap();
        self.output
            .push_str(if list_item { r"\fi-360 " } else { " " });
    }

    fn end_paragraph(&mut self) {
        if self.paragraph {
            self.output.push_str("\\par\n");
            self.paragraph = false;
        }
    }

    fn start_table_row(&mut self, header: bool) {
        const TABLE_WIDTH: usize = 9_000; // Twips (6.25 inches).
        self.table.header = header;
        self.table.column = 0;
        let indent = (self.quotes + self.lists.len()) * 360;
        let columns = self.table.alignments.len();
        let width = (TABLE_WIDTH.saturating_sub(indent) / columns).max(1);
        write!(self.output, "\\trowd\\trgaph80\\trleft{indent}").unwrap();
        if header {
            self.output.push_str(r"\trhdr");
        }
        for column in 1..=columns {
            write!(self.output, "\\cellx{}", indent + column * width).unwrap();
        }
        self.output.push('\n');
    }

    fn start_table_cell(&mut self) {
        let alignment = match self.table.alignments[self.table.column] {
            Alignment::Center => r"\qc ",
            Alignment::Right => r"\qr ",
            Alignment::Left | Alignment::None => r"\ql ",
        };
        self.table.column += 1;
        self.paragraph = true;
        self.output.push_str(r"\pard\intbl");
        self.output.push_str(alignment);
        if self.table.header {
            self.output.push_str(r"{\b ");
        }
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(Tag::Paragraph | Tag::HtmlBlock) => self.start_paragraph(false),
            Event::Start(Tag::Heading { level, .. }) => {
                self.start_paragraph(false);
                let size = match level {
                    HeadingLevel::H1 => 36,
                    HeadingLevel::H2 => 30,
                    HeadingLevel::H3 => 26,
                    _ => 22,
                };
                write!(self.output, "{{\\b\\fs{size} ").unwrap();
            }
            Event::Start(Tag::CodeBlock(_)) => {
                self.start_paragraph(false);
                self.output.push_str(r"{\f1 ");
            }
            Event::End(TagEnd::Heading(_) | TagEnd::CodeBlock) => {
                self.output.push('}');
                self.end_paragraph();
            }
            Event::End(TagEnd::Paragraph | TagEnd::HtmlBlock | TagEnd::Item) => {
                self.end_paragraph()
            }
            Event::Start(Tag::BlockQuote(_)) => {
                self.end_paragraph();
                self.quotes += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                self.end_paragraph();
                self.quotes -= 1;
            }
            Event::Start(Tag::List(first)) => {
                self.end_paragraph();
                self.lists.push(first);
            }
            Event::End(TagEnd::List(_)) => {
                self.lists.pop();
            }
            Event::Start(Tag::Table(alignments)) => {
                self.end_paragraph();
                self.table.alignments = alignments;
            }
            Event::Start(Tag::TableHead) => self.start_table_row(true),
            Event::Start(Tag::TableRow) => self.start_table_row(false),
            Event::Start(Tag::TableCell) => self.start_table_cell(),
            Event::End(TagEnd::TableCell) => {
                if self.table.header {
                    self.output.push('}');
                }
                self.output.push_str(r"\cell ");
                self.paragraph = false;
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => self.output.push_str("\\row\n"),
            Event::End(TagEnd::Table) => self.output.push_str("\\pard\n"),
            Event::Start(Tag::Item) => {
                self.start_paragraph(true);
                if let Some(Some(number)) = self.lists.last_mut() {
                    write!(self.output, "{number}.\\tab ").unwrap();
                    *number = number.saturating_add(1);
                } else {
                    self.output.push_str(r"\bullet\tab ");
                }
            }
            Event::Start(Tag::Strong) => self.output.push_str(r"{\b "),
            Event::Start(Tag::Emphasis) => self.output.push_str(r"{\i "),
            Event::Start(Tag::Strikethrough) => self.output.push_str(r"{\strike "),
            Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => {
                self.output.push('}');
            }
            Event::Code(code) => {
                self.start_paragraph(false);
                self.output.push_str(r"{\f1 ");
                self.text(&code);
                self.output.push('}');
            }
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                self.start_paragraph(false);
                self.text(&text);
            }
            Event::SoftBreak => self.output.push(' '),
            Event::HardBreak => self.output.push_str(r"\line "),
            Event::Rule => {
                self.end_paragraph();
                self.output.push_str(r"\pard\brdrb\brdrs\brdrw10\par ");
            }
            _ => {}
        }
    }

    fn text(&mut self, text: &str) {
        for unit in text.encode_utf16() {
            match unit {
                0x5C | 0x7B | 0x7D => {
                    self.output.push('\\');
                    self.output.push(char::from(unit as u8));
                }
                0x09 => self.output.push_str(r"\tab "),
                0x0A => self.output.push_str(r"\line "),
                0x0D => {}
                0x20..=0x7E => self.output.push(char::from(unit as u8)),
                _ => write!(self.output, "\\u{}?", unit as i16).unwrap(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLES: &str = r#"
| Query | Duration | Detail |
| :--- | ---: | :---: |
| `union` (cached ∪ live \| where false) | 2:17 | **Failed** |
| Planning |  | 07:51 → 07:52 |

Between tables.

| Week | Queries |
| --- | --- |
| Dec 20 | 3 |
"#;

    #[test]
    fn requires_clear_markdown_syntax() {
        for text in [
            "# Heading\r\n\r\nA paragraph.",
            "**bold**",
            "[label](https://example.com)",
            "1. first\r\n2. second",
            "~~~rust\r\nlet answer = 42;\r\n~~~~",
            "| Stage | Duration |\r\n| --- | --- |\r\n| Plan | 2:17 |",
        ] {
            assert!(looks_like_markdown(text), "{text:?}");
        }
        for text in [
            "",
            "plain text and https://example.com",
            "#hashtag",
            "1. One numbered sentence.",
            "A divider\n\n---",
            "`one inline code span`",
            "```rust\nUnclosed fence",
            "    **indented code**",
            "| Stage | Duration |\n| Plan | 2:17 |",
        ] {
            assert!(!looks_like_markdown(text), "{text:?}");
        }
    }

    #[test]
    fn html_preserves_table_structure_and_inline_formatting() {
        let html = String::from_utf8(render_html(TABLES).unwrap()).unwrap();
        assert_eq!(html.matches("<table>").count(), 2);
        assert_eq!(html.matches("<tr>").count(), 5);
        assert!(html.contains(r#"<th style="text-align: right">Duration</th>"#));
        assert!(html.contains(
            r#"<td style="text-align: left"><code>union</code> (cached ∪ live | where false)</td>"#
        ));
        assert!(html.contains(r#"<td style="text-align: center"><strong>Failed</strong></td>"#));
        assert!(html.contains(r#"<td style="text-align: right"></td>"#));
        assert!(html.contains("</table>\n<p>Between tables.</p>\n<table>"));
    }

    #[test]
    fn rtf_preserves_table_rows_cells_and_inline_formatting() {
        let rtf = String::from_utf8(render_rtf(TABLES)).unwrap();
        let mut rows = rtf.split(r"\trowd").skip(1);
        for (columns, header) in [(3, true), (3, false), (3, false), (2, true), (2, false)] {
            let (row, _) = rows.next().unwrap().split_once("\\row\n").unwrap();
            assert_eq!(row.contains(r"\trhdr"), header);
            assert_eq!(row.matches(r"\cellx").count(), columns);
            assert_eq!(row.matches(r"\cell ").count(), columns);
            assert_eq!(row.matches(r"\pard\intbl").count(), columns);
        }
        assert!(rows.next().is_none());
        assert!(rtf.contains(r"\qr {\b Duration}\cell "));
        assert!(rtf.contains(r"{\f1 union} (cached \u8746? live | where false)\cell "));
        assert!(rtf.contains(r"\qc {\b Failed}\cell "));
        assert!(rtf.contains(r"\qr \cell "));
        assert!(rtf.contains(r"\qc 07:51 \u8594? 07:52\cell "));
        assert!(rtf.contains("\\row\n\\pard"));
        assert!(rtf.contains("Between tables.\\par\n\\trowd"));
    }

    #[test]
    fn cf_html_offsets_address_utf8_bytes_and_exclude_the_terminator() {
        let bytes = render_html("# café 🦀").unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        let offset = |key| {
            text.lines()
                .find_map(|line| line.strip_prefix(key))
                .unwrap()
                .parse::<usize>()
                .unwrap()
        };
        let start = offset("StartFragment:");
        let end = offset("EndFragment:");
        assert!(bytes[offset("StartHTML:")..start].starts_with(b"<html>"));
        assert!(bytes[..start].ends_with(b"<!--StartFragment-->"));
        assert_eq!(
            &bytes[start..end],
            "<div><h1>café 🦀</h1>\n</div>".as_bytes()
        );
        assert_eq!(
            &bytes[end..offset("EndHTML:")],
            b"<!--EndFragment--></body></html>"
        );
        assert_eq!(&bytes[offset("EndHTML:")..], &[0]);
    }

    #[test]
    fn html_escapes_markup_and_does_not_emit_active_clipboard_content() {
        let html = String::from_utf8(
            render_html("# <script>x</script> & [bad](javascript:alert%281%29) [good](https://example.com/?a=1&b=2) ![alt](https://example.com/a.png)")
                .unwrap(),
        )
        .unwrap();
        assert!(html.contains("&lt;script&gt;x&lt;/script&gt; &amp; bad"));
        assert!(html.contains(r#"<a href="https://example.com/?a=1&amp;b=2">good</a> alt"#));
        assert!(!html.contains("<img"));
        assert!(!html.contains("javascript:"));
    }

    #[test]
    fn rtf_uses_signed_utf16_and_escapes_control_characters() {
        let rtf = String::from_utf8(render_rtf("# **café 🦀**\n\n`{\\}`")).unwrap();
        assert!(rtf.contains(r"{\b\fs36 {\b caf\u233? \u-10178?\u-8832?}}"));
        assert!(rtf.contains(r"{\f1 \{\\\}}"));
        assert!(rtf.is_ascii());
        assert!(rtf.ends_with("}\0"));
    }
}
