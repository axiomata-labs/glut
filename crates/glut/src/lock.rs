//! A file locked for as long as it is open, while others may still read what it says: who holds the lock stands in it.
//!
//! On Unix a lock never keeps anyone from reading. On Windows it does, over the bytes it covers: there it lies on one
//! byte far behind the file's end.

use std::fs::{File, TryLockError};
use std::io;

/// Locks `file` for this program alone, waiting for whoever has it.
///
/// # Errors
///
/// What the system says.
pub fn wait_for(file: &File) -> io::Result<()> {
    system::wait_for(file)
}

/// Locks `file` for this program alone.
///
/// # Errors
///
/// [`TryLockError::WouldBlock`] where another has it, else what the system says.
pub fn take(file: &File) -> Result<(), TryLockError> {
    system::take(file, false)
}

/// Locks `file` beside others that share it, which tells whether one has it alone.
///
/// # Errors
///
/// As [`take`].
pub fn share(file: &File) -> Result<(), TryLockError> {
    system::take(file, true)
}

#[cfg(unix)]
#[expect(clippy::disallowed_methods, reason = "the one place a file is locked")]
mod system {
    use super::{File, TryLockError, io};

    pub(super) fn wait_for(file: &File) -> io::Result<()> {
        file.lock()
    }

    pub(super) fn take(file: &File, shared: bool) -> Result<(), TryLockError> {
        if shared {
            file.try_lock_shared()
        } else {
            file.try_lock()
        }
    }
}

#[cfg(windows)]
mod system {
    use std::os::windows::io::AsRawHandle as _;

    use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, ERROR_LOCK_VIOLATION};
    use windows_sys::Win32::Storage::FileSystem::{
        LOCK_FILE_FLAGS, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;

    use super::{File, TryLockError, io};

    /// The upper half of the locked byte's place: no file Glut locks is ever that long.
    const FAR_BEHIND: u32 = 0x4000_0000;

    fn lock(file: &File, flags: LOCK_FILE_FLAGS) -> io::Result<()> {
        let mut at = OVERLAPPED::default();
        at.Anonymous.Anonymous.OffsetHigh = FAR_BEHIND;
        // SAFETY: the file is open, not for overlapped use, so the call is over when it returns and `at` lives as long.
        if unsafe { LockFileEx(file.as_raw_handle(), flags, 0, 1, 0, &raw mut at) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn wait_for(file: &File) -> io::Result<()> {
        lock(file, LOCKFILE_EXCLUSIVE_LOCK)
    }

    pub(super) fn take(file: &File, shared: bool) -> Result<(), TryLockError> {
        let alone = if shared { 0 } else { LOCKFILE_EXCLUSIVE_LOCK };
        lock(file, alone | LOCKFILE_FAIL_IMMEDIATELY).map_err(|err| {
            let taken = [ERROR_LOCK_VIOLATION, ERROR_IO_PENDING].map(|code| Some(code as i32));
            if taken.contains(&err.raw_os_error()) {
                TryLockError::WouldBlock
            } else {
                TryLockError::Error(err)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_file_is_read_and_locked_by_no_other() {
        let path = std::env::temp_dir().join(format!("glut-lock-{}", std::process::id()));
        crate::own::goes_with_the_test(&path);
        std::fs::write(&path, "who").unwrap();
        let open = || {
            let mut options = File::options();
            options.read(true).write(true).open(&path).unwrap()
        };
        let held = open();
        take(&held).unwrap();
        assert!(matches!(take(&open()), Err(TryLockError::WouldBlock)));
        assert!(matches!(share(&open()), Err(TryLockError::WouldBlock)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "who");
        drop(held);
        let (one, two) = (open(), open());
        share(&one).unwrap();
        share(&two).unwrap();
        assert!(matches!(take(&open()), Err(TryLockError::WouldBlock)));
        drop((one, two));
        wait_for(&open()).unwrap();
        std::fs::remove_file(&path).unwrap();
    }
}
