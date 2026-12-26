//! Files and folders that are the owner's alone, each system's way behind one name.
//!
//! Unix says so by the mode a file is made with and by whose it is; Windows by a list of rights, which a file takes
//! from its folder. So on Windows a folder made here names the user alone, and what is made in it needs nothing more.

use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// Makes the folder `dir`, the owner's alone; one that is there is an error.
///
/// # Errors
///
/// What the system says.
pub fn make_dir(dir: &Path) -> io::Result<()> {
    system::make_dir(dir)
}

/// Makes `dir` and the folders above it where they are missing, the owner's alone. One that is there stays as it is.
///
/// # Errors
///
/// What the system says.
pub fn make_dir_all(dir: &Path) -> io::Result<()> {
    if dir.is_dir() || dir.as_os_str().is_empty() {
        return Ok(());
    }
    if let Some(above) = dir.parent() {
        make_dir_all(above)?;
    }
    match make_dir(dir) {
        // Another process made it in between.
        Err(_) if dir.is_dir() => Ok(()),
        made => made,
    }
}

/// [`make_dir_all`], and one that was there is closed to others where the folder itself says who may enter it.
///
/// # Errors
///
/// What the system says.
pub fn make_dir_closed(dir: &Path) -> io::Result<()> {
    make_dir_all(dir)?;
    system::close_dir(dir)
}

/// How a file of the owner's is opened: a new one is theirs alone, one in whose place a link lies is refused, and a
/// pipe or a device there is not waited for. Open it with [`open`].
pub fn options() -> OpenOptions {
    options_of(0o600)
}

/// [`options`] for a file that others may read, by `mode`. Windows knows none: the folder says who may read it.
pub fn options_of(mode: u32) -> OpenOptions {
    system::options(mode)
}

/// Opens `path` with `options` made by [`options`].
///
/// # Errors
///
/// What the system says; a link in the file's place.
pub fn open(path: &Path, options: &OpenOptions) -> io::Result<File> {
    system::open(path, options)
}

/// Opens the file `path` for reading, wherever a link there leads, waiting for no pipe and no device: whoever reads it
/// asks first whether it is a plain file.
///
/// # Errors
///
/// What the system says.
pub fn open_to_look(path: &Path) -> io::Result<File> {
    system::open_to_look(path)
}

/// Whether the file or folder `path`, a link not followed, belongs to the user Glut runs as — on Windows also to the
/// administrators, who may do anything on the machine anyway.
pub fn is_ours(path: &Path) -> bool {
    system::is_ours(path)
}

/// Whether the open `file` belongs to the user Glut runs as.
pub fn is_our_file(file: &File) -> bool {
    system::is_our_file(file)
}

/// Whether `folder` belongs to whom `home` belongs, and not everybody may write in it. Windows is asked for the owner
/// alone, as git asks there: a folder made at a drive's top lets every user of the machine write by itself.
pub fn is_owners_folder(folder: &Path, home: &Path) -> bool {
    system::is_owners_folder(folder, home)
}

/// Whether others than the owner may do anything with a file of `meta`. Windows tells that of no single file: there
/// the folder says it.
pub fn is_open_to_others(meta: &Metadata) -> bool {
    system::is_open_to_others(meta)
}

/// Takes from others what they may do with `file`, where the file itself says it.
///
/// # Errors
///
/// What the system says.
pub fn close_to_others(file: &File) -> io::Result<()> {
    system::close_to_others(file)
}

/// Whether the file `path` of `meta` is a program: one that may be run, on Windows one the system starts by its name.
pub fn is_program(path: &Path, meta: &Metadata) -> bool {
    system::is_program(path, meta)
}

/// The path a program wrote as `bytes`: any on Unix, on Windows one in UTF-8 alone.
pub fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
    system::path_of(bytes)
}

#[cfg(unix)]
mod system {
    use std::ffi::OsString;
    use std::fs::{DirBuilder, File, Metadata, OpenOptions, Permissions};
    use std::io;
    use std::os::unix::ffi::OsStringExt as _;
    use std::os::unix::fs::{
        DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _,
    };
    use std::path::{Path, PathBuf};

    use rustix::fs::OFlags;

    pub(super) fn make_dir(dir: &Path) -> io::Result<()> {
        DirBuilder::new().mode(0o700).create(dir)
    }

