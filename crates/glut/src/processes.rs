//! Other programs of this machine, by the number the system gives each. A number is given again once its program has
//! ended: what is asked here is true of that moment.

use std::io;
use std::process::Command;

/// Whether the program `id` runs, as the user Glut runs as.
pub fn is_ours(id: u32) -> bool {
    system::is_ours(id)
}

/// Whether there is no program `id` any more; not known counts as no.
pub fn has_ended(id: u32) -> bool {
    system::has_ended(id)
}

/// Asks the program `id` to end. Windows has no way to ask one without a window: one that waits for the word
/// ([`asked_to_end`]) gets it there, any other is ended.
///
/// # Errors
///
/// What the system says: there is none, or it is another user's.
pub fn ask_to_end(id: u32) -> io::Result<()> {
    system::ask_to_end(id)
}

/// Until this program is asked to end ([`ask_to_end`], or by the system); where it cannot be told, for ever.
pub async fn asked_to_end() {
    system::asked_to_end().await;
}

/// Makes this program into `command`, with this one's terminal: what it held is gone. Windows cannot: there the new one
/// runs below this one, which waits for it and gives back how it ended.
///
/// # Errors
///
/// Why it did not start.
pub fn become_it(command: Command) -> io::Result<i32> {
    system::become_it(command)
}

/// The programs that listen on `port` of this machine's own address (`127.0.0.1`); `None` where it cannot be told.
#[cfg(windows)]
pub fn listening_on(port: u16) -> Option<Vec<u32>> {
    system::listening_on(port)
}

#[cfg(unix)]
mod system {
    use std::io;
    use std::os::unix::process::CommandExt as _;
    use std::process::Command;

    use rustix::io::Errno;
    use rustix::process::{Pid, Signal, kill_process, test_kill_process};
    use tokio::signal::unix::{SignalKind, signal};

    fn known(id: u32) -> Option<Pid> {
        Pid::from_raw(i32::try_from(id).ok()?)
    }

    pub(super) fn is_ours(id: u32) -> bool {
        // Another user's program answers that it is not ours to signal.
        known(id).is_some_and(|id| test_kill_process(id).is_ok())
    }

    pub(super) fn has_ended(id: u32) -> bool {
        known(id).is_some_and(|id| test_kill_process(id) == Err(Errno::SRCH))
    }

    pub(super) fn ask_to_end(id: u32) -> io::Result<()> {
        let id = known(id).ok_or(io::ErrorKind::InvalidInput)?;
        Ok(kill_process(id, Signal::TERM)?)
    }

