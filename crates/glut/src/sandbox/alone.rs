//! A process of Glut's own that reads what a stranger wrote gives up its rights before it does: the window's painter,
//! whose libraries a drawing might take over one day. No command runs there, so no [`super::Policy`] stands round it;
//! the process shuts itself in, for good and with every thread it has. What it has open but its three standard files
//! is closed first — one it came by from the program that started it would be a way out —, and then it is held:
//! - on macOS under a Seatbelt profile that refuses everything but reading the folders named, what the other processes
//!   are started with among it;
//! - on Linux under a seccomp filter that leaves the few calls such work needs: no socket, no program, no process, no
//!   file opened to be written. It may still read, and has nobody to tell but the one it works for;
//! - on Windows it keeps its rights: the system has nothing a running process could put on that keeps files from it.

use std::path::{Path, PathBuf};

/// Shuts this process in: from here on it reads files in `reads` and its standard input, writes to its standard output,
/// and does little else. Every other file it has open is closed under whoever holds it: a process calls this that has
/// none, or needs none of them any more. Its other threads are held as well, but have to run by then: on Linux one that
/// only just starts may end the process, and none starts afterwards.
///
/// # Errors
///
/// Where the system refuses: the process has all its rights then and had better end.
pub fn shut_in<'a>(reads: impl IntoIterator<Item = &'a PathBuf>) -> Result<(), String> {
    #[cfg(unix)]
    close_the_rest();
    shut(&reads.into_iter().map(PathBuf::as_path).collect::<Vec<_>>())
}

/// Closes every file but the standard ones.
#[cfg(unix)]
fn close_the_rest() {
    const FIRST: libc::c_int = 3;
    #[cfg(target_os = "linux")]
    // SAFETY: it takes three numbers and touches no memory; who held one of the files was told so by `shut_in`.
    if unsafe { libc::syscall(libc::SYS_close_range, FIRST, libc::c_uint::MAX, 0) } == 0 {
        return;
    }
    /// Where a system names no end, or one no process comes to.
    const MOST: libc::c_int = 10_240;
    // SAFETY: as above, one number at a time; closing what is not open does nothing.
    unsafe {
        let end = libc::getdtablesize().clamp(FIRST, MOST);
        for file in FIRST..end {
            libc::close(file);
        }
    }
}

#[cfg(target_os = "macos")]
fn shut(reads: &[&Path]) -> Result<(), String> {
    use std::ffi::{CStr, CString, c_char, c_int};

    unsafe extern "C" {
        /// `<sandbox.h>`: with no flag the profile is its own text, as `sandbox-exec -p` takes it.
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        /// Whether a process is in a sandbox, where no operation is named.
        fn sandbox_check(process: c_int, operation: *const c_char, filter: c_int, ...) -> c_int;
    }

    // A second profile is refused: Glut's own tests run in the sandbox of the Glut they are built with. That one will
    // do where it keeps this process from the network and from writing.
    let this = std::process::id().cast_signed();
    // SAFETY: each operation is a whole C string or none, and with this filter no further argument is looked for.
    let checked = |operation| unsafe { sandbox_check(this, operation, 0) };
    if checked(std::ptr::null()) != 0 {
        let held = [c"network-outbound", c"file-write-data"];
        return if held.iter().all(|one| checked(one.as_ptr()) == 1) {
            Ok(())
        } else {
            Err("a sandbox stands round it that leaves it too much".into())
        };
    }
    let profile = CString::new(profile(reads)).map_err(|err| err.to_string())?;
    let mut error = std::ptr::null_mut();
    // SAFETY: the profile is a whole C string and `error` a place for one; both outlive the call.
    if unsafe { sandbox_init(profile.as_ptr(), 0, &raw mut error) } == 0 {
        return Ok(());
    }
    if error.is_null() {
        return Err("the system refused the profile".into());
    }
    // SAFETY: where it fails, the call leaves a C string there, which stays.
    Err(unsafe { CStr::from_ptr(error) }
        .to_string_lossy()
        .into_owned())
}

