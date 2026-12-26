//! The one way out of the sandbox: a command there reaches no address of this machine nor any other, only what listens
//! beside it in the sandbox. There the helper listens, and asks the starter outside for a line to the run's proxy each
//! time a command connects: one byte over a pipe it was started with. The answer is the two ends of a new line, already
//! open in the helper. So a command that made itself the helper would get no further than to the proxy, which judges
//! every connection.
//!
//! A program started in the sandbox can count on its input, output and error alone: the handles it is given have other
//! numbers there, and only for these three does it learn which (measured on build 26200.10251). So the helper's input is
//! the pipe the answers come over, and what it needs beside — the end it asks at, and the input meant for the command —
//! is opened in it once it runs, as every line is, and told over that pipe.

use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE, SetStdHandle};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::start::hand_on;
use crate::win::owned;

/// The most lines open at once, as the proxy serves at once: one more is closed right away.
const MOST_OPEN: usize = 64;
/// Longer than a connection within one machine ever takes.
const HEARD_WITHIN: Duration = Duration::from_secs(1);
/// How two handles opened in the helper are told: a line's end to read from and its end to write to; at first the
/// command's input and the end to ask at. Zero stands for none.
type Told = [u8; 16];

fn told([first, second]: [u64; 2]) -> Told {
    let mut told = Told::default();
    told[..8].copy_from_slice(&first.to_le_bytes());
    told[8..].copy_from_slice(&second.to_le_bytes());
    told
}

/// The next two told by the starter, each where there is one.
fn hear(answers: &mut File) -> io::Result<[Option<HANDLE>; 2]> {
    let mut told = Told::default();
    answers.read_exact(&mut told)?;
    Ok([0, 8].map(|at| {
        let number = u64::from_le_bytes(std::array::from_fn(|byte| told[at + byte]));
        let number = usize::try_from(number).ok().filter(|number| *number != 0);
        number.map(std::ptr::with_exposed_provenance_mut)
    }))
}

