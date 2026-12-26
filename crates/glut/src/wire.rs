//! A line between two programs of the owner's on this machine, known by a file in a folder only they may enter: a Unix
//! socket, on Windows a named pipe. Nobody else's program gets through, whichever end it is at.
//!
//! A sandboxed command must reach neither: the sandbox refuses it every socket but its proxy's, and every pipe.

use std::io;
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// One end that waits for others.
pub struct Listener(system::Listener);

impl Listener {
    /// Listens at `path`, which must not be there; whoever makes it clears it away at its end.
    ///
    /// # Errors
    ///
    /// What the system says.
    pub fn bind(path: &Path) -> io::Result<Self> {
        system::Listener::bind(path).map(Listener)
    }

    /// The next one to come, a program of this user's or not ([`Line::is_ours`]).
    ///
    /// # Errors
    ///
    /// What the system says; the next call may go well.
    pub async fn accept(&mut self) -> io::Result<Line> {
        self.0.accept().await.map(Line)
    }
}

/// A line to another program.
pub struct Line(system::Line);

impl Line {
    /// The line to whoever listens at `path`.
    ///
    /// # Errors
    ///
    /// `NotFound` or `ConnectionRefused` where nobody does any more, else what the system says.
    pub async fn to(path: &Path) -> io::Result<Self> {
        system::connect(path).await.map(Line)
    }

    /// Whether the program at the other end runs as the user this one runs as.
    pub fn is_ours(&self) -> bool {
        system::is_ours(&self.0)
    }

    /// Ends the line once the other end has read what was written: a Unix socket keeps that for it, a pipe does not.
    pub async fn finish(self) {
        system::finish(self.0).await;
    }
}

impl AsyncRead for Line {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().0).poll_read(cx, buf)
    }
}

impl AsyncWrite for Line {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().0).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().0).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().0).poll_shutdown(cx)
    }
}

#[cfg(unix)]
mod system {
    use std::io;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;

    use tokio::net::{UnixListener, UnixStream};

    pub(super) struct Listener(UnixListener);
    pub(super) type Line = UnixStream;

    impl Listener {
        pub(super) fn bind(path: &Path) -> io::Result<Self> {
            let listener = UnixListener::bind(path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Listener(listener))
        }

        pub(super) async fn accept(&mut self) -> io::Result<Line> {
            Ok(self.0.accept().await?.0)
        }
    }

    pub(super) async fn connect(path: &Path) -> io::Result<Line> {
        UnixStream::connect(path).await
    }

    pub(super) fn is_ours(line: &Line) -> bool {
        line.peer_cred()
            .is_ok_and(|peer| peer.uid() == rustix::process::getuid().as_raw())
    }

    pub(super) async fn finish(_line: Line) {}
}

