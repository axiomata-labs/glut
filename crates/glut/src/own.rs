//! Files and folders that are the owner's alone, each system's way behind one name.
//!
//! Unix says so by the mode a file is made with and by whose it is; Windows by a list of rights, which a file takes
//! from its folder. So on Windows a folder made here names the user alone, and what is made in it needs nothing more.

use std::ffi::OsStr;
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::folder::{Entry, Folder};
use crate::paths::Real as _;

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

/// [`make_dir_all`], and one that was there is closed to others.
///
/// # Errors
///
/// What the system says; on Windows also where the folder, or something in it that was open to others, belongs to
/// somebody else.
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
/// What the system says; a link in the file's place, or one on the way to it that leads to another machine
/// ([`crate::paths::stays_here`]).
pub fn open(path: &Path, options: &OpenOptions) -> io::Result<File> {
    system::open(path, options)
}

/// Opens the file `path` for reading, wherever a link there leads but to another machine
/// ([`crate::paths::stays_here`]), waiting for no pipe and no device: whoever reads it asks first whether it is a plain
/// file.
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

/// Whether `path`, a link not followed, still names the open `file`.
pub fn is_at(file: &File, path: &Path) -> bool {
    matches!((system::number(file), system::number_at(path)), (Ok(open), Ok(named)) if open == named)
}

/// Whether `one` and `other` are two names of one file or folder, a link not followed.
pub fn is_same(one: &Path, other: &Path) -> bool {
    matches!((system::number_at(one), system::number_at(other)), (Ok(one), Ok(other)) if one == other)
}

/// Writes `bytes` as the file at `path` below the folder `top`, a program where it `runs`: each folder from the one
/// above it, made where it is missing and none through a link, and what stands in the file's place taken away first —
/// a link itself, never what it leads to, and folders where no file is left in them.
///
/// # Errors
///
/// What the system says; a folder with something in it in the file's place, or a link in a folder's.
pub fn write_below(top: &Path, path: &str, bytes: &[u8], runs: bool) -> io::Result<()> {
    let (parts, name) = below(path)?;
    let top = Folder::open(&top.real()?)?;
    let folder = parts
        .into_iter()
        .try_fold(top, |at, part| at.made(part.as_ref()))?;
    let name = name.as_ref();
    if folder.has(name) {
        match folder.entry(name)? {
            Entry::Folder(..) => remove_hollow(&folder, name, MOST_DEEP)?,
            _ => folder.remove(name)?,
        }
    }
    let mut file = folder.new_file(name)?;
    io::Write::write_all(&mut file, bytes)?;
    system::readable(&file, runs)
}

/// How deep folders without a file may lie in one another where a file is to stand.
const MOST_DEEP: u8 = 64;

/// Removes the folder `name` of `parent` with the folders in it, `deep` below one another at most. Git knows no folder
/// without a file: what is left of one whose files went stands in nobody's way.
fn remove_hollow(parent: &Folder, name: &OsStr, deep: u8) -> io::Result<()> {
    let full = || io::Error::from(io::ErrorKind::IsADirectory);
    let deeper = deep.checked_sub(1).ok_or_else(full)?;
    {
        let folder = parent.folder(name)?;
        let inner: Vec<_> = folder.names()?.collect::<io::Result<_>>()?;
        for name in inner {
            match folder.entry(&name)? {
                Entry::Folder(..) => remove_hollow(&folder, &name, deeper)?,
                _ => return Err(full()),
            }
        }
    }
    parent.remove_folder(name)
}

/// Removes the file or link at `path` below the folder `top`, each folder on the way from the one above it and none
/// through a link. One that is not there is gone already.
///
/// # Errors
///
/// What the system says; a link in a folder's place.
pub fn remove_below(top: &Path, path: &str) -> io::Result<()> {
    let (parts, name) = below(path)?;
    let top = Folder::open(&top.real()?)?;
    let mut parts = parts.into_iter();
    let gone = parts
        .try_fold(top, |at, part| at.folder(part.as_ref()))
        .and_then(|folder| folder.remove(name.as_ref()));
    match gone {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        gone => gone,
    }
}

