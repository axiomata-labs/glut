//! A folder held open, for what Glut itself does in the folders a command writes: outside the sandbox, while a job of
//! the model's may still run. A path that was looked at can lead elsewhere a moment later; a folder that is held cannot,
//! and an entry of it is taken by its name in it alone, a link never followed.
//!
//! On Unix the calls are the system's own; on Windows they stand on [`axiomata_files::held`].

use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io;
use std::path::Path;
#[cfg(windows)]
use std::path::{Component, PathBuf, Prefix};
use std::sync::Arc;

/// A folder held open. It stays the same one when it is renamed or another takes its place.
#[derive(Clone, Debug)]
pub(crate) struct Folder(Arc<system::Held>);

/// What an entry of a folder turned out to be once it was opened.
pub(crate) enum Entry {
    Folder(Folder, Metadata),
    File(File, Metadata),
    /// A link; [`Folder::copy_link`] makes one like it elsewhere.
    Link,
    /// Neither: a pipe, a device; or it is gone meanwhile.
    None,
}

impl Folder {
    /// Opens the folder `path` (absolute, resolved) one part at a time, none of them a link.
    ///
    /// # Errors
    ///
    /// What the system says; a link on the way.
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        system::Held::open(path).map(|held| Folder(Arc::new(held)))
    }

    /// The folder `name` in this one, no link.
    ///
    /// # Errors
    ///
    /// What the system says; a link or a file of that name.
    pub(crate) fn folder(&self, name: &OsStr) -> io::Result<Self> {
        self.0.folder(name).map(|held| Folder(Arc::new(held)))
    }

    /// The folder `name` in this one, made where nothing is there, for the owner alone.
    ///
    /// # Errors
    ///
    /// What the system says; a link or a file of that name.
    pub(crate) fn made(&self, name: &OsStr) -> io::Result<Self> {
        match self.0.make(name) {
            Err(err) if err.kind() != io::ErrorKind::AlreadyExists => Err(err),
            _ => self.folder(name),
        }
    }

    /// Opens the entry `name`, waiting for no pipe and no device somebody may have put there.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub(crate) fn entry(&self, name: &OsStr) -> io::Result<Entry> {
        self.0.entry(name)
    }

    /// Whether `name` is there, a link too.
    pub(crate) fn has(&self, name: &OsStr) -> bool {
        self.0.is_link(name).is_ok()
    }

    /// Whether the entry `name` is a link.
    ///
    /// # Errors
    ///
    /// What the system says; nothing of that name.
    pub(crate) fn is_link(&self, name: &OsStr) -> io::Result<bool> {
        self.0.is_link(name)
    }

    /// The names of what lies in it, each with whether the listing calls it a folder.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub(crate) fn kinds(&self) -> io::Result<impl Iterator<Item = io::Result<(OsString, bool)>>> {
        self.0.kinds()
    }

    /// The names of what lies in it.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub(crate) fn names(&self) -> io::Result<impl Iterator<Item = io::Result<OsString>>> {
        Ok(self.kinds()?.map(|entry| Ok(entry?.0)))
    }

    /// Makes the link `name`, which leads to `target`.
    ///
    /// # Errors
    ///
    /// What the system says; something of that name.
    #[cfg(target_os = "linux")]
    pub(crate) fn new_link(&self, target: &Path, name: &OsStr) -> io::Result<()> {
        self.0.new_link(target, name)
    }

    /// Makes the file `name`, the owner's alone, and opens it for writing.
    ///
    /// # Errors
    ///
    /// What the system says; something of that name.
    pub(crate) fn new_file(&self, name: &OsStr) -> io::Result<File> {
        self.0.new_file(name)
    }

    /// Makes the link `name` of this folder anew as `named` in `to`.
    ///
    /// # Errors
    ///
    /// What the system says; something of that name.
    pub(crate) fn copy_link(&self, name: &OsStr, to: &Self, named: &OsStr) -> io::Result<()> {
        self.0.copy_link(name, &to.0, named)
    }

    /// Gives the file `path` a second name, `name` in this folder.
    ///
    /// # Errors
    ///
    /// What the system says; something of that name.
    pub(crate) fn link_file(&self, path: &Path, name: &OsStr) -> io::Result<()> {
        self.0.link_file(path, name)
    }

    /// Renames the entry `name`, a link itself, to `named` in `to`, in the place of what is there.
    ///
    /// # Errors
    ///
    /// What the system says; [`io::ErrorKind::CrossesDevices`] where `to` lies on another file system.
    pub(crate) fn rename(&self, name: &OsStr, to: &Self, named: &OsStr) -> io::Result<()> {
        self.0.rename(name, &to.0, named)
    }

    /// Removes the file or link `name`.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub(crate) fn remove(&self, name: &OsStr) -> io::Result<()> {
        self.0.remove(name)
    }

    /// Removes the folder `name`, which holds nothing.
    ///
    /// # Errors
    ///
    /// What the system says; a folder with something in it.
    pub(crate) fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
        self.0.remove_folder(name)
    }

    /// Makes `name` here a copy of `file` that shares its bytes until one of them is written.
    ///
    /// # Errors
    ///
    /// What the system says; something of that name; another file system, or one that shares no bytes.
    #[cfg(target_os = "macos")]
    pub(crate) fn clone_file(&self, file: &File, name: &OsStr) -> io::Result<()> {
        self.0.clone_file(file, name)
    }

    /// The folder `name` in this one, no link, its owner's rights to it given back first. On Windows only what may be
    /// opened as it is.
    ///
    /// # Errors
    ///
    /// What the system says; a link or a file of that name.
    pub(crate) fn opened_up(&self, name: &OsStr) -> io::Result<Self> {
        #[cfg(unix)]
        return self.0.opened_up(name).map(|held| Folder(Arc::new(held)));
        #[cfg(windows)]
        self.folder(name)
    }

    /// Gives this folder the rights one of `like` has, and its owner all of them.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub(crate) fn set_rights(&self, like: &Metadata) -> io::Result<()> {
        self.0.set_rights(like)
    }
}