#[cfg(windows)]
mod system {
    use std::io;
    use std::os::windows::io::{AsRawHandle as _, RawHandle};
    use std::path::Path;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use std::time::Duration;

    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };
    use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
    use windows_sys::Win32::Security::Authorization::SE_KERNEL_OBJECT;
    use windows_sys::Win32::Storage::FileSystem::FlushFileBuffers;

    use crate::{oauth, own, win};

    /// Where every pipe of the machine has its name. The file of a line says which is its own: a random one, so that
    /// nobody who may not read the file can take the name first or guess it.
    const PIPES: &str = r"\\.\pipe\glut-";
    /// The longest name read from a line's file.
    const MOST_NAME: u64 = 256;
    /// The user this runs as may do anything with the pipe, nobody else and no other machine may do anything.
    /// A program of theirs that runs with less trust than usual, as a browser's pages do, neither reads nor writes it.
    const OURS_ALONE: &str = "O:{user}D:P(A;;GA;;;{user})S:(ML;;NWNR;;;ME)";
    /// What a pipe keeps of one side's words until the other reads them.
    const KEPT: u32 = 128 * 1024;
    /// How long one waits before asking again where every end was taken for a moment.
    const BUSY: Duration = Duration::from_millis(20);

    pub(super) struct Listener {
        name: String,
        /// The end the next one gets: made before it comes, so that one always is there.
        next: Option<NamedPipeServer>,
    }

    pub(super) enum Line {
        Server(NamedPipeServer),
        Client(NamedPipeClient),
    }

    impl Line {
        fn as_raw_handle(&self) -> RawHandle {
            match self {
                Line::Server(line) => line.as_raw_handle(),
                Line::Client(line) => line.as_raw_handle(),
            }
        }
    }

    fn end(name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let rights = win::Rights::of(OURS_ALONE)?;
        let mut attributes = rights.attributes();
        // SAFETY: the attributes and the rights they point to live through the call.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .in_buffer_size(KEPT)
                .out_buffer_size(KEPT)
                .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
        }
    }

    impl Listener {
        pub(super) fn bind(path: &Path) -> io::Result<Self> {
            use std::io::Write as _;
            let name = format!("{PIPES}{}", oauth::random_text().map_err(io::Error::other)?);
            let next = Some(end(&name, true)?);
            own::open(path, own::options().write(true).create_new(true))?
                .write_all(name.as_bytes())?;
            Ok(Listener { name, next })
        }

        pub(super) async fn accept(&mut self) -> io::Result<Line> {
            let waiting = match self.next.take() {
                Some(waiting) => waiting,
                None => end(&self.name, false)?,
            };
            // Kept while it waits: whoever gives up waiting leaves the end there.
            let waiting = self.next.insert(waiting);
            if let Err(err) = waiting.connect().await {
                // The new end first: were there none for a moment, somebody else could take the name.
                let next = end(&self.name, false).ok();
                self.next = next;
                return Err(err);
            }
            let taken = self.next.take().ok_or(io::ErrorKind::NotConnected)?;
            // None where the system has none now: the next call tries again.
            self.next = end(&self.name, false).ok();
            Ok(Line::Server(taken))
        }
    }

    pub(super) async fn connect(path: &Path) -> io::Result<Line> {
        use std::io::Read as _;
        let mut name = String::new();
        own::open(path, own::options().read(true))?
            .take(MOST_NAME)
            .read_to_string(&mut name)?;
        if !name.starts_with(PIPES) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        loop {
            match ClientOptions::new().open(&name) {
                Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                    tokio::time::sleep(BUSY).await;
                }
                opened => return opened.map(Line::Client),
            }
        }
    }

    pub(super) fn is_ours(line: &Line) -> bool {
        match line {
            // Who may not open the pipe never got here.
            Line::Server(_) => true,
            // Another program may have made a pipe of the name once ours had ended, a sandboxed command of the
            // owner's too: the names of all pipes are there for everyone to see.
            Line::Client(line) => {
                let line = line.as_raw_handle();
                win::is_ours(line, SE_KERNEL_OBJECT) && win::is_trusted(line, SE_KERNEL_OBJECT)
            }
        }
    }

    pub(super) async fn finish(line: Line) {
        // The system answers once the other end has read it all, or is gone. On a thread of its own, which holds up no
        // end of Glut's where the other one never reads.
        let (send, read) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            // SAFETY: the pipe is open until the line is dropped, after the call.
            unsafe { FlushFileBuffers(line.as_raw_handle()) };
            let _ = send.send(line);
        });
        let _ = read.await;
    }

    impl AsyncRead for Line {
        fn poll_read(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            let read = match self.get_mut() {
                Line::Server(line) => Pin::new(line).poll_read(cx, buf),
                Line::Client(line) => Pin::new(line).poll_read(cx, buf),
            };
            // The other end closed it: the end of what it said, as with a socket.
            match read {
                Poll::Ready(Err(err)) if err.kind() == io::ErrorKind::BrokenPipe => {
                    Poll::Ready(Ok(()))
                }
                read => read,
            }
        }
    }

    impl AsyncWrite for Line {
        fn poll_write(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            match self.get_mut() {
                Line::Server(line) => Pin::new(line).poll_write(cx, buf),
                Line::Client(line) => Pin::new(line).poll_write(cx, buf),
            }
        }

        fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            match self.get_mut() {
                Line::Server(line) => Pin::new(line).poll_flush(cx),
                Line::Client(line) => Pin::new(line).poll_flush(cx),
            }
        }

        fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            match self.get_mut() {
                Line::Server(line) => Pin::new(line).poll_shutdown(cx),
                Line::Client(line) => Pin::new(line).poll_shutdown(cx),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The owner's user, but no label, or that of a program with less trust: what a sandboxed command could make.
        #[tokio::test]
        async fn a_pipe_that_lets_less_trusted_programs_in_is_not_ours() {
            let dir = std::env::temp_dir().join(format!("glut-wire-label-{}", std::process::id()));
            crate::own::goes_with_the_test(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            own::make_dir_all(&dir).unwrap();
            for (nth, (label, ours)) in [
                ("S:(ML;;NWNR;;;ME)", true),
                ("S:(ML;;NW;;;LW)", false),
                ("", false),
            ]
            .into_iter()
            .enumerate()
            {
                let name = format!("{PIPES}test-{}-{nth}", std::process::id());
                let rights = win::Rights::of(&format!("O:{{user}}D:P(A;;GA;;;{{user}}){label}"));
                let rights = rights.unwrap();
                let mut attributes = rights.attributes();
                // SAFETY: the attributes and the rights they point to live through the call.
                let made = unsafe {
                    ServerOptions::new()
                        .create_with_security_attributes_raw(&name, (&raw mut attributes).cast())
                };
                let _made = made.unwrap();
                let path = dir.join(nth.to_string());
                std::fs::write(&path, &name).unwrap();
                let line = connect(&path).await.unwrap();
                assert_eq!(is_ours(&line), ours, "{label}");
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::*;

    #[tokio::test]
    async fn two_programs_talk_and_nobody_listens_after_the_end() {
        let dir = std::env::temp_dir().join(format!("glut-wire-{}", std::process::id()));
        crate::own::goes_with_the_test(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        crate::own::make_dir_all(&dir).unwrap();
        let path = dir.join("one.sock");
        let missing = Line::to(&path).await.err().unwrap();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        let mut listener = Listener::bind(&path).unwrap();
        assert!(Listener::bind(&path).is_err());
        let serve = async {
            for _ in 0..2 {
                let mut line = listener.accept().await.unwrap();
                assert!(line.is_ours());
                let mut asked = [0; 3];
                line.read_exact(&mut asked).await.unwrap();
                // More than a pipe hands over at once.
                line.write_all(&asked.repeat(50_000)).await.unwrap();
                line.finish().await;
            }
        };
        let ask = async {
            for word in ["one", "two"] {
                let mut line = Line::to(&path).await.unwrap();
                assert!(line.is_ours());
                line.write_all(word.as_bytes()).await.unwrap();
                let mut said = String::new();
                line.read_to_string(&mut said).await.unwrap();
                assert_eq!(said, word.repeat(50_000));
            }
        };
        tokio::join!(serve, ask);
        drop(listener);
        // A program another test starts holds the listener too until it is under way.
        let gone = async {
            loop {
                if let Err(gone) = Line::to(&path).await {
                    return gone.kind();
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        let gone = tokio::time::timeout(std::time::Duration::from_secs(10), gone);
        let gone = gone.await.unwrap();
        let over = [io::ErrorKind::ConnectionRefused, io::ErrorKind::NotFound];
        assert!(over.contains(&gone), "{gone:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
