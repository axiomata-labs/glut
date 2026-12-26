//! The security environment Windows makes for a command (Windows 11 24H2 and later): a program started in one reaches
//! only what the environment was told ([`super::spec`]), and so does all it starts.
//!
//! Its calls lie in `processmodel.dll`, looked for at run time: an older Windows, and a Windows Server, has none.

use std::ffi::{CStr, c_void};
use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{FARPROC, HANDLE, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::WindowsProgramming::IsApiSetImplemented;
use windows_sys::core::{HRESULT, w};

use super::places::Places;
use super::spec;

/// What the calls lie in is there where Windows says it has this set of them.
const CALLS: &CStr = c"api-win-appmodel-processmodel~securityenvironment";
/// What an environment can do, as Windows tells it: to keep single places shut. Without that a `.env` would lie open.
const SHUTS_PLACES: u64 = 1;
/// What helps an owner whose Windows makes none.
const WHAT_HELPS: &str =
    "Glut's sandbox needs Windows 11 24H2 or later with its updates (September 2026 and after)";

/// The program is started in the environment behind this attribute (35, handed in): named in no header of Microsoft's.
pub(super) const ATTRIBUTE: u32 = 35 | 0x0002_0000;

type Create = unsafe extern "system" fn(*const c_void, u32, u32, *mut HANDLE) -> HRESULT;
type Support = unsafe extern "system" fn(*mut u64) -> HRESULT;
type Close = unsafe extern "system" fn(HANDLE);

struct Calls {
    create: Create,
    support: Support,
    close: Close,
}

/// The calls, where this Windows has them.
fn calls() -> Option<&'static Calls> {
    static FOUND: OnceLock<Option<Calls>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            // SAFETY: the text ends with a zero.
            if unsafe { IsApiSetImplemented(CALLS.as_ptr().cast()) } == 0 {
                return None;
            }
            // SAFETY: the name ends with a zero; the library is the system's own and stays loaded, never let go.
            let library = unsafe {
                LoadLibraryExW(
                    w!("processmodel.dll"),
                    null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            };
            if library.is_null() {
                return None;
            }
            let create = call(library, c"CreateProcessSecurityEnvironment")?;
            let support = call(library, c"QueryProcessSecurityEnvironmentSupport")?;
            let close = call(library, c"CloseProcessSecurityEnvironment")?;
            // SAFETY: each type is the call's own declaration in Microsoft's `processmodel.h`.
            Some(unsafe {
                Calls {
                    create: std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(
                        create,
                    ),
                    support: std::mem::transmute::<unsafe extern "system" fn() -> isize, Support>(
                        support,
                    ),
                    close: std::mem::transmute::<unsafe extern "system" fn() -> isize, Close>(
                        close,
                    ),
                }
            })
        })
        .as_ref()
}

fn call(library: HMODULE, name: &CStr) -> FARPROC {
    // SAFETY: the library is loaded and the name ends with a zero.
    unsafe { GetProcAddress(library, name.as_ptr().cast()) }
}

/// Whether Windows makes one here (tried once), else why not.
pub(super) fn ready() -> Result<(), &'static str> {
    static TRIED: OnceLock<Result<(), String>> = OnceLock::new();
    let tried = TRIED.get_or_init(|| {
        let calls = calls().ok_or(WHAT_HELPS)?;
        let mut can = 0;
        // SAFETY: the call writes one number.
        let told = unsafe { (calls.support)(&raw mut can) };
        if told < 0 {
            return Err(refused(told));
        }
        if can & SHUTS_PLACES == 0 {
            return Err(format!(
                "this Windows cannot keep single files shut; {WHAT_HELPS}"
            ));
        }
        // It may have the calls and refuse them, as a Windows Server does.
        Environment::new(&Places::default()).map(drop)
    });
    tried.as_ref().copied().map_err(String::as_str)
}

/// What to say of a call refused with `code`.
fn refused(code: HRESULT) -> String {
    let said = std::io::Error::from_raw_os_error(code);
    format!("Windows makes no sandbox here ({said}); {WHAT_HELPS}")
}

/// One environment. What runs in it keeps its fence only while this is there: it goes after the last program in it.
pub(super) struct Environment {
    handle: HANDLE,
    close: Close,
}

impl Environment {
    /// One in which a program reaches `places` and no network.
    ///
    /// # Errors
    ///
    /// Windows makes none, or not for these places: the command must not run.
    pub(super) fn new(places: &Places) -> Result<Self, String> {
        let calls = calls().ok_or(WHAT_HELPS)?;
        let told = spec::of(places)?;
        let size = u32::try_from(told.len()).map_err(|_| "too many places to hold")?;
        let mut handle = null_mut();
        // SAFETY: the text and its length belong together, and the call writes one handle.
        let made = unsafe { (calls.create)(told.as_ptr().cast(), size, 0, &raw mut handle) };
        if made < 0 || handle.is_null() {
            return Err(refused(made));
        }
        Ok(Self {
            handle,
            close: calls.close,
        })
    }

    /// What [`ATTRIBUTE`] is given.
    pub(super) fn handle(&self) -> &HANDLE {
        &self.handle
    }
}

impl Drop for Environment {
    fn drop(&mut self) {
        // SAFETY: the handle is this one's own, and closed once.
        unsafe { (self.close)(self.handle) };
    }
}
