use std::{io, ptr, slice};

use windows_sys::{
    Win32::{
        Foundation::{GetLastError, GlobalFree, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
                RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT},
        },
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
    },
    w,
};

use crate::markdown;

const RTF: *const u16 = w!("Rich Text Format");
const HTML: *const u16 = w!("HTML Format");
const RTF_NO_OBJECTS: *const u16 = w!("Rich Text Format Without Objects");
const RTF_AS_TEXT: *const u16 = w!("Rich Text Format As Text");

pub fn run() -> io::Result<()> {
    anstream::println!("\x1b[36mChecking the clipboard for Markdown...\x1b[0m");
    let formats = [
        register(RTF)?,
        register(HTML)?,
        register(RTF_NO_OBJECTS)?,
        register(RTF_AS_TEXT)?,
    ];

    let window = Opener::new()?;
    let clipboard = Clipboard::open(&window)?;
    let outcome = enrich(formats, available, read_text, append_rich_text);
    let close = clipboard.close();
    let outcome = match (outcome, close) {
        (Ok(outcome), Ok(())) => outcome,
        (Err(error), Ok(())) | (Ok(_), Err(error)) => return Err(error),
        (Err(error), Err(close)) => return Err(io::Error::other(format!("{error}; {close}"))),
    };
    match outcome {
        Outcome::Appended => {
            anstream::println!("\x1b[32mAdded RTF and HTML to the clipboard.\x1b[0m")
        }
        Outcome::AlreadyRich => skip("RTF or HTML is already present."),
        Outcome::NoText => skip("No standard Windows plain text is available."),
        Outcome::NotMarkdown => skip("Plain text does not clearly look like Markdown."),
    }
    Ok(())
}

fn skip(reason: &str) {
    anstream::println!("\x1b[33mSkipped:\x1b[0m {reason}");
}

fn register(name: *const u16) -> io::Result<u32> {
    let format = unsafe { RegisterClipboardFormatW(name) };
    if format == 0 {
        return Err(win_error("RegisterClipboardFormatW"));
    }
    Ok(format)
}

enum Outcome {
    Appended,
    AlreadyRich,
    NoText,
    NotMarkdown,
}

fn enrich(
    formats: [u32; 4],
    available: impl Fn(u32) -> bool,
    read_text: impl FnOnce() -> io::Result<String>,
    append: impl FnOnce([u32; 2], &str) -> io::Result<()>,
) -> io::Result<Outcome> {
    let has_rich_text = || formats.into_iter().any(&available);
    if has_rich_text() {
        return Ok(Outcome::AlreadyRich);
    }
    if ![CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT]
        .map(u32::from)
        .into_iter()
        .any(&available)
    {
        return Ok(Outcome::NoText);
    }

    let text = read_text()?;
    if !markdown::looks_like_markdown(&text) {
        return Ok(Outcome::NotMarkdown);
    }
    // The source may have supplied more formats while handling delayed text rendering.
    if has_rich_text() {
        return Ok(Outcome::AlreadyRich);
    }
    append([formats[0], formats[1]], &text)?;
    Ok(Outcome::Appended)
}

fn append_rich_text([rtf_format, html_format]: [u32; 2], text: &str) -> io::Result<()> {
    anstream::println!("\x1b[36mMarkdown detected; rendering RTF and HTML...\x1b[0m");
    let rtf = GlobalBuffer::new(&markdown::render_rtf(text))?;
    let html = GlobalBuffer::new(&markdown::render_html(text)?)?;

    // Win32 preserves the original owner and data when adding formats without EmptyClipboard.
    rtf.append(rtf_format, "SetClipboardData(RTF)")?;
    html.append(html_format, "SetClipboardData(HTML); RTF was already added")
}

fn available(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) != 0 }
}

fn read_text() -> io::Result<String> {
    // Windows synthesizes Unicode from CF_TEXT/CF_OEMTEXT using its own code-page rules.
    let memory = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT)) };
    if memory.is_null() {
        return Err(win_error("GetClipboardData(CF_UNICODETEXT)"));
    }
    let len = unsafe { GlobalSize(memory) };
    if len == 0 {
        return Err(win_error("GlobalSize(CF_UNICODETEXT)"));
    }
    if len > isize::MAX as usize {
        return Err(io::Error::other("Clipboard text is too large to read"));
    }
    let data = unsafe { GlobalLock(memory) }.cast::<u16>();
    if data.is_null() {
        return Err(win_error("GlobalLock(CF_UNICODETEXT)"));
    }
    let decoded = decode_text(unsafe { slice::from_raw_parts(data, len / 2) });
    unlock(memory)?;
    decoded
}

