//! What more than one of Glut's modules asks of Windows: whose something is, who may use what is made here, handles
//! and memory given back whichever way a function ends.

use std::ffi::{OsStr, c_void};
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_OBJECT_TYPE,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
};

/// Memory the system gave to be freed with `LocalFree`.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: the system allocated it for the caller, and nobody else frees it.
        unsafe { LocalFree(self.0) };
    }
}

/// `text` in UTF-16 with the zero the system's calls end it by.
pub(crate) fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// The handle a call gave, ours to close, or why there is none.
///
/// # Errors
///
/// What the system said of the call just made.
pub(crate) fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so the handle is open and nobody else's.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// The running program `id`, opened for `access`.
///
/// # Errors
///
/// What the system says: there is none, or it is not ours to open.
pub(crate) fn program(id: u32, access: PROCESS_ACCESS_RIGHTS) -> io::Result<OwnedHandle> {
    // SAFETY: takes no pointers.
    owned(unsafe { OpenProcess(access, 0, id) })
}

/// The user the program `process` runs as: a [`TOKEN_USER`], the user's number behind it, at most 68 bytes.
struct User([u64; 32]);

impl User {
    fn of(process: HANDLE) -> io::Result<Self> {
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: the caller's handle is open; the token is closed when it is dropped.
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = owned(token)?;
        let mut buffer = [0_u64; 32];
        let mut len = 0;
        // SAFETY: the buffer and its length belong together.
        let read = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size_of_val(&buffer) as u32,
                &raw mut len,
            )
        };
        if read == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(User(buffer))
    }

    /// The user this process runs as.
    fn ours() -> io::Result<Self> {
        // SAFETY: a process's own handle is always there.
        Self::of(unsafe { GetCurrentProcess() })
    }

    /// The user's number, inside this buffer.
    fn number(&self) -> PSID {
        // SAFETY: the system filled the buffer with this structure.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }

    fn is(&self, other: PSID) -> bool {
        // SAFETY: the caller's number is whole, and both live through the call.
        unsafe { EqualSid(self.number(), other) != 0 }
    }

    /// The number as Windows writes it (`S-1-5-21-…`).
    fn text(&self) -> io::Result<String> {
        let mut text: *mut u16 = std::ptr::null_mut();
        // SAFETY: the number lives through the call; the text is freed below.
        if unsafe { ConvertSidToStringSidW(self.number(), &raw mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let text = Local(text.cast());
        let units = text.0.cast::<u16>();
        // SAFETY: the text ends with a zero.
        Ok(unsafe {
            let len = (0..).take_while(|&at| *units.add(at) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(units, len))
        })
    }
}

/// Whether the open program `process` runs as the user this one runs as.
pub(crate) fn is_our_program(process: &OwnedHandle) -> bool {
    match (User::of(process.as_raw_handle()), User::ours()) {
        (Ok(theirs), Ok(ours)) => ours.is(theirs.number()),
        _ => false,
    }
}

/// Whether what the open `handle` names, a thing of `kind`, belongs to the user this process runs as, or to the
/// administrators: what a process with their rights makes is theirs, whoever ran it.
pub(crate) fn is_ours(handle: HANDLE, kind: SE_OBJECT_TYPE) -> bool {
    let mut owner: PSID = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: the caller's handle is open; `owner` points into the descriptor, which is freed below.
    let failed = unsafe {
        GetSecurityInfo(
            handle,
            kind,
            OWNER_SECURITY_INFORMATION,
            &raw mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut descriptor,
        )
    };
    if failed != 0 || owner.is_null() {
        return false;
    }
    let _descriptor = Local(descriptor);
    // SAFETY: the owner's number is whole and lives through the call.
    if unsafe { IsWellKnownSid(owner, WinBuiltinAdministratorsSid) } != 0 {
        return true;
    }
    User::ours().is_ok_and(|ours| ours.is(owner))
}

/// Who may use something that is made.
pub(crate) struct Rights(Local);

impl Rights {
    /// Those of `list`, in Windows' own way of writing them, `{user}` in it the user this process runs as.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub(crate) fn of(list: &str) -> io::Result<Self> {
        let list = wide(OsStr::new(&list.replace("{user}", &User::ours()?.text()?)));
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: the text ends with a zero; the descriptor is freed when this is dropped.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                list.as_ptr(),
                SDDL_REVISION_1,
                &raw mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if made == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Rights(Local(descriptor)))
    }

    /// As the calls that make something take them; good only while `self` lives.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: 0,
        }
    }
}
