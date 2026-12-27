//! What Glut asks of Windows' desktop, where the other systems have a program to ask: the clipboard, what the owner set
//! for the whole system, and a page or a picture opened in the program they use for it. And what a program with a window
//! of its own needs there, so that the commands it starts open none.

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::windows::io::{AsRawHandle as _, OwnedHandle};
use std::os::windows::process::{CommandExt as _, ExitStatusExt as _};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows_sys::Win32::System::Console::{AttachConsole, GetConsoleCP};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_CONSOLE, CREATE_NO_WINDOW, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION,
    STARTF_USESHOWWINDOW, STARTUPINFOW, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_SHOWNORMAL, SystemParametersInfoW,
};

use crate::win::{owned, wide};

/// Text in UTF-16, as the clipboard names it (`CF_UNICODETEXT`).
const UNICODE_TEXT: u32 = 13;
/// How often another program is waited for that has the clipboard open, and how long each time.
const TRIES: usize = 10;
const APART: Duration = Duration::from_millis(10);

/// How long a program may take to have the console it was started with.
const CONSOLE_COMES: Duration = Duration::from_secs(5);

/// Whether this program has a console, seen or not.
pub(crate) fn has_console() -> bool {
    // SAFETY: takes nothing; without a console there is no code page.
    unsafe { GetConsoleCP() != 0 }
}

/// Gives a program with a window of its own a console nobody sees, as every command it starts would else open one on
/// the screen. To be called first thing in its `main`, before anything starts a program.
///
/// Only a program without a window gets such a console from Windows: one is started for it, and this one joins it.
///
/// # Errors
///
/// What the system says; the commands run all the same, each in a window of its own.
pub fn take_unseen_console() -> io::Result<()> {
    if has_console() {
        return Ok(());
    }
    // It waits for its input, which nobody gives it, and ends with it.
    let mut other = Command::new(crate::ambient::system_program("cmd.exe"))
        .args(["/d", "/q", "/k"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let until = Instant::now() + CONSOLE_COMES;
    let joined = loop {
        // SAFETY: takes the number of a process, which its handle here keeps from being another's.
        if unsafe { AttachConsole(other.id()) } != 0 {
            break Ok(());
        }
        let why = io::Error::last_os_error();
        if Instant::now() > until || !matches!(other.try_wait(), Ok(None)) {
            break Err(why);
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    drop(other.stdin.take());
    let _ = other.wait();
    joined
}

/// A program of the command line in a console of its own, which Windows shows in the terminal the owner chose for it.
///
/// The standard library cannot start one: it hands on this program's own input and output, or none, and then the console
/// it would open is nobody's.
#[derive(Debug)]
pub struct InConsole(OwnedHandle);

impl InConsole {
    /// Starts the program of `command` with its words in `folder`, its console on the screen or — `hidden` — not.
    /// Nothing else of `command` counts.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub fn start(command: &Command, folder: &Path, hidden: bool) -> io::Result<Self> {
        let words = std::iter::once(command.get_program()).chain(command.get_args());
        let words: Vec<OsString> = words.map(in_quotes).collect();
        let mut line = wide(&words.join(OsStr::new(" ")));
        let folder = wide(folder.as_os_str());
        // The system would read either up to there.
        if [&line, &folder]
            .iter()
            .any(|text| text[..text.len() - 1].contains(&0))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESHOWWINDOW,
            wShowWindow: if hidden { SW_HIDE } else { SW_SHOWNORMAL } as u16,
            ..Default::default()
        };
        let mut started = PROCESS_INFORMATION::default();
        // SAFETY: every text ends with a zero, the structure says its own size, and all of it lives through the call,
        // which may write into the line.
        let made = unsafe {
            CreateProcessW(
                std::ptr::null(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_NEW_CONSOLE,
                std::ptr::null(),
                folder.as_ptr(),
                &raw const startup,
                &raw mut started,
            )
        };
        if made == 0 {
            return Err(io::Error::last_os_error());
        }
        drop(owned(started.hThread));
        owned(started.hProcess).map(Self)
    }

    /// How it ended; `None` while it runs.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub fn ended(&self) -> io::Result<Option<ExitStatus>> {
        let mut code = 0;
        // SAFETY: the handle is this program's own, with every right.
        unsafe {
            match WaitForSingleObject(self.0.as_raw_handle(), 0) {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 if GetExitCodeProcess(self.0.as_raw_handle(), &raw mut code) != 0 => {
                    Ok(Some(ExitStatus::from_raw(code)))
                }
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}

/// `word` as a command line holds it whole, whatever stands in it.
pub fn in_quotes(word: &OsStr) -> OsString {
    let (quote, backslash) = (u16::from(b'"'), u16::from(b'\\'));
    let mut out = vec![quote];
    let mut backslashes = 0;
    for unit in word.encode_wide() {
        // Backslashes before a quote are doubled, and it gets one of its own.
        if unit == quote {
            out.extend(std::iter::repeat_n(backslash, backslashes + 1));
        }
        backslashes = if unit == backslash {
            backslashes + 1
        } else {
            0
        };
        out.push(unit);
    }
    out.extend(std::iter::repeat_n(backslash, backslashes));
    out.push(quote);
    OsString::from_wide(&out)
}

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
    fn a_word_stays_whole_on_a_command_line() {
        for (word, on_the_line) in [
            (r"C:\a b\x.exe", r#""C:\a b\x.exe""#),
            (r"C:\a b\", r#""C:\a b\\""#),
            (r#"say "hi" \"x\"#, r#""say \"hi\" \\\"x\\""#),
            ("", r#""""#),
        ] {
            assert_eq!(in_quotes(OsStr::new(word)), on_the_line, "{word}");
        }
    }

    #[test]
    fn a_program_in_a_console_of_its_own_reads_and_writes_there_and_says_how_it_ended() {
        // Input and output are the console's, whatever this program's own are.
        let asks = "if ([Console]::IsInputRedirected -or [Console]::IsOutputRedirected) { exit 9 }; \
                    if ((Get-Location).Path -ne $env:SystemRoot) { exit 8 }; exit 7";
        let mut command = Command::new(crate::powershell::program());
        command.args(["-NoLogo", "-NoProfile", "-Command", asks]);
        let windows = std::env::var("SystemRoot").expect("Windows");
        let runs = InConsole::start(&command, Path::new(&windows), true).expect("started");
        let until = Instant::now() + Duration::from_secs(60);
        let ended = loop {
            if let Some(ended) = runs.ended().expect("told") {
                break ended;
            }
            assert!(Instant::now() < until, "it never ends");
            std::thread::sleep(APART);
        };
        assert_eq!(ended.code(), Some(7));
    }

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
