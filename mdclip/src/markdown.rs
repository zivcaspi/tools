use std::{fmt::Write as _, io};

use pulldown_cmark::{
    CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, html,
};

fn parser(text: &str) -> Parser<'_> {
    Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH)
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
            Event::Start(Tag::Strong | Tag::Strikethrough) => return true,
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

    #[test]
    fn requires_clear_markdown_syntax() {
        for text in [
            "# Heading\r\n\r\nA paragraph.",
            "**bold**",
            "[label](https://example.com)",
            "1. first\r\n2. second",
            "~~~rust\r\nlet answer = 42;\r\n~~~~",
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
        ] {
            assert!(!looks_like_markdown(text), "{text:?}");
        }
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