/// What tells a file's state from another: its rights, its length and when it was last written.
pub(crate) fn state(meta: &Metadata) -> (u32, u64, i64, i64) {
    system::state(meta)
}

/// Gives `file` the rights one of `like` has.
///
/// # Errors
///
/// What the system says.
pub(crate) fn set_file_rights(file: &File, like: &Metadata) -> io::Result<()> {
    system::set_file_rights(file, like)
}

/// How many bytes the user may still write to the disk the folder `path` lies on.
///
/// # Errors
///
/// What the system says.
pub(crate) fn free_space(path: &Path) -> io::Result<u64> {
    system::free_space(path)
}

/// A file or folder's number and when anything about it last changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct Number {
    pub device: u64,
    pub file: u128,
}

/// The number of what lies at `path`, a link itself, whose `meta` this is, and when anything about it last changed
/// (seconds, nanoseconds).
///
/// # Errors
///
/// What the system says.
pub(crate) fn number(path: &Path, meta: &Metadata) -> io::Result<(Number, (i64, i64))> {
    system::number(path, meta)
}

/// How many names the file `path` of `meta` has.
///
/// # Errors
///
/// What the system says.
pub(crate) fn names_of(path: &Path, meta: &Metadata) -> io::Result<u64> {
    system::names_of(path, meta)
}

/// When a file was last written, and the time git's index has beside that one: when anything about it last changed, on
/// Windows when it was made (seconds, nanoseconds).
pub(crate) fn times_for_git(meta: &Metadata) -> ((i64, i64), (i64, i64)) {
    system::times_for_git(meta)
}

