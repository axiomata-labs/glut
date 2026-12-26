//! What Glut asks of Windows' desktop, where the other systems have a program to ask: the clipboard, what the owner set
//! for the whole system, and a page or a picture opened in the program they use for it.

use std::ffi::{OsStr, c_void};
use std::io;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SW_SHOWNORMAL, SystemParametersInfoW,
};

use crate::win::wide;

/// Text in UTF-16, as the clipboard names it (`CF_UNICODETEXT`).
const UNICODE_TEXT: u32 = 13;
/// How often another program is waited for that has the clipboard open, and how long each time.
const TRIES: usize = 10;
const APART: Duration = Duration::from_millis(10);

/// The clipboard, open for this program alone until dropped.
struct Clipboard;

impl Clipboard {
    fn open() -> io::Result<Self> {
        for _ in 0..TRIES {
            // SAFETY: no window owns it, which the call allows.
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Ok(Self);
            }
            std::thread::sleep(APART);
        }
        Err(io::Error::last_os_error())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: this program opened it.
        unsafe { CloseClipboard() };
    }
}

/// Memory of the kind the clipboard takes, freed unless it took it.
struct Shared(HGLOBAL);

impl Shared {
    fn holding(units: &[u16]) -> io::Result<Self> {
        // SAFETY: as much memory as is copied; it is locked while written, and `units` lies elsewhere.
        unsafe {
            let shared = Self(GlobalAlloc(GMEM_MOVEABLE, size_of_val(units)));
            let place = if shared.0.is_null() {
                std::ptr::null_mut()
            } else {
                GlobalLock(shared.0).cast::<u16>()
            };
            if place.is_null() {
                return Err(io::Error::last_os_error());
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), place, units.len());
            GlobalUnlock(shared.0);
            Ok(shared)
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: nobody took it, so it is still this program's.
            unsafe { GlobalFree(self.0) };
        }
    }
}

/// Puts `text` on the clipboard.
///
/// # Errors
///
/// What the system says: another program holds the clipboard, or there is none (a session without a desktop).
pub fn copy(text: &str) -> io::Result<()> {
    let mut shared = Shared::holding(&wide(OsStr::new(text)))?;
    let _open = Clipboard::open()?;
    // SAFETY: the clipboard is open; the memory holds text that ends with a zero, and is the clipboard's once taken.
    let taken =
        unsafe { EmptyClipboard() != 0 && !SetClipboardData(UNICODE_TEXT, shared.0).is_null() };
    if !taken {
        return Err(io::Error::last_os_error());
    }
    shared.0 = std::ptr::null_mut();
    Ok(())
}

/// Opens `what` — a web address, a file — in the program the owner uses for it.
///
/// # Errors
///
/// What the system says: there is no such program, or it does not start.
pub fn open(what: &OsStr) -> io::Result<()> {
    let (verb, what) = (wide(OsStr::new("open")), wide(what));
    let none = std::ptr::null();
    // SAFETY: both texts end with a zero and outlive the call.
    let said = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            what.as_ptr(),
            none,
            none,
            SW_SHOWNORMAL,
        )
    };
    // By its own rule: up to 32 is an error.
    if said as usize > 32 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Whether the owner turned Windows' animations off (Accessibility, "Animation effects").
pub fn reduces_motion() -> bool {
    let mut animates = 1_i32;
    // SAFETY: the call writes one number of this size.
    let told = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&raw mut animates).cast::<c_void>(),
            0,
        )
    };
    told != 0 && animates == 0
}

/// The languages the owner reads Windows in, the first one first, as `de-DE`.
pub fn languages() -> Vec<String> {
    let (mut count, mut len) = (0_u32, 0_u32);
    let ask = |count: &mut u32, buffer: *mut u16, len: &mut u32| {
        // SAFETY: the buffer is none, for its length alone, or holds `len` units.
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, count, buffer, len) != 0 }
    };
    if !ask(&mut count, std::ptr::null_mut(), &mut len) {
        return Vec::new();
    }
    let mut names = vec![0_u16; len as usize];
    if !ask(&mut count, names.as_mut_ptr(), &mut len) {
        return Vec::new();
    }
    names
        .split(|unit| *unit == 0)
        .filter(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_says_its_languages() {
        let languages = languages();
        assert!(!languages.is_empty());
        assert!(
            languages
                .iter()
                .all(|name| name.is_ascii() && !name.contains('\0'))
        );
        reduces_motion();
    }
}
