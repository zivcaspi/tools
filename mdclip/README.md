# mdclip

`mdclip` is a one-shot Windows console tool. Copy Markdown, run `mdclip.exe`,
then paste into an app that accepts rich text. It prints a colorized result in
the terminal and exits; there is no clipboard watcher.

Build from this directory with `cargo build --release` (Rust 2024 edition).
The executable is `target\release\mdclip.exe`.

The tool only adds `Rich Text Format` and `HTML Format` when standard Windows
plain text is available, neither rich format is present, and the text has a
clear Markdown signal such as an ATX heading, strong emphasis, explicit link,
multi-item list, closed code fence, pipe table, task marker, or footnote
reference. Both formats preserve table alignment and add thin gridlines, blue
headers, and alternating row fills. Task lists use printable checkboxes.
Footnote references link to their definitions in HTML; RTF uses matching
superscript numbers.
The tool may skip valid but ambiguous Markdown. Raw HTML is pasted as text,
images use their descriptions, and ordinary RTF links use their labels.

The original text, other formats and clipboard ownership are left in place:
mdclip uses [Win32's append behavior][append] and never empties the clipboard.
Win32 writes one format at a time; if the second write fails, mdclip reports
the error and leaves the first format in place rather than clearing anything.
`cargo test` checks detection, rendering and text decoding without reading or
writing the clipboard.

[append]: https://devblogs.microsoft.com/oldnewthing/20210526-00/?p=105252