/// The path `path` (absolute) has below another folder, where whole trees are kept apart: without the root on Unix, on
/// Windows with the drive's letter or the share as folders of their own.
pub(crate) fn as_below(path: &Path) -> std::path::PathBuf {
    #[cfg(unix)]
    return path.strip_prefix("/").unwrap_or(path).to_path_buf();
    #[cfg(windows)]
    path.components()
        .filter_map(|part| match part {
            Component::Prefix(prefix) => Some(match prefix.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                    PathBuf::from(char::from(letter).to_ascii_uppercase().to_string())
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    Path::new(server).join(share)
                }
                Prefix::Verbatim(name) | Prefix::DeviceNS(name) => PathBuf::from(name),
            }),
            Component::Normal(name) => Some(PathBuf::from(name)),
            Component::RootDir | Component::CurDir | Component::ParentDir => None,
        })
        .collect()
}

#[cfg(unix)]
mod system {
    use std::ffi::{OsStr, OsString};
    use std::fs::{File, Metadata};
    use std::io;
    use std::os::unix::ffi::OsStringExt as _;
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    use std::path::{Component, Path};

    use rustix::fd::OwnedFd;
    use rustix::fs::{AtFlags, FileType, Mode, OFlags};
    use rustix::io::Errno;

    use super::{Entry, Folder, Number};

