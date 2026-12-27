//! What more than one of Glut's modules asks of Windows: whose something is, who may use what is made here, handles
//! and memory given back whichever way a function ends.

use std::ffi::{OsStr, c_void};
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Component, Path, Prefix};

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_OBJECT_TYPE,
};
use windows_sys::Win32::Security::{
    ACE_HEADER, ACL, EqualSid, GetAce, GetSidSubAuthority, GetSidSubAuthorityCount,
    GetTokenInformation, IsWellKnownSid, LABEL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SYSTEM_MANDATORY_LABEL_ACE, TOKEN_QUERY,
    TOKEN_USER, TokenUser, WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, SetDefaultDllDirectories,
};
use windows_sys::Win32::System::SystemServices::{
    SECURITY_MANDATORY_MEDIUM_RID, SYSTEM_MANDATORY_LABEL_ACE_TYPE,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
};

/// Memory the system gave to be freed with `LocalFree`.
struct Local(*mut c_void);

impl Local {
    /// What it holds, where the system wrote a text there.
    fn text(&self) -> String {
        let units = self.0.cast::<u16>();
        // SAFETY: the callers' calls write UTF-16 that ends with a zero.
        unsafe {
            let len = (0..).take_while(|&at| *units.add(at) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(units, len))
        }
    }
}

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

/// `path` in UTF-16 for a call that makes or asks about what lies there: whole, in the one form (`\\?\C:\…`) in which
/// Windows takes more than 260 signs.
///
/// # Errors
///
/// What the system says of an empty path.
pub(crate) fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
    let whole = std::path::absolute(path)?;
    let kind = match whole.components().next() {
        Some(Component::Prefix(prefix)) => Some(prefix.kind()),
        _ => None,
    };
    let text = wide(whole.as_os_str());
    let (begins, rest) = match kind {
        Some(Prefix::Disk(_)) => (r"\\?\", &text[..]),
        Some(Prefix::UNC(..)) => (r"\\?\UNC\", &text[2..]),
        _ => ("", &text[..]),
    };
    Ok(begins.encode_utf16().chain(rest.iter().copied()).collect())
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

/// The user the program `process` runs as: a [`TOKEN_USER`], the user's number behind it, at most 68 bytes. It points to
/// that number by its address, so it stays where the system wrote it.
struct User(Box<[u64; 32]>);

impl User {
    fn of(process: HANDLE) -> io::Result<Self> {
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: the caller's handle is open; the token is closed when it is dropped.
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = owned(token)?;
        let mut buffer = Box::new([0_u64; 32]);
        let mut len = 0;
        // SAFETY: the buffer and its length belong together.
        let read = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size_of_val(&*buffer) as u32,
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
        Ok(Local(text.cast()).text())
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

/// Whether what the open `handle` names, a thing of `kind`, says of itself that programs with less trust than usual may
/// not write it. Such a program, one in a sandbox or a browser's page, cannot say so of what it makes.
pub(crate) fn is_trusted(handle: HANDLE, kind: SE_OBJECT_TYPE) -> bool {
    let mut labels: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: the caller's handle is open; `labels` points into the descriptor, which is freed below.
    let failed = unsafe {
        GetSecurityInfo(
            handle,
            kind,
            LABEL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut labels,
            &raw mut descriptor,
        )
    };
    if failed != 0 {
        return false;
    }
    let _descriptor = Local(descriptor);
    let mut label: *mut c_void = std::ptr::null_mut();
    // SAFETY: the list is whole and lives as long as its descriptor; none is asked for nothing.
    if labels.is_null() || unsafe { GetAce(labels, 0, &raw mut label) } == 0 {
        return false;
    }
    // SAFETY: every entry begins with its header, which says what the rest is; a label ends with the number of its
    // level, whose last part is how far it reaches.
    unsafe {
        if u32::from((*label.cast::<ACE_HEADER>()).AceType) != SYSTEM_MANDATORY_LABEL_ACE_TYPE {
            return false;
        }
        let entry = label.cast::<SYSTEM_MANDATORY_LABEL_ACE>();
        let level: PSID = (&raw mut (*entry).SidStart).cast();
        let parts = *GetSidSubAuthorityCount(level);
        parts > 0
            && *GetSidSubAuthority(level, u32::from(parts) - 1)
                >= SECURITY_MANDATORY_MEDIUM_RID.cast_unsigned()
    }
}

/// The user this runs as may do anything with what is made, nobody else may do anything. A program of theirs that runs
/// with less trust than usual, as a browser's pages do, neither reads nor writes it ([`is_trusted`]).
pub(crate) const OURS_ALONE: &str = "O:{user}D:P(A;;GA;;;{user})S:(ML;;NWNR;;;ME)";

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

/// The number of the user this process runs as, as Windows writes it (`S-1-5-21-…`).
///
/// # Errors
///
/// What the system says.
pub(crate) fn user() -> io::Result<String> {
    User::ours()?.text()
}

/// From now on this program loads a library by its name from the system's folder and its own alone: not from the folder
/// it was started in, which may be a project, nor from one on the `PATH`.
pub(crate) fn load_from_known_places() {
    // SAFETY: takes no pointers. It fails on no Windows that Glut runs on.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) };
}

/// Whether nobody but the user this process runs as, the system and the administrators is named in the rights of the
/// file or folder `path`: as an entry of its own, or one it takes from its folder.
pub(crate) fn is_closed(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, READ_CONTROL};

    let opened = std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path);
    let (Ok(file), Ok(ours)) = (opened, User::ours().and_then(|ours| ours.text())) else {
        return false;
    };
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: the handle is open; the descriptor is freed below.
    let failed = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut descriptor,
        )
    };
    if failed != 0 {
        return false;
    }
    let descriptor = Local(descriptor);
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: the descriptor is whole; the text is freed below.
    let written = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &raw mut text,
            std::ptr::null_mut(),
        )
    };
    if written == 0 {
        return false;
    }
    let list = Local(text.cast()).text();
    // The administrator every Windows is born with has a short name in such a list.
    let born = if ours.ends_with("-500") { "LA" } else { "SY" };
    // `D:P(A;OICI;FA;;;SY)(…)`: whom an entry names is its last part.
    let named: Vec<&str> = list
        .split('(')
        .skip(1)
        .filter_map(|entry| entry.split(')').next()?.rsplit(';').next())
        .collect();
    !named.is_empty()
        && named
            .iter()
            .all(|who| [ours.as_str(), born, "SY", "BA"].contains(who))
}