/// The folders on the way of `path`, one below another, and its name.
fn below(path: &str) -> io::Result<(Vec<&str>, &str)> {
    let (parents, name) = path.rsplit_once('/').unwrap_or(("", path));
    let parts: Vec<&str> = parents.split('/').filter(|part| !part.is_empty()).collect();
    let plain = |part: &str| !part.is_empty() && part != "." && part != "..";
    if !plain(name)
        || !parts.iter().all(|part| plain(part))
        || crate::paths::is_read_otherwise(path)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((parts, name))
}

/// Opens the file at `path` below the folder `top` for reading, each folder from the one above it and none through a
/// link: whoever puts a link where one was leads nowhere. `None` where it is no plain file.
pub fn open_below(top: &Path, path: &str) -> Option<File> {
    let (parents, name) = path.rsplit_once('/').unwrap_or(("", path));
    let mut parts = parents.split('/').filter(|part| !part.is_empty());
    let plain = |part: &str| part != "." && part != "..";
    if !plain(name) || !parts.clone().all(plain) {
        return None;
    }
    let top = Folder::open(&top.real().ok()?).ok()?;
    let folder = parts.try_fold(top, |at, part| at.folder(part.as_ref()).ok())?;
    match folder.entry(name.as_ref()).ok()? {
        Entry::File(file, _) => Some(file),
        _ => None,
    }
}

/// The mode a file of `meta` was given (`0o644`); on Windows, which knows none, that of one of the owner's alone.
pub fn mode_of(meta: &Metadata) -> u32 {
    system::mode_of(meta)
}

/// A path where no file is and nobody can put one, for a program that is to find none there: git's settings of the
/// whole machine, its hooks.
pub fn nowhere() -> &'static str {
    system::nowhere()
}

/// Whether the file `path` of `meta` is a program: one that may be run, on Windows one the system starts by its name.
pub fn is_program(path: &Path, meta: &Metadata) -> bool {
    system::is_program(path, meta)
}

/// The path a program wrote as `bytes`: any on Unix, on Windows one in UTF-8 alone.
pub fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
    system::path_of(bytes)
}

/// The user this process runs as, by the number that is theirs alone on this machine (`S-1-5-21-…`).
///
/// # Errors
///
/// What the system says.
#[cfg(windows)]
pub fn user() -> io::Result<String> {
    crate::win::user()
}

/// Whether the file or folder `path` is its owner's alone, for a test: on Unix by its mode, on Windows by everybody
/// its list of rights names.
#[cfg(any(test, feature = "testing"))]
pub fn is_closed(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    #[cfg(unix)]
    {
        let own = |meta: Metadata| mode_of(&meta) == if meta.is_dir() { 0o700 } else { 0o600 };
        path.metadata().is_ok_and(own)
    }
    #[cfg(windows)]
    crate::win::is_closed(path)
}

/// Gives the file or folder at `path` the time `time` as its last change, for a test.
///
/// # Errors
///
/// What the system says.
#[cfg(any(test, feature = "testing"))]
pub fn set_modified(path: impl AsRef<Path>, time: std::time::SystemTime) -> io::Result<()> {
    #[cfg(unix)]
    let file = File::open(path)?;
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
        };
        OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?
    };
    file.set_modified(time)
}