    const FOLDER: OFlags = OFlags::DIRECTORY
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC);

    #[derive(Debug)]
    pub(super) struct Held(OwnedFd);

    impl Held {
        pub(super) fn open(path: &Path) -> io::Result<Self> {
            let mut held = Held(rustix::fs::open("/", FOLDER, Mode::empty())?);
            for part in path.components() {
                match part {
                    Component::RootDir => {}
                    Component::Normal(name) => held = held.folder(name)?,
                    _ => return Err(io::Error::other("not a plain path")),
                }
            }
            Ok(held)
        }

        pub(super) fn folder(&self, name: &OsStr) -> io::Result<Self> {
            Ok(Held(rustix::fs::openat(
                &self.0,
                name,
                FOLDER,
                Mode::empty(),
            )?))
        }

        pub(super) fn make(&self, name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::mkdirat(&self.0, name, Mode::RWXU)?)
        }

        pub(super) fn entry(&self, name: &OsStr) -> io::Result<Entry> {
            let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
            let file = match rustix::fs::openat(&self.0, name, flags, Mode::empty()) {
                Ok(file) => File::from(file),
                Err(Errno::LOOP | Errno::MLINK) => return Ok(Entry::Link),
                // Gone meanwhile, or a socket.
                Err(Errno::NOENT | Errno::NXIO | Errno::OPNOTSUPP) => return Ok(Entry::None),
                Err(err) => return Err(err.into()),
            };
            let meta = file.metadata()?;
            Ok(if meta.is_dir() {
                Entry::Folder(Folder(Held(file.into()).into()), meta)
            } else if meta.is_file() {
                Entry::File(file, meta)
            } else {
                Entry::None
            })
        }

        pub(super) fn is_link(&self, name: &OsStr) -> io::Result<bool> {
            let mode = rustix::fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?.st_mode;
            Ok(FileType::from_raw_mode(mode) == FileType::Symlink)
        }

        pub(super) fn kinds(
            &self,
        ) -> io::Result<impl Iterator<Item = io::Result<(OsString, bool)>> + use<>> {
            let entries = rustix::fs::Dir::read_from(&self.0)?;
            Ok(entries.filter_map(|entry| match entry {
                Ok(entry) => {
                    let name = entry.file_name().to_bytes();
                    let folder = entry.file_type() == FileType::Directory;
                    let own = name != b"." && name != b"..";
                    own.then(|| Ok((OsString::from_vec(name.to_vec()), folder)))
                }
                Err(err) => Some(Err(err.into())),
            }))
        }

        pub(super) fn new_file(&self, name: &OsStr) -> io::Result<File> {
            let flags =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let made = rustix::fs::openat(&self.0, name, flags, Mode::RUSR | Mode::WUSR)?;
            Ok(File::from(made))
        }

        #[cfg(target_os = "linux")]
        pub(super) fn new_link(&self, target: &Path, name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::symlinkat(target, &self.0, name)?)
        }

        pub(super) fn copy_link(&self, name: &OsStr, to: &Self, named: &OsStr) -> io::Result<()> {
            let leads = rustix::fs::readlinkat(&self.0, name, Vec::new())?;
            Ok(rustix::fs::symlinkat(&leads, &to.0, named)?)
        }

        pub(super) fn link_file(&self, path: &Path, name: &OsStr) -> io::Result<()> {
            let from = rustix::fs::CWD;
            Ok(rustix::fs::linkat(
                from,
                path,
                &self.0,
                name,
                AtFlags::empty(),
            )?)
        }

        /// A copy of `file` named `name` that shares its bytes until one of them is written.
        #[cfg(target_os = "macos")]
        pub(super) fn clone_file(&self, file: &File, name: &OsStr) -> io::Result<()> {
            let flags = rustix::fs::CloneFlags::NOOWNERCOPY;
            Ok(rustix::fs::fclonefileat(file, &self.0, name, flags)?)
        }

        pub(super) fn rename(&self, name: &OsStr, to: &Self, named: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::renameat(&self.0, name, &to.0, named)?)
        }

        pub(super) fn remove(&self, name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::unlinkat(&self.0, name, AtFlags::empty())?)
        }

        pub(super) fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::unlinkat(&self.0, name, AtFlags::REMOVEDIR)?)
        }

        pub(super) fn set_rights(&self, like: &Metadata) -> io::Result<()> {
            let mode = Mode::from_raw_mode(like.permissions().mode() as _) | Mode::RWXU;
            Ok(rustix::fs::fchmod(&self.0, mode)?)
        }

        /// Opens the folder `name`, its owner's rights to it given back first.
        pub(super) fn opened_up(&self, name: &OsStr) -> io::Result<Self> {
            #[cfg(target_os = "linux")]
            {
                use std::os::fd::AsRawFd as _;
                let folder =
                    rustix::fs::openat(&self.0, name, FOLDER | OFlags::PATH, Mode::empty())?;
                let mode = Mode::from_raw_mode(rustix::fs::fstat(&folder)?.st_mode);
                if !mode.contains(Mode::RWXU) {
                    // By what is held open: an older Linux changes no mode without following a link of that name.
                    let held = format!("/proc/self/fd/{}", folder.as_raw_fd());
                    rustix::fs::chmod(held, mode | Mode::RWXU)?;
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                let no_link = AtFlags::SYMLINK_NOFOLLOW;
                let mode = Mode::from_raw_mode(rustix::fs::statat(&self.0, name, no_link)?.st_mode);
                if !mode.contains(Mode::RWXU) {
                    rustix::fs::chmodat(&self.0, name, mode | Mode::RWXU, no_link)?;
                }
            }
            self.folder(name)
        }
    }

    pub(super) fn state(meta: &Metadata) -> (u32, u64, i64, i64) {
        (meta.mode(), meta.len(), meta.mtime(), meta.mtime_nsec())
    }

    pub(super) fn set_file_rights(file: &File, like: &Metadata) -> io::Result<()> {
        let mode = Mode::from_raw_mode(like.permissions().mode() as _);
        Ok(rustix::fs::fchmod(file, mode)?)
    }

    pub(super) fn free_space(path: &Path) -> io::Result<u64> {
        let disk = rustix::fs::statvfs(path)?;
        Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
    }

    pub(super) fn names_of(_path: &Path, meta: &Metadata) -> io::Result<u64> {
        Ok(meta.nlink())
    }

    pub(super) fn times_for_git(meta: &Metadata) -> ((i64, i64), (i64, i64)) {
        (
            (meta.mtime(), meta.mtime_nsec()),
            (meta.ctime(), meta.ctime_nsec()),
        )
    }

    pub(super) fn number(_path: &Path, meta: &Metadata) -> io::Result<(Number, (i64, i64))> {
        let number = Number {
            device: meta.dev(),
            file: meta.ino().into(),
        };
        Ok((number, (meta.ctime(), meta.ctime_nsec())))
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::{OsStr, OsString};
    use std::fs::{File, Metadata, OpenOptions};
    use std::io;
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    use std::os::windows::io::{AsHandle as _, AsRawHandle as _};
    use std::path::Path;
    use std::time::UNIX_EPOCH;

    use axiomata_files::held::{Dir, Existing, Kind, Stat, Why, stat_of};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_SYSTEM, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FileBasicInfo, GetDiskFreeSpaceExW,
        SetFileInformationByHandle,
    };

    use super::{Entry, Folder, Number};

    /// What an owner sets on a file: what else its attributes say, the system keeps itself.
    const OWNERS: u32 = FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;

    #[derive(Debug)]
    pub(super) struct Held(Dir);

    impl Held {
        pub(super) fn open(path: &Path) -> io::Result<Self> {
            Ok(Held(Dir::open_without_links(path)?))
        }

        pub(super) fn folder(&self, name: &OsStr) -> io::Result<Self> {
            Ok(Held(self.0.open_dir(name)?))
        }

        pub(super) fn make(&self, name: &OsStr) -> io::Result<()> {
            Ok(self.0.make_dir(name)?)
        }

        pub(super) fn entry(&self, name: &OsStr) -> io::Result<Entry> {
            let stat = match self.0.stat(name) {
                Err(fault) if fault.why == Why::NotFound => return Ok(Entry::None),
                stat => stat?,
            };
            Ok(match stat.kind {
                Kind::Dir => {
                    let held = self.folder(name)?;
                    let meta = File::from(held.0.as_handle().try_clone_to_owned()?).metadata()?;
                    Entry::Folder(Folder(held.into()), meta)
                }
                Kind::File => {
                    let file = self.0.open_file(name)?;
                    // Another may have come in its place since.
                    if stat_of(&file)?.kind != Kind::File {
                        return Ok(Entry::None);
                    }
                    let meta = file.metadata()?;
                    Entry::File(file, meta)
                }
                Kind::Link => Entry::Link,
                Kind::Other => Entry::None,
            })
        }

        pub(super) fn is_link(&self, name: &OsStr) -> io::Result<bool> {
            Ok(self.0.stat(name)?.kind == Kind::Link)
        }

        pub(super) fn kinds(
            &self,
        ) -> io::Result<impl Iterator<Item = io::Result<(OsString, bool)>> + use<>> {
            let entries = self.0.entries()?;
            Ok(entries.map(|entry| {
                let entry = entry?;
                Ok((entry.name, entry.kind == Some(Kind::Dir)))
            }))
        }

        pub(super) fn new_file(&self, name: &OsStr) -> io::Result<File> {
            Ok(self.0.create_new(name)?)
        }

        pub(super) fn copy_link(&self, name: &OsStr, to: &Self, named: &OsStr) -> io::Result<()> {
            Ok(self.0.copy_link(name, &to.0, named)?)
        }

        pub(super) fn link_file(&self, path: &Path, name: &OsStr) -> io::Result<()> {
            let (Some(folder), Some(from)) = (path.parent(), path.file_name()) else {
                return Err(io::Error::other("not a path to a file"));
            };
            let folder = Dir::open_without_links(folder)?;
            Ok(folder.hard_link(from, &self.0, name)?)
        }

        pub(super) fn rename(&self, name: &OsStr, to: &Self, named: &OsStr) -> io::Result<()> {
            Ok(self.0.rename(name, &to.0, named, Existing::Replace)?)
        }

        pub(super) fn remove(&self, name: &OsStr) -> io::Result<()> {
            Ok(self.0.remove_file(name)?)
        }

        pub(super) fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
            Ok(self.0.remove_dir(name)?)
        }

        /// Who may enter a folder comes from the one it lies in, where it is made.
        pub(super) fn set_rights(&self, _like: &Metadata) -> io::Result<()> {
            Ok(())
        }
    }

    pub(super) fn state(meta: &Metadata) -> (u32, u64, i64, i64) {
        let written = i64::try_from(meta.last_write_time()).unwrap_or(i64::MAX);
        (meta.file_attributes() & OWNERS, meta.len(), written, 0)
    }

    pub(super) fn set_file_rights(file: &File, like: &Metadata) -> io::Result<()> {
        // Nothing but the attributes: a zero leaves a time as it is, and no attribute at all is called "normal".
        let info = FILE_BASIC_INFO {
            FileAttributes: match like.file_attributes() & OWNERS {
                0 => FILE_ATTRIBUTE_NORMAL,
                own => own,
            },
            ..FILE_BASIC_INFO::default()
        };
        // SAFETY: the structure this class takes, by its size; the handle is open.
        let set = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileBasicInfo,
                (&raw const info).cast(),
                size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn free_space(path: &Path) -> io::Result<u64> {
        let path = crate::win::wide_path(path)?;
        let mut free = 0;
        // SAFETY: the path ends with a zero, and the number is written to a value of this function's.
        let told = unsafe {
            GetDiskFreeSpaceExW(
                path.as_ptr(),
                &raw mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if told == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(free)
    }

    /// What lies at `path`, a link itself; it need not be readable.
    fn stat(path: &Path) -> io::Result<Stat> {
        let file = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        Ok(stat_of(&file)?)
    }

    pub(super) fn names_of(path: &Path, _meta: &Metadata) -> io::Result<u64> {
        Ok(stat(path)?.links)
    }

    pub(super) fn times_for_git(meta: &Metadata) -> ((i64, i64), (i64, i64)) {
        /// From 1601, where Windows begins to count, to 1970, in seconds.
        const TO_UNIX: i64 = 11_644_473_600;
        /// Windows counts in tenths of a microsecond.
        const A_SECOND: u64 = 10_000_000;
        let time = |of: u64| {
            let secs = i64::try_from(of / A_SECOND).unwrap_or(i64::MAX);
            let nanos = i64::try_from(of % A_SECOND * 100).unwrap_or_default();
            (secs.saturating_sub(TO_UNIX), nanos)
        };
        (time(meta.last_write_time()), time(meta.creation_time()))
    }

    pub(super) fn number(path: &Path, _meta: &Metadata) -> io::Result<(Number, (i64, i64))> {
        let stat = stat(path)?;
        let number = Number {
            device: stat.id.volume,
            file: stat.id.file,
        };
        let changed = stat.changed.duration_since(UNIX_EPOCH).unwrap_or_default();
        let secs = i64::try_from(changed.as_secs()).unwrap_or(i64::MAX);
        Ok((number, (secs, i64::from(changed.subsec_nanos()))))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;
    use crate::paths::Real as _;

    /// A folder of the test's own, by its real path; removed when dropped.
    struct Own(std::path::PathBuf);

    impl Own {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("glut-folder-{name}-{}", std::process::id()));
            crate::own::goes_with_the_test(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Own(dir.real().unwrap())
        }
    }

    impl Drop for Own {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn link(to: &Path, at: &Path) {
        crate::own::link(to, at).unwrap();
    }

    fn name(name: &str) -> &OsStr {
        OsStr::new(name)
    }

    #[test]
    fn a_folder_is_reached_through_no_link_and_an_entry_is_told_apart() {
        let own = Own::new("entries");
        std::fs::create_dir_all(own.0.join("a/b")).unwrap();
        std::fs::write(own.0.join("a/file"), "text").unwrap();
        link(&own.0.join("a"), &own.0.join("way"));
        assert!(Folder::open(&own.0.join("a/b")).is_ok());
        assert!(Folder::open(&own.0.join("way/b")).is_err());
        let folder = Folder::open(&own.0).unwrap();
        assert!(folder.folder(name("way")).is_err() && folder.made(name("way")).is_err());
        assert!(folder.is_link(name("way")).unwrap() && !folder.is_link(name("a")).unwrap());
        assert!(folder.has(name("way")) && !folder.has(name("gone")));
        assert!(matches!(folder.entry(name("way")).unwrap(), Entry::Link));
        assert!(matches!(folder.entry(name("gone")).unwrap(), Entry::None));
        let Entry::Folder(a, _) = folder.entry(name("a")).unwrap() else {
            panic!("a folder");
        };
        assert!(matches!(a.entry(name("file")).unwrap(), Entry::File(_, meta) if meta.len() == 4));
        let mut names: Vec<_> = a.names().unwrap().map(Result::unwrap).collect();
        names.sort();
        assert_eq!(names, ["b", "file"]);
    }

    #[test]
    fn entries_are_made_renamed_linked_and_removed_in_the_held_folder() {
        let own = Own::new("changes");
        let folder = Folder::open(&own.0).unwrap();
        let inside = folder.made(name("in")).unwrap();
        let mut file = folder.new_file(name("one")).unwrap();
        file.write_all(b"text").unwrap();
        assert_eq!(
            folder.new_file(name("one")).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        inside.link_file(&own.0.join("one"), name("two")).unwrap();
        let again = inside
            .link_file(&own.0.join("one"), name("two"))
            .unwrap_err();
        assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
        let stamp = |path: &str| {
            let path = own.0.join(path);
            number(&path, &std::fs::symlink_metadata(&path).unwrap())
                .unwrap()
                .0
        };
        assert!(stamp("one") == stamp("in/two") && stamp("one") != stamp("in"));
        // The folder is held: it is the same one under its new name.
        std::fs::rename(own.0.join("in"), own.0.join("moved")).unwrap();
        inside.remove(name("two")).unwrap();
        assert!(!own.0.join("moved/two").exists());
        drop(inside.new_file(name("two")).unwrap());
        folder.rename(name("one"), &inside, name("two")).unwrap();
        folder
            .rename(name("one"), &inside, name("two"))
            .unwrap_err();
        assert_eq!(std::fs::read(own.0.join("moved/two")).unwrap(), b"text");
        link(&own.0.join("moved"), &own.0.join("way"));
        folder
            .copy_link(name("way"), &inside, name("copy"))
            .unwrap();
        assert!(inside.is_link(name("copy")).unwrap());
        let kept =
            [own.0.join("way"), own.0.join("moved/copy")].map(|at| std::fs::read_link(at).unwrap());
        assert_eq!(kept[0], kept[1]);
    }

    #[test]
    fn a_files_rights_are_given_on_and_the_disk_has_room() {
        let own = Own::new("rights");
        let folder = Folder::open(&own.0).unwrap();
        drop(folder.new_file(name("closed")).unwrap());
        let closed = own.0.join("closed");
        let mut rights = closed.metadata().unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(&closed, rights).unwrap();
        let like = closed.metadata().unwrap();
        let made = folder.new_file(name("made")).unwrap();
        // By its path: a file opened for writing alone may not be looked at on Windows.
        let rights = || state(&own.0.join("made").metadata().unwrap()).0;
        assert_ne!(rights(), state(&like).0);
        set_file_rights(&made, &like).unwrap();
        assert_eq!(rights(), state(&like).0);
        assert!(free_space(&own.0).unwrap() > 0);
    }

    #[test]
    fn a_whole_path_lies_below_another_folder() {
        #[cfg(unix)]
        assert_eq!(as_below(Path::new("/a/b")), Path::new("a/b"));
        #[cfg(windows)]
        for (path, below) in [
            (r"C:\a\b", r"C\a\b"),
            (r"\\?\c:\a\b", r"C\a\b"),
            (r"\\server\share\a", r"server\share\a"),
            (r"\\?\UNC\server\share\a", r"server\share\a"),
        ] {
            assert_eq!(as_below(Path::new(path)), Path::new(below), "{path}");
        }
    }
}