/// One way between two programs: the end to read from and the end to write to.
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut from, mut to): (HANDLE, HANDLE) = (null_mut(), null_mut());
    // SAFETY: both places are this frame's own; the handles are closed when they are dropped.
    if unsafe { CreatePipe(&raw mut from, &raw mut to, std::ptr::null(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((owned(from)?, owned(to)?))
}

/// The starter's side: where it is asked for lines, and where it answers.
pub(super) struct Outside {
    asked: File,
    answers: File,
}

/// The helper's side, before it runs.
pub(super) struct Inside {
    /// Where it reads the answers: it is started with this as its input.
    pub(super) answers: OwnedHandle,
    asks: OwnedHandle,
}

/// The two sides of a new relay.
pub(super) fn sides() -> io::Result<(Outside, Inside)> {
    let ((asked, asks), (answers, answered)) = (pipe()?, pipe()?);
    let outside = Outside {
        asked: asked.into(),
        answers: answered.into(),
    };
    Ok((outside, Inside { answers, asks }))
}

/// One open line, counted until it is dropped.
struct Counted(Arc<AtomicUsize>);

impl Counted {
    /// Only the relay's own loop adds: the count cannot pass the limit between the look and the add.
    fn one_more(open: &Arc<AtomicUsize>) -> Option<Self> {
        if open.load(Ordering::SeqCst) >= MOST_OPEN {
            return None;
        }
        open.fetch_add(1, Ordering::SeqCst);
        Some(Counted(Arc::clone(open)))
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Outside {
    /// Gives `helper`, which runs and waits for it, what it could not be started with: the end it asks at, and this
    /// program's own input for the command. Only the helper holds its side of the relay then, so each side hears that
    /// the other has ended.
    pub(super) fn meet(&mut self, helper: &OwnedHandle, inside: Inside) -> io::Result<()> {
        // SAFETY: takes no pointers.
        let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        let input = if input.is_null() || input == INVALID_HANDLE_VALUE {
            0
        } else {
            give(input, helper)?
        };
        let asks = give(inside.asks.as_raw_handle(), helper)?;
        self.answers.write_all(&told([input, asks]))
    }

    /// Opens a line to the proxy at `port` each time `helper` asks for one, until it has ended.
    pub(super) fn serve(mut self, helper: &OwnedHandle, port: u16) {
        let open = Arc::default();
        while self.asked.read_exact(&mut [0]).is_ok() {
            let line =
                Counted::one_more(&open).and_then(|counted| line_to(port, helper, counted).ok());
            if self.answers.write_all(&line.unwrap_or_default()).is_err() {
                return;
            }
        }
    }
}

/// A new line between the proxy at `port` and `helper`, and its ends there.
fn line_to(port: u16, helper: &OwnedHandle, counted: Counted) -> io::Result<Told> {
    let proxy = TcpStream::connect(("127.0.0.1", port))?;
    let ((their_from, to), (from, their_to)) = (pipe()?, pipe()?);
    let ends = [
        give(their_from.as_raw_handle(), helper)?,
        give(their_to.as_raw_handle(), helper)?,
    ];
    std::thread::spawn(move || {
        let _counted = counted;
        carry(&proxy, from.into(), to.into());
    });
    Ok(told(ends))
}

/// Opens what `handle` names in the program `to` as well: the number it has there. Nothing `to` starts gets it by
/// itself.
fn give(handle: HANDLE, to: &OwnedHandle) -> io::Result<u64> {
    let mut there: HANDLE = null_mut();
    // SAFETY: the program's handle is open, and the call writes one number; a `handle` that is none is refused.
    let given = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle,
            to.as_raw_handle(),
            &raw mut there,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    };
    if given == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(there.addr() as u64)
}

/// The helper's side of the relay, listening where the commands in the sandbox reach it.
pub(super) struct Listening {
    listener: TcpListener,
    answers: File,
    asks: File,
}

impl Listening {
    /// Takes the starter's word over this program's input ([`Outside::meet`]), which is the command's after it, and
    /// listens on a port of its own: the proxy's is taken, since the sandbox shares the machine's.
    ///
    /// # Safety
    ///
    /// This program was started as the helper, and nothing has read its input.
    pub(super) unsafe fn new() -> io::Result<Self> {
        // SAFETY: takes no pointers.
        let answers = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        hand_on(answers, false)?;
        // SAFETY: the caller's word: the input is this side's own pipe, and nobody else's from here on.
        let mut answers = unsafe { File::from_raw_handle(answers) };
        let [input, asks] = hear(&mut answers)?;
        // SAFETY: takes no pointers.
        if unsafe { SetStdHandle(STD_INPUT_HANDLE, input.unwrap_or_default()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let asks = asks.ok_or_else(|| io::Error::other("the starter told no way to ask it"))?;
        Ok(Self {
            listener: TcpListener::bind(("127.0.0.1", 0))?,
            answers,
            // SAFETY: the starter opened it in this program, for this one.
            asks: unsafe { File::from_raw_handle(asks) },
        })
    }

    pub(super) fn port(&self) -> io::Result<u16> {
        Ok(self.listener.local_addr()?.port())
    }

    /// Whether what runs in the sandbox reaches it: before its updates of September 2026, Windows let no program in one
    /// be reached there.
    pub(super) fn is_heard(&self) -> bool {
        let here = self.listener.local_addr();
        let line = here.and_then(|here| TcpStream::connect_timeout(&here, HEARD_WITHIN));
        // Taken off the row again: it is no command's, and the proxy hears nothing of it.
        line.is_ok() && self.listener.accept().is_ok()
    }

    /// Hands every connection on to the proxy, for as long as this program runs.
    pub(super) fn serve(mut self) {
        for client in self.listener.incoming().flatten() {
            let asked = self.asks.write_all(&[1]);
            let Ok(ends) = asked.and_then(|()| hear(&mut self.answers)) else {
                return;
            };
            let [Some(from), Some(to)] = ends else {
                continue;
            };
            // SAFETY: the starter opened both in this program, for this line alone.
            let [from, to] = [from, to].map(|end| unsafe { File::from_raw_handle(end) });
            std::thread::spawn(move || carry(&client, from, to));
        }
    }
}

/// Carries both ways between a connection and the two ends of a line, until either side has ended its half, and ends
/// the other's then.
fn carry(connection: &TcpStream, mut from: File, mut to: File) {
    std::thread::scope(|both| {
        both.spawn(move || {
            let _ = io::copy(&mut &*connection, &mut to);
            drop(to);
        });
        let _ = io::copy(&mut from, &mut &*connection);
        // Said to whoever still writes at the other end.
        drop(from);
        let _ = connection.shutdown(Shutdown::Write);
    });
}