    pub(super) fn close_dir(dir: &Path) -> io::Result<()> {
        std::fs::set_permissions(dir, Permissions::from_mode(0o700))
    }

    pub(super) fn options(mode: u32) -> OpenOptions {
        let mut options = OpenOptions::new();
        options
            .mode(mode)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
        options
    }

    pub(super) fn open(path: &Path, options: &OpenOptions) -> io::Result<File> {
        options.open(path)
    }

    pub(super) fn open_to_look(path: &Path) -> io::Result<File> {
        let flags = OFlags::NONBLOCK | OFlags::NOCTTY;
        OpenOptions::new()
            .read(true)
            .custom_flags(flags.bits() as i32)
            .open(path)
    }

    fn is_mine(meta: &Metadata) -> bool {
        meta.uid() == rustix::process::geteuid().as_raw()
    }

    pub(super) fn is_ours(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|meta| is_mine(&meta))
    }

    pub(super) fn is_our_file(file: &File) -> bool {
        file.metadata().is_ok_and(|meta| is_mine(&meta))
    }

    pub(super) fn is_owners_folder(folder: &Path, home: &Path) -> bool {
        match (std::fs::metadata(folder), std::fs::metadata(home)) {
            (Ok(own), Ok(home)) => own.uid() == home.uid() && own.mode() & 0o002 == 0,
            _ => false,
        }
    }

    pub(super) fn is_open_to_others(meta: &Metadata) -> bool {
        meta.mode() & 0o077 != 0
    }

    pub(super) fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
        Some(OsString::from_vec(bytes).into())
    }

    pub(super) fn is_program(_path: &Path, meta: &Metadata) -> bool {
        meta.mode() & 0o111 != 0
    }

    pub(super) fn close_to_others(file: &File) -> io::Result<()> {
        if file.metadata()?.mode() & 0o777 != 0o600 {
            file.set_permissions(Permissions::from_mode(0o600))?;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::{OsStr, c_void};
    use std::fs::{File, Metadata, OpenOptions};
    use std::io;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::{ERROR_CANT_ACCESS_FILE, HANDLE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        EqualSid, GetTokenInformation, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
        WinBuiltinAdministratorsSid,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, READ_CONTROL,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    /// Memory the system gave to be freed with `LocalFree`.
    struct Local(*mut c_void);

    impl Drop for Local {
        fn drop(&mut self) {
            // SAFETY: the system allocated it for the caller, and nobody else frees it.
            unsafe { LocalFree(self.0) };
        }
    }

    /// `text` in UTF-16 with the zero the system's calls end it by.
    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain([0]).collect()
    }

    /// The user this process runs as: a [`TOKEN_USER`], the user's number behind it, at most 68 bytes.
    fn token_user() -> io::Result<[u64; 32]> {
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: the process's own handle is always valid; the token is closed when it is dropped.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call succeeded, so the handle is open and nobody else's.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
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
        Ok(buffer)
    }

    /// The user this process runs as, by the number Windows knows them by (`S-1-5-21-…`).
    fn user() -> io::Result<String> {
        let said = token_user()?;
        let mut text: *mut u16 = std::ptr::null_mut();
        // SAFETY: the system filled the buffer with this structure; the text is freed below.
        let made = unsafe {
            ConvertSidToStringSidW(
                (*said.as_ptr().cast::<TOKEN_USER>()).User.Sid,
                &raw mut text,
            )
        };
        if made == 0 {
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

    pub(super) fn make_dir(dir: &Path) -> io::Result<()> {
        // The user and the system itself (backup, the virus scanner), for the folder and all that comes into it;
        // nothing taken from the folder above.
        let list = wide(OsStr::new(&format!(
            "D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",
            user()?
        )));
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: the text ends with a zero; the descriptor is freed below.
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
        let descriptor = Local(descriptor);
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        let path = wide(dir.as_os_str());
        // SAFETY: the path ends with a zero, and the descriptor lives through the call.
        if unsafe { CreateDirectoryW(path.as_ptr(), &raw const security) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn close_dir(_dir: &Path) -> io::Result<()> {
        Ok(())
    }

    pub(super) fn options(_mode: u32) -> OpenOptions {
        let mut options = OpenOptions::new();
        // Opens a link itself, so that `open` can tell it.
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        options
    }

    pub(super) fn open(path: &Path, options: &OpenOptions) -> io::Result<File> {
        let file = options.open(path)?;
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::from_raw_os_error(ERROR_CANT_ACCESS_FILE as i32));
        }
        Ok(file)
    }

    pub(super) fn open_to_look(path: &Path) -> io::Result<File> {
        File::open(path)
    }

    pub(super) fn is_ours(path: &Path) -> bool {
        OpenOptions::new()
            .access_mode(READ_CONTROL)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .is_ok_and(|file| is_our_file(&file))
    }

    pub(super) fn is_our_file(file: &File) -> bool {
        let mut owner: PSID = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: the handle is open; `owner` points into the descriptor, which is freed below.
        let failed = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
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
        // What a process with an administrator's rights makes belongs to the administrators, whoever ran it.
        // SAFETY: the owner's number is whole and lives through the call.
        if unsafe { IsWellKnownSid(owner, WinBuiltinAdministratorsSid) } != 0 {
            return true;
        }
        // SAFETY: the system filled the buffer with this structure; both numbers live through the call.
        token_user().is_ok_and(|said| unsafe {
            EqualSid(owner, (*said.as_ptr().cast::<TOKEN_USER>()).User.Sid) != 0
        })
    }

    pub(super) fn is_owners_folder(folder: &Path, _home: &Path) -> bool {
        is_ours(folder)
    }

    pub(super) fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
        String::from_utf8(bytes).ok().map(PathBuf::from)
    }

    pub(super) fn is_program(path: &Path, _meta: &Metadata) -> bool {
        let extension = path.extension().and_then(OsStr::to_str).unwrap_or_default();
        ["exe", "com", "cmd", "bat"]
            .iter()
            .any(|own| extension.eq_ignore_ascii_case(own))
    }

    pub(super) fn is_open_to_others(_meta: &Metadata) -> bool {
        false
    }

    pub(super) fn close_to_others(_file: &File) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glut-own-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_is_made_once_and_with_those_above_it() {
        let folder = Folder::new("folders");
        let deep = folder.0.join("a/b/c");
        assert!(make_dir(&deep).is_err());
        make_dir_all(&deep).unwrap();
        make_dir_all(&deep).unwrap();
        assert!(make_dir(&deep).is_err());
        std::fs::write(deep.join("x"), "x").unwrap();
        assert!(make_dir_all(&deep.join("x")).is_err());
        assert!(is_ours(&deep) && !is_ours(&deep.join("missing")));
        assert!(!is_open_to_others(&deep.metadata().unwrap()));
        assert!(is_owners_folder(&deep, &folder.0) && !is_owners_folder(&deep.join("no"), &deep));
    }

    #[test]
    fn a_file_is_ours_alone_and_none_is_opened_through_a_link() {
        let folder = Folder::new("files");
        let path = folder.0.join("own");
        let file = open(&path, options().write(true).create_new(true)).unwrap();
        assert!(is_our_file(&file) && is_ours(&path));
        assert_eq!(path_of(b"a b/\xc3\xa4".to_vec()), Some("a b/\u{e4}".into()));
        assert!(!is_open_to_others(&file.metadata().unwrap()));
        let link = folder.0.join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, &link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&path, &link).unwrap();
        assert!(open(&link, options().read(true)).is_err());
        assert!(open(&path, options().read(true)).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_made_looser_is_closed_and_a_pipe_is_not_waited_for() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = Folder::new("looser");
        let path = folder.0.join("own");
        std::fs::write(&path, "x").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let file = open(&path, options().read(true)).unwrap();
        assert!(is_open_to_others(&file.metadata().unwrap()));
        close_to_others(&file).unwrap();
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(!is_owners_folder(&folder.0, &std::env::temp_dir()));
        make_dir_closed(&folder.0).unwrap();
        assert!(is_owners_folder(&folder.0, &std::env::temp_dir()));
        let pipe = folder.0.join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        // Returns at once: with nobody writing, a plain open would wait for ever.
        let opened = open(&pipe, options().read(true)).unwrap();
        assert!(!opened.metadata().unwrap().is_file());
    }
}