    pub(super) async fn asked_to_end() {
        match signal(SignalKind::terminate()) {
            Ok(mut told) => {
                told.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    }

    pub(super) fn become_it(mut command: Command) -> io::Result<i32> {
        // Only comes back when it could not start.
        Err(command.exec())
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::OsStr;
    use std::io;
    use std::os::windows::io::{AsRawHandle as _, OwnedHandle};
    use std::process::Command;

    use windows_sys::Win32::Foundation::{
        ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    };
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows_sys::Win32::Security::Authorization::SE_KERNEL_OBJECT;
    use windows_sys::Win32::Storage::FileSystem::READ_CONTROL;
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
    use windows_sys::Win32::System::Threading::{
        CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, SetEvent, TerminateProcess, WaitForSingleObject,
    };

    use crate::win::{self, Rights};

    pub(super) fn is_ours(id: u32) -> bool {
        win::program(id, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE).is_ok_and(
            |program| {
                // SAFETY: the handle is open and may be waited for.
                let waited = unsafe { WaitForSingleObject(program.as_raw_handle(), 0) };
                waited == WAIT_TIMEOUT && win::is_our_program(&program)
            },
        )
    }

    pub(super) fn has_ended(id: u32) -> bool {
        match win::program(id, PROCESS_SYNCHRONIZE) {
            // One that ended keeps its number while somebody still holds it.
            // SAFETY: the handle is open and may be waited for.
            Ok(program) => {
                (unsafe { WaitForSingleObject(program.as_raw_handle(), 0) }) == WAIT_OBJECT_0
            }
            Err(err) => id != 0 && err.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32),
        }
    }

    /// The event a program that waits to be asked to end is told by, made for the user alone.
    fn word_to(id: u32) -> Vec<u16> {
        win::wide(OsStr::new(&format!("Local\\glut-end-{id}")))
    }

    pub(super) async fn asked_to_end() {
        let (tell, told) = tokio::sync::oneshot::channel();
        // Made before anything is waited for: whoever asks from now on is heard.
        if let Ok(event) = Rights::of(win::OURS_ALONE).and_then(|rights| {
            let (name, attributes) = (word_to(std::process::id()), rights.attributes());
            // SAFETY: the rights and the name live through the call.
            let made = unsafe { CreateEventW(&raw const attributes, 1, 0, name.as_ptr()) };
            let was_there =
                io::Error::last_os_error().raw_os_error() == Some(ERROR_ALREADY_EXISTS as i32);
            // Somebody else's of this name would let them end this program.
            win::owned(made).and_then(|event| match was_there {
                true => Err(io::ErrorKind::AlreadyExists.into()),
                false => Ok(event),
            })
        }) {
            // A thread of its own: a wait like this one is not given up, and nothing waits for it at the end.
            std::thread::spawn(move || {
                // SAFETY: the handle is open for as long as the thread waits.
                let waited = unsafe { WaitForSingleObject(event.as_raw_handle(), INFINITE) };
                if waited == WAIT_OBJECT_0 {
                    let _ = tell.send(());
                }
            });
        }
        let word = async {
            if told.await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        let closed = async {
            match tokio::signal::windows::ctrl_close() {
                Ok(mut closed) => {
                    closed.recv().await;
                }
                Err(_) => std::future::pending().await,
            }
        };
        tokio::select! { () = word => {}, () = closed => {} }
    }

    pub(super) fn ask_to_end(id: u32) -> io::Result<()> {
        // SAFETY: the name ends with a zero and outlives the call.
        let event =
            unsafe { OpenEventW(EVENT_MODIFY_STATE | READ_CONTROL, 0, word_to(id).as_ptr()) };
        // A command in the sandbox may have made one of this name, for the program to go on unasked.
        let ours = |event: &OwnedHandle| {
            let event = event.as_raw_handle();
            win::is_ours(event, SE_KERNEL_OBJECT) && win::is_trusted(event, SE_KERNEL_OBJECT)
        };
        if let Some(event) = win::owned(event).ok().filter(ours) {
            // SAFETY: the handle is open and may set the event.
            return match unsafe { SetEvent(event.as_raw_handle()) } {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            };
        }
        let program = win::program(id, PROCESS_TERMINATE)?;
        // SAFETY: the handle is open and may end the program.
        if unsafe { TerminateProcess(program.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn become_it(mut command: Command) -> io::Result<i32> {
        let mut program = command.spawn()?;
        // Its terminal is this one's: Ctrl+C there is a word to the new program alone. Set only now, as a program
        // started from here would take it over.
        // SAFETY: no handler is given: this program just does not hear it any more.
        unsafe { SetConsoleCtrlHandler(None, 1) };
        Ok(program.wait()?.code().unwrap_or(1))
    }

    /// The addresses `127.0.0.1` belongs to, as the system numbers them (`AF_INET`).
    const IPV4: u32 = 2;
    /// How often the table is asked for: it may grow between hearing its size and reading it.
    const TRIES: u32 = 5;

    pub(super) fn listening_on(port: u16) -> Option<Vec<u32>> {
        let mut table: Vec<u32> = Vec::new();
        for _ in 0..TRIES {
            let mut size = u32::try_from(size_of_val(&table[..])).ok()?;
            // SAFETY: the buffer and its size belong together; its numbers lie as the table's do.
            let said = unsafe {
                GetExtendedTcpTable(
                    table.as_mut_ptr().cast(),
                    &raw mut size,
                    0,
                    IPV4,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            match said {
                0 => return Some(listeners(&table, port)),
                ERROR_INSUFFICIENT_BUFFER => {
                    table = vec![0; (size as usize).div_ceil(size_of::<u32>())];
                }
                _ => return None,
            }
        }
        None
    }

    /// The programs of `table` (how many lines, then each line's numbers) listening on `port` where `127.0.0.1` leads.
    fn listeners(table: &[u32], port: u16) -> Vec<u32> {
        const LINE: usize = size_of::<MIB_TCPROW_OWNER_PID>() / size_of::<u32>();
        let Some((lines, rest)) = table.split_first() else {
            return Vec::new();
        };
        let here = u32::from_ne_bytes([127, 0, 0, 1]);
        let (rows, _) = rest.as_chunks::<LINE>();
        rows.iter()
            .take(*lines as usize)
            .filter_map(|&[_state, address, at, _far, _far_port, program]| {
                // The port's two bytes as the net sends them.
                let at = u16::from_be_bytes([at.to_ne_bytes()[0], at.to_ne_bytes()[1]]);
                (at == port && [here, 0].contains(&address)).then_some(program)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_runs_until_it_ends() {
        assert!(is_ours(std::process::id()) && !has_ended(std::process::id()));
        assert!(!is_ours(0) && !has_ended(0));
        let mut command = if cfg!(windows) {
            let mut ping = std::process::Command::new("ping");
            ping.args(["-n", "60", "127.0.0.1"]);
            ping
        } else {
            let mut sleep = std::process::Command::new("sleep");
            sleep.arg("60");
            sleep
        };
        let mut child = command.stdout(std::process::Stdio::null()).spawn().unwrap();
        let id = child.id();
        assert!(is_ours(id) && !has_ended(id));
        ask_to_end(id).unwrap();
        child.wait().unwrap();
        drop(child);
        assert!(has_ended(id) && !is_ours(id));
        assert!(ask_to_end(id).is_err());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_program_that_waits_for_the_word_is_told_not_ended() {
        let mut waits = std::pin::pin!(asked_to_end());
        let soon = std::time::Duration::from_millis(50);
        assert!(tokio::time::timeout(soon, &mut waits).await.is_err());
        ask_to_end(std::process::id()).unwrap();
        waits.await;
    }

    /// One of the name that anybody could have made, as a command in the sandbox may: the program is ended all the same.
    #[cfg(windows)]
    #[test]
    fn a_word_nobody_of_ours_waits_for_ends_no_less() {
        use std::os::windows::io::AsRawHandle as _;
        use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
        let mut command = std::process::Command::new("ping");
        command.args(["-n", "60", "127.0.0.1"]);
        let mut child = command.stdout(std::process::Stdio::null()).spawn().unwrap();
        let name = format!("Local\\glut-end-{}", child.id());
        let name = crate::win::wide(std::ffi::OsStr::new(&name));
        // SAFETY: the name ends with a zero and lives through the call.
        let made = unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) };
        let made = crate::win::owned(made).unwrap();
        ask_to_end(child.id()).unwrap();
        assert!(!child.wait().unwrap().success());
        // SAFETY: the handle is open.
        let set = unsafe { WaitForSingleObject(made.as_raw_handle(), 0) } == 0;
        assert!(!set, "that one was told instead");
    }

    #[cfg(windows)]
    #[test]
    fn who_listens_on_a_port_is_told() {
        let here = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = here.local_addr().unwrap().port();
        assert_eq!(listening_on(port), Some(vec![std::process::id()]));
        drop(here);
        assert_eq!(listening_on(port), Some(Vec::new()));
    }
}