/// The profile that leaves reading `reads` alone.
#[cfg(target_os = "macos")]
fn profile(reads: &[&Path]) -> String {
    // Named by themselves, as in a command's profile: the default does not refuse to ask about other processes, and
    // what they were started with holds keys.
    let mut profile = String::from(
        "(version 1)\n(deny default)\n(deny process-info-pidinfo)\n\
         (allow process-info-pidinfo (target same-sandbox))\n\
         (deny sysctl-read (sysctl-name-prefix \"kern.procargs\"))\n",
    );
    for folder in reads {
        profile.push_str(&format!(
            "(allow file-read* (subpath {}))\n",
            super::quoted(folder)
        ));
    }
    profile
}

#[cfg(target_os = "linux")]
fn shut(_: &[&Path]) -> Result<(), String> {
    let mut filter = super::seccomp::only(&left()?);
    let program = libc::sock_fprog {
        len: u16::try_from(filter.len()).map_err(|err| err.to_string())?,
        // `Instruction` is laid out as the kernel's `sock_filter`.
        filter: filter.as_mut_ptr().cast::<libc::sock_filter>(),
    };
    // SAFETY: the kernel copies the program, which outlives both calls. It answers with 0, or with the thread that
    // cannot be held with the others.
    let held = unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
            && libc::syscall(
                libc::SYS_seccomp,
                libc::SECCOMP_SET_MODE_FILTER,
                libc::SECCOMP_FILTER_FLAG_TSYNC,
                &raw const program,
            ) == 0
    };
    if held {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

/// The calls left to it, by this machine's numbers.
#[cfg(target_os = "linux")]
fn left() -> Result<super::seccomp::Left, String> {
    let number =
        |call: libc::c_long| u32::try_from(call).map_err(|_| format!("system call {call}"));
    let allowed = [
        // What is open already, and files once they are.
        libc::SYS_read,
        libc::SYS_readv,
        libc::SYS_pread64,
        libc::SYS_write,
        libc::SYS_writev,
        libc::SYS_lseek,
        libc::SYS_close,
        libc::SYS_fstat,
        libc::SYS_newfstatat,
        libc::SYS_statx,
        // Memory.
        libc::SYS_mmap,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_mprotect,
        libc::SYS_madvise,
        libc::SYS_brk,
        // The threads there are, the clock and chance.
        libc::SYS_futex,
        libc::SYS_sched_yield,
        libc::SYS_clock_gettime,
        libc::SYS_clock_nanosleep,
        libc::SYS_nanosleep,
        libc::SYS_restart_syscall,
        libc::SYS_getrandom,
        libc::SYS_gettid,
        libc::SYS_getpid,
        // Signals of its own, and the end.
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ];
    let allowed = allowed.into_iter().map(number).collect::<Result<_, _>>()?;
    Ok(super::seccomp::Left {
        arch: super::linux::audit_arch()
            .ok_or_else(|| format!("no filter for {}", std::env::consts::ARCH))?,
        x32: cfg!(target_arch = "x86_64"),
        allowed,
        opens: vec![
            (number(libc::SYS_openat)?, 2),
            #[cfg(target_arch = "x86_64")]
            (number(libc::SYS_open)?, 1),
        ],
        writes: (libc::O_WRONLY | libc::O_RDWR | libc::O_CREAT | libc::O_TRUNC).cast_unsigned(),
        eperm: libc::EPERM.cast_unsigned(),
    })
}

#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "the other systems may refuse")]
fn shut(_: &[&Path]) -> Result<(), String> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::paths::Real as _;
    use std::net::TcpListener;
    use std::process::Command;

    /// What the test below starts in a process of its own: it shuts itself in and says what it can still do. Nothing
    /// at all in a usual run.
    #[test]
    fn helper_for_the_one_shut_in() {
        let Some(top) = std::env::var_os("GLUT_TEST_SHUT_IN").map(PathBuf::from) else {
            return;
        };
        // One that waits already is held as well. It has to run by then: glibc tells the system of each thread as it
        // starts (`rseq`), and ends the process where that is refused.
        let (go, told) = std::sync::mpsc::channel::<()>();
        let (runs, running) = std::sync::mpsc::channel::<()>();
        let file = top.join("by-another-thread");
        let other = std::thread::spawn(move || {
            runs.send(()).unwrap();
            told.recv().unwrap();
            std::fs::write(file, "x").is_ok()
        });
        running.recv().unwrap();
        // As one it came by from whoever started it: it is closed under it, so nothing here may close it again.
        let before = std::fs::File::create(top.join("before")).unwrap();
        let before = std::mem::ManuallyDrop::new(before);
        // Asked first: on Linux it may not even ask that afterwards.
        let starter = std::os::unix::process::parent_id();
        shut_in(&[top.join("open")]).unwrap();
        go.send(()).unwrap();
        let may = [
            (
                "read",
                std::fs::read(top.join("open/file")).is_ok_and(|text| text == b"words"),
            ),
            ("read elsewhere", std::fs::read(top.join("file")).is_ok()),
            (
                "write",
                std::fs::write(top.join("open/new"), "x").is_ok()
                    || std::fs::remove_file(top.join("open/file")).is_ok()
                    || std::fs::rename(top.join("open/file"), top.join("open/other")).is_ok()
                    || other.join().unwrap(),
            ),
            (
                "write what was open",
                std::io::Write::write(&mut &*before, b"x").is_ok(),
            ),
            ("read what another was started with", reads_another(starter)),
            ("listen", TcpListener::bind("127.0.0.1:0").is_ok()),
            ("start", Command::new("/bin/sh").arg("-c").spawn().is_ok()),
        ];
        for (what, may) in may {
            println!("may {what}: {may}");
        }
        std::process::exit(0);
    }

    /// Whether the variables of process `other` can be read.
    fn reads_another(other: u32) -> bool {
        #[cfg(target_os = "macos")]
        {
            let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, other.cast_signed()];
            let mut held = vec![0_u8; 1 << 20];
            let mut length = held.len();
            // SAFETY: `name` holds three numbers, `held` is `length` bytes long, and both outlive the call.
            let answer = unsafe {
                libc::sysctl(
                    name.as_mut_ptr(),
                    3,
                    held.as_mut_ptr().cast(),
                    &raw mut length,
                    std::ptr::null_mut(),
                    0,
                )
            };
            answer == 0
        }
        #[cfg(not(target_os = "macos"))]
        std::fs::read(format!("/proc/{other}/environ")).is_ok()
    }

    #[test]
    fn one_shut_in_reads_and_does_nothing_else() {
        if std::env::var_os("GLUT_SANDBOXED").is_some() {
            return;
        }
        let top = std::env::temp_dir().join(format!("glut-shut-in-{}", std::process::id()));
        std::fs::create_dir_all(top.join("open")).unwrap();
        crate::own::goes_with_the_test(&top);
        for file in ["open/file", "file"] {
            std::fs::write(top.join(file), "words").unwrap();
        }
        let top = top.real().unwrap();
        let said = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sandbox::alone::tests::helper_for_the_one_shut_in",
                "--nocapture",
            ])
            .env("GLUT_TEST_SHUT_IN", &top)
            .output()
            .unwrap();
        let words = String::from_utf8_lossy(&said.stdout);
        for (what, may) in [
            ("read", true),
            // Linux keeps no file from it: it can tell nobody.
            ("read elsewhere", cfg!(target_os = "linux")),
            (
                "read what another was started with",
                cfg!(target_os = "linux"),
            ),
            ("write", false),
            ("write what was open", false),
            ("listen", false),
            ("start", false),
        ] {
            assert!(
                words.contains(&format!("may {what}: {may}")),
                "{what}: {words}{}",
                String::from_utf8_lossy(&said.stderr)
            );
        }
        assert!(top.join("open/file").exists());
        assert_eq!(std::fs::read(top.join("before")).unwrap(), b"");
    }
}