fn decode_text(units: &[u16]) -> io::Result<String> {
    let end = units.iter().position(|&unit| unit == 0).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Clipboard text is not NUL-terminated",
        )
    })?;
    String::from_utf16(&units[..end])
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn unlock(memory: HGLOBAL) -> io::Result<()> {
    // GlobalUnlock returns zero both on failure and when the lock count reaches zero.
    if unsafe { GlobalUnlock(memory) == 0 && GetLastError() != 0 } {
        return Err(win_error("GlobalUnlock"));
    }
    Ok(())
}

fn win_error(operation: &str) -> io::Error {
    let error = io::Error::last_os_error();
    io::Error::other(format!("{operation}: {error}"))
}

struct Opener(HWND);

impl Opener {
    fn new() -> io::Result<Self> {
        let window = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if window.is_null() {
            return Err(win_error("CreateWindowExW"));
        }
        Ok(Self(window))
    }
}

impl Drop for Opener {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

struct Clipboard<'a> {
    _window: &'a Opener,
    open: bool,
}

impl<'a> Clipboard<'a> {
    fn open(window: &'a Opener) -> io::Result<Self> {
        if unsafe { OpenClipboard(window.0) } == 0 {
            return Err(win_error("OpenClipboard"));
        }
        Ok(Self {
            _window: window,
            open: true,
        })
    }

    fn close(mut self) -> io::Result<()> {
        if unsafe { CloseClipboard() } == 0 {
            return Err(win_error("CloseClipboard"));
        }
        self.open = false;
        Ok(())
    }
}

impl Drop for Clipboard<'_> {
    fn drop(&mut self) {
        if self.open {
            unsafe { CloseClipboard() };
        }
    }
}

struct GlobalBuffer(HGLOBAL);

impl GlobalBuffer {
    fn new(bytes: &[u8]) -> io::Result<Self> {
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
        if memory.is_null() {
            return Err(win_error("GlobalAlloc"));
        }
        let buffer = Self(memory);
        let data = unsafe { GlobalLock(memory) }.cast::<u8>();
        if data.is_null() {
            return Err(win_error("GlobalLock"));
        }
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len()) };
        unlock(memory)?;
        Ok(buffer)
    }

    fn append(mut self, format: u32, operation: &str) -> io::Result<()> {
        if unsafe { SetClipboardData(format, self.0) }.is_null() {
            return Err(win_error(operation));
        }
        self.0 = ptr::null_mut(); // The system owns the handle after a successful write.
        Ok(())
    }
}

impl Drop for GlobalBuffer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { GlobalFree(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const FORMATS: [u32; 4] = [0xC000, 0xC001, 0xC002, 0xC003];

    #[test]
    fn existing_or_delayed_rich_formats_prevent_append() {
        let already_rich = enrich(
            FORMATS,
            |id| id == FORMATS[1],
            || panic!("existing HTML should prevent reading"),
            |_, _| panic!("existing HTML should prevent writing"),
        );
        assert!(matches!(already_rich, Ok(Outcome::AlreadyRich)));

        let delayed_rtf = Cell::new(false);
        let became_rich = enrich(
            FORMATS,
            |id| id == u32::from(CF_TEXT) || (id == FORMATS[0] && delayed_rtf.get()),
            || {
                delayed_rtf.set(true);
                Ok("# Heading".into())
            },
            |_, _| panic!("delayed RTF should prevent writing"),
        );
        assert!(matches!(became_rich, Ok(Outcome::AlreadyRich)));
    }

    #[test]
    fn oem_text_can_trigger_append_but_plain_prose_does_not() {
        let available = |id| id == u32::from(CF_OEMTEXT);
        let markdown = enrich(
            FORMATS,
            available,
            || Ok("## Heading".into()),
            |ids, text| {
                assert_eq!(ids, FORMATS[..2]);
                assert_eq!(text, "## Heading");
                Ok(())
            },
        );
        assert!(matches!(markdown, Ok(Outcome::Appended)));
        let prose = enrich(
            FORMATS,
            available,
            || Ok("Ordinary text.".into()),
            |_, _| panic!("plain prose should not be written"),
        );
        assert!(matches!(prose, Ok(Outcome::NotMarkdown)));
    }

    #[test]
    fn clipboard_text_requires_a_terminator_and_valid_utf16() {
        assert_eq!(decode_text(&[0xD83E, 0xDD80, 0, 0xD800]).unwrap(), "🦀");
        assert!(decode_text(&[b'a' as u16]).is_err());
        assert!(decode_text(&[0xD800, 0]).is_err());
    }
}
