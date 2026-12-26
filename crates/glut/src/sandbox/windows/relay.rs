//! The one way out of the sandbox: a command there reaches no address of this machine nor any other, only what listens
//! beside it in the sandbox. There the helper listens, and asks the starter outside for a line to the run's proxy each
//! time a command connects: one byte over a pipe it was started with. The answer is the two ends of a new line, already
//! open in the helper. So a command that made itself the helper would get no further than to the proxy, which judges
//! every connection.

use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::windows::io::{AsRawHandle as _, BorrowedHandle, FromRawHandle as _, OwnedHandle};
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{
    DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::start::hand_on;
use crate::win::owned;

/// The most lines open at once, as the proxy serves at once: one more is closed right away.
const MOST_OPEN: usize = 64;
/// How a line's two ends are told: the one to read from, the one to write to; twice zero where there is none.
type Ends = [u8; 16];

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

/// The helper's side, before it is started: the end it reads the answers from and the end it asks at.
pub(super) struct Inside {
    pub(super) answers: OwnedHandle,
    pub(super) asks: OwnedHandle,
}

/// The two sides of a new relay.
pub(super) fn sides() -> io::Result<(Outside, Inside)> {
    let ((asked, asks), (answers, told)) = (pipe()?, pipe()?);
    let outside = Outside {
        asked: asked.into(),
        answers: told.into(),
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
fn line_to(port: u16, helper: &OwnedHandle, counted: Counted) -> io::Result<Ends> {
    let proxy = TcpStream::connect(("127.0.0.1", port))?;
    let ((their_from, to), (from, their_to)) = (pipe()?, pipe()?);
    let ends = [give(their_from, helper)?, give(their_to, helper)?];
    std::thread::spawn(move || {
        let _counted = counted;
        carry(&proxy, from.into(), to.into());
    });
    let mut told = Ends::default();
    told[..8].copy_from_slice(&ends[0].to_le_bytes());
    told[8..].copy_from_slice(&ends[1].to_le_bytes());
    Ok(told)
}

/// Moves `handle` into the program `to`: the number it has there.
fn give(handle: OwnedHandle, to: &OwnedHandle) -> io::Result<u64> {
    let mut there: HANDLE = null_mut();
    // SAFETY: both programs' handles are open. The call closes the source whether it succeeds or not, so nobody else
    // may close it after.
    let given = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            std::os::windows::io::IntoRawHandle::into_raw_handle(handle),
            to.as_raw_handle(),
            &raw mut there,
            0,
            0,
            DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE,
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
    /// Listens on a port of its own — the proxy's is taken: the sandbox shares the machine's — for a helper started
    /// with the handles `answers` and `asks` (see [`Inside`]), which no program it starts gets.
    ///
    /// # Safety
    ///
    /// Both must be handles this program was started with, and nobody else's.
    pub(super) unsafe fn new(answers: HANDLE, asks: HANDLE) -> io::Result<Self> {
        hand_on(answers, false)?;
        hand_on(asks, false)?;
        Ok(Self {
            listener: TcpListener::bind(("127.0.0.1", 0))?,
            // SAFETY: the caller's word.
            answers: unsafe { File::from_raw_handle(answers) },
            asks: unsafe { File::from_raw_handle(asks) },
        })
    }

    pub(super) fn port(&self) -> io::Result<u16> {
        Ok(self.listener.local_addr()?.port())
    }

    /// Hands every connection on to the proxy, for as long as this program runs.
    pub(super) fn serve(mut self) {
        for client in self.listener.incoming().flatten() {
            let mut told = Ends::default();
            let answered = self
                .asks
                .write_all(&[1])
                .and_then(|()| self.answers.read_exact(&mut told));
            if answered.is_err() {
                return;
            }
            let end = |at: usize| {
                let number = u64::from_le_bytes(std::array::from_fn(|byte| told[at + byte]));
                usize::try_from(number).ok().filter(|number| *number != 0)
            };
            let (Some(from), Some(to)) = (end(0), end(8)) else {
                continue;
            };
            // SAFETY: the starter opened both in this program, for this line alone.
            let [from, to] = [from, to].map(|end| unsafe {
                File::from_raw_handle(std::ptr::with_exposed_provenance_mut(end))
            });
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

/// The two ends as the program about to be started takes them.
pub(super) fn handed(inside: &Inside) -> [BorrowedHandle<'_>; 2] {
    use std::os::windows::io::AsHandle as _;
    [inside.answers.as_handle(), inside.asks.as_handle()]
}