/// The test's `folder` goes with it, however it ends: as its thread does, which every test has for itself.
#[cfg(any(test, feature = "testing"))]
pub fn goes_with_the_test(folder: &Path) {
    struct Made(std::cell::RefCell<Vec<PathBuf>>);

    impl Drop for Made {
        fn drop(&mut self) {
            for folder in self.0.take() {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
    }

    thread_local! {
        static MADE: Made = const { Made(std::cell::RefCell::new(Vec::new())) };
    }
    MADE.with(|made| made.0.borrow_mut().push(folder.to_owned()));
}

/// What the folder of a test is named by, never the same twice: the clock alone gives two tests of one moment the same
/// folder, for a Mac's counts microseconds.
#[cfg(any(test, feature = "testing"))]
pub fn never_twice() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = chrono::Utc::now().timestamp_micros();
    format!("{now}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Makes the link `at` to `to` for a test; Windows tells one to a folder from one to a file.
///
/// # Errors
///
/// What the system says.
#[cfg(any(test, feature = "testing"))]
pub fn link(to: impl AsRef<Path>, at: impl AsRef<Path>) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(to, at);
    #[cfg(windows)]
    {
        let folder = at.as_ref().parent().unwrap_or(Path::new("."));
        if folder.join(&to).is_dir() {
            std::os::windows::fs::symlink_dir(to, at)
        } else {
            std::os::windows::fs::symlink_file(to, at)
        }
    }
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

    pub(super) fn number(file: &File) -> io::Result<(u64, u128)> {
        let meta = file.metadata()?;
        Ok((meta.dev(), meta.ino().into()))
    }

    pub(super) fn number_at(path: &Path) -> io::Result<(u64, u128)> {
        let meta = std::fs::symlink_metadata(path)?;
        Ok((meta.dev(), meta.ino().into()))
    }

    pub(super) fn mode_of(meta: &Metadata) -> u32 {
        meta.mode() & 0o777
    }

    pub(super) fn nowhere() -> &'static str {
        "/dev/null"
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

    pub(super) fn readable(file: &File, runs: bool) -> io::Result<()> {
        file.set_permissions(Permissions::from_mode(if runs { 0o755 } else { 0o644 }))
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
    use std::ffi::OsStr;
    use std::fs::{File, Metadata, OpenOptions};
    use std::io;
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    use std::os::windows::io::AsRawHandle as _;
    use std::path::{Path, PathBuf};
    use std::sync::LazyLock;

    use axiomata_files::held::stat_of;
    use windows_sys::Win32::Foundation::ERROR_CANT_ACCESS_FILE;
    use windows_sys::Win32::Security::Authorization::SE_FILE_OBJECT;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, READ_CONTROL,
    };

    use crate::paths::{Real as _, stays_here};
    use crate::win;

    /// The user and the system itself (backup, the virus scanner), for a folder and all that comes into it; nothing
    /// taken from the folder above.
    const OURS_ALONE: &str = "D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)";

    pub(super) fn make_dir(dir: &Path) -> io::Result<()> {
        make_dir_for(OURS_ALONE, dir)
    }

    pub(super) fn make_dir_for(whom: &str, dir: &Path) -> io::Result<()> {
        let rights = win::Rights::of(whom)?;
        let attributes = rights.attributes();
        let path = win::wide_path(dir)?;
        // SAFETY: the path ends with a zero, and the rights live through the call.
        if unsafe { CreateDirectoryW(path.as_ptr(), &raw const attributes) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn close_dir(dir: &Path) -> io::Result<()> {
        // The owner may keep it elsewhere, by a link of theirs.
        let dir = dir.opened()?;
        if is_ours(&dir) && win::is_closed(&dir) {
            return Ok(());
        }
        axiomata_files::held::make_private_dir(&dir).map_err(io::Error::from)
    }

    pub(super) fn options(_mode: u32) -> OpenOptions {
        let mut options = OpenOptions::new();
        // Opens a link itself, so that `open` can tell it.
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        options
    }

    pub(super) fn open(path: &Path, options: &OpenOptions) -> io::Result<File> {
        path.parent().map_or(Ok(()), stays_here)?;
        let file = options.open(path)?;
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::from_raw_os_error(ERROR_CANT_ACCESS_FILE as i32));
        }
        Ok(file)
    }

    pub(super) fn open_to_look(path: &Path) -> io::Result<File> {
        stays_here(path)?;
        File::open(path)
    }

    /// What lies at `path`, a link itself, opened for `access` alone.
    fn look(path: &Path, access: u32) -> io::Result<File> {
        OpenOptions::new()
            .access_mode(access)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    }

    pub(super) fn is_ours(path: &Path) -> bool {
        look(path, READ_CONTROL).is_ok_and(|file| is_our_file(&file))
    }

    pub(super) fn is_our_file(file: &File) -> bool {
        win::is_ours(file.as_raw_handle(), SE_FILE_OBJECT)
    }

    pub(super) fn number(file: &File) -> io::Result<(u64, u128)> {
        let id = stat_of(file)?.id;
        Ok((id.volume, id.file))
    }

    pub(super) fn number_at(path: &Path) -> io::Result<(u64, u128)> {
        number(&look(path, FILE_READ_ATTRIBUTES)?)
    }

    pub(super) fn mode_of(_meta: &Metadata) -> u32 {
        0o600
    }

    /// Windows looks there for no file: nothing lies below a program's own file.
    pub(super) fn nowhere() -> &'static str {
        static NOWHERE: LazyLock<String> = LazyLock::new(|| {
            let program = std::env::current_exe().ok();
            let program = program.as_deref().and_then(Path::to_str);
            program.map_or_else(|| "NUL".to_owned(), |program| format!("{program}\\none"))
        });
        &NOWHERE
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

    /// Its folder says who reads it, and its name whether it is a program.
    pub(super) fn readable(_file: &File, _runs: bool) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Own(std::path::PathBuf);

    impl Own {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glut-own-{name}-{}", std::process::id()));
            crate::own::goes_with_the_test(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Own(dir)
        }
    }

    impl Drop for Own {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_is_made_once_and_with_those_above_it() {
        let folder = Own::new("folders");
        let deep = folder.0.join("a/b/c");
        assert!(make_dir(&deep).is_err());
        make_dir_all(&deep).unwrap();
        make_dir_all(&deep).unwrap();
        assert!(make_dir(&deep).is_err());
        std::fs::write(deep.join("x"), "x").unwrap();
        assert!(make_dir_all(&deep.join("x")).is_err());
        assert!(is_ours(&deep) && !is_ours(&deep.join("missing")));
        assert!(!is_open_to_others(&deep.metadata().unwrap()));
        assert!(is_closed(&deep) && is_closed(folder.0.join("a")));
        assert!(is_owners_folder(&deep, &folder.0) && !is_owners_folder(&deep.join("no"), &deep));
    }

    #[test]
    fn a_file_is_written_below_a_folder_and_through_no_link() {
        let folder = Own::new("written");
        let (top, outside) = (folder.0.join("copy"), folder.0.join("outside"));
        for dir in [&top, &outside] {
            std::fs::create_dir(dir).unwrap();
        }
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        write_below(&top, "tests/deep/one", b"one\ntwo\n", false).unwrap();
        let one = top.join("tests/deep/one");
        assert_eq!(read(&one), "one\ntwo\n");
        // Whatever became of it, it is written anew, and a program where it was one.
        std::fs::write(&one, "one\r\ntwo\r\n").unwrap();
        write_below(&top, "tests/deep/one", b"one\ntwo\n", true).unwrap();
        assert_eq!(read(&one), "one\ntwo\n");
        assert!(!cfg!(unix) || is_program(&one, &one.metadata().unwrap()));
        // A link in the file's place goes, and what it led to stays; one in a folder's place is not gone through.
        let theirs = outside.join("theirs");
        std::fs::write(&theirs, "theirs").unwrap();
        std::fs::remove_file(&one).unwrap();
        link(&theirs, &one).unwrap();
        write_below(&top, "tests/deep/one", b"mine", false).unwrap();
        assert_eq!(
            (read(&one).as_str(), read(&theirs).as_str()),
            ("mine", "theirs")
        );
        link(&outside, top.join("led")).unwrap();
        assert!(write_below(&top, "led/theirs", b"mine", false).is_err());
        assert!(remove_below(&top, "led/theirs").is_err());
        assert_eq!(read(&theirs), "theirs");
        assert!(write_below(&top, "tests/deep", b"mine", false).is_err());
        // A link goes itself; what is gone already is no fault.
        remove_below(&top, "led").unwrap();
        assert!(!top.join("led").exists() && theirs.exists());
        remove_below(&top, "tests/deep/one").unwrap();
        remove_below(&top, "tests/deep/one").unwrap();
        // Folders nothing is left in make room for a file, and none that holds one.
        write_below(&top, "tests/deep", b"flat", false).unwrap();
        assert_eq!(read(&top.join("tests/deep")), "flat");
        remove_below(&top, "none/of/it").unwrap();
        assert!(!one.exists() && remove_below(&top, "tests/../../outside/theirs").is_err());
        for path in [
            "",
            "tests",
            "tests/",
            "../outside/x",
            "tests/../../outside/x",
            "/x",
        ] {
            let written = write_below(&top, path, b"mine", false);
            // An absolute path is read below the folder, as every other.
            assert_eq!(written.is_ok(), path == "/x", "{path}");
        }
    }

    #[test]
    fn a_file_is_ours_alone_and_none_is_opened_through_a_link() {
        let folder = Own::new("files");
        let path = folder.0.join("own");
        let file = open(&path, options().write(true).create_new(true)).unwrap();
        assert!(is_our_file(&file) && is_ours(&path));
        assert_eq!(path_of(b"a b/\xc3\xa4".to_vec()), Some("a b/\u{e4}".into()));
        assert!(!is_open_to_others(&file.metadata().unwrap()) && is_closed(&path));
        let link = folder.0.join("link");
        super::link(&path, &link).unwrap();
        assert!(open(&link, options().read(true)).is_err());
        assert!(open(&path, options().read(true)).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_made_looser_is_closed_and_a_pipe_is_not_waited_for() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = Own::new("looser");
        let path = folder.0.join("own");
        std::fs::write(&path, "x").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let file = open(&path, options().read(true)).unwrap();
        assert!(is_open_to_others(&file.metadata().unwrap()));
        close_to_others(&file).unwrap();
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(0o777)).unwrap();
        // The file is the owner's as their home is: a temporary folder may be the system's.
        assert!(!is_owners_folder(&folder.0, &path));
        make_dir_closed(&folder.0).unwrap();
        assert!(is_owners_folder(&folder.0, &path));
        let pipe = folder.0.join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        // Returns at once: with nobody writing, a plain open would wait for ever.
        let opened = open(&pipe, options().read(true)).unwrap();
        assert!(!opened.metadata().unwrap().is_file());
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_open_to_everybody_is_closed_with_what_lies_in_it() {
        let folder = Own::new("open");
        let open = folder.0.join("open");
        system::make_dir_for("D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;WD)", &open).unwrap();
        std::fs::create_dir(open.join("in")).unwrap();
        std::fs::write(open.join("in/a"), "a").unwrap();
        assert!(!is_closed(&open) && !is_closed(open.join("in/a")));
        make_dir_all(&open).unwrap();
        assert!(!is_closed(&open));
        make_dir_closed(&open).unwrap();
        assert!(is_closed(&open) && is_closed(open.join("in/a")));
        make_dir_closed(&open).unwrap();
        assert_eq!(std::fs::read_to_string(open.join("in/a")).unwrap(), "a");
        // By a link of the owner's, what it leads to is closed.
        let other = folder.0.join("other");
        system::make_dir_for("D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;WD)", &other).unwrap();
        link("other", folder.0.join("link")).unwrap();
        make_dir_closed(&folder.0.join("link")).unwrap();
        assert!(is_closed(&other));
    }

    #[test]
    fn a_file_is_known_by_what_it_is_and_opened_below_a_folder_alone() {
        let own = Own::new("below");
        std::fs::create_dir(own.0.join("in")).unwrap();
        let path = own.0.join("in/a");
        std::fs::write(&path, "a").unwrap();
        std::fs::hard_link(&path, own.0.join("b")).unwrap();
        std::fs::write(own.0.join("c"), "c").unwrap();
        let file = open_below(&own.0, "in/a").unwrap();
        assert!(is_at(&file, &path) && is_at(&file, &own.0.join("b")));
        assert!(!is_at(&file, &own.0.join("c")) && !is_at(&file, &own.0.join("no")));
        assert!(is_same(&path, &own.0.join("b")) && !is_same(&path, &own.0.join("c")));
        assert_eq!(std::io::read_to_string(file).unwrap(), "a");
        for none in ["in", "in/no", "../c", "in/../c", "in/.", "no/a"] {
            assert!(open_below(&own.0, none).is_none(), "{none}");
        }
        assert!(!Path::new(nowhere()).is_file());
    }
}
