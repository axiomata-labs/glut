//! A line typed on the terminal without showing it: a key, a password.

use std::io;

/// Runs `read` with the terminal's echo off, and turns it back on whatever happens: on return, on a panic (the
/// guard) and on Ctrl-C (a signal task that restores it before the process ends).
pub(super) fn without_echo<T>(read: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    /// Puts the terminal back as it was when dropped.
    struct Restore(system::Terminal);

    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = self.0.restore();
        }
    }

    let before = system::Terminal::now()?;
    let on_signal = before.clone();
    let interrupt = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            let _ = on_signal.restore();
            eprintln!();
            std::process::exit(130);
        }
    });
    let restore = Restore(before);
    restore.0.hide()?;
    let result = read();
    drop(restore);
    interrupt.abort();
    result
}

#[cfg(unix)]
mod system {
    use std::io;

    use rustix::termios::{LocalModes, OptionalActions, Termios, tcgetattr, tcsetattr};

    /// How the terminal was set.
    #[derive(Clone)]
    pub(super) struct Terminal(Termios);

    impl Terminal {
        pub(super) fn now() -> io::Result<Self> {
            Ok(Terminal(tcgetattr(io::stdin())?))
        }

        /// Shows nothing of what is typed but the line's end.
        pub(super) fn hide(&self) -> io::Result<()> {
            let mut quiet = self.0.clone();
            quiet.local_modes.remove(LocalModes::ECHO);
            quiet.local_modes.insert(LocalModes::ECHONL);
            Ok(tcsetattr(io::stdin(), OptionalActions::Flush, &quiet)?)
        }

        pub(super) fn restore(&self) -> io::Result<()> {
            Ok(tcsetattr(io::stdin(), OptionalActions::Flush, &self.0)?)
        }
    }
}

#[cfg(windows)]
mod system {
    use std::io;
    use std::os::windows::io::AsRawHandle as _;

    use windows_sys::Win32::System::Console::{
        CONSOLE_MODE, ENABLE_ECHO_INPUT, GetConsoleMode, SetConsoleMode,
    };

    /// How the console was set.
    #[derive(Clone)]
    pub(super) struct Terminal(CONSOLE_MODE);

    impl Terminal {
        pub(super) fn now() -> io::Result<Self> {
            let mut mode = 0;
            // SAFETY: the handle is the process's own, and the mode is written to a value of this function's.
            if unsafe { GetConsoleMode(io::stdin().as_raw_handle(), &raw mut mode) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Terminal(mode))
        }

        fn set(mode: CONSOLE_MODE) -> io::Result<()> {
            // SAFETY: the handle is the process's own.
            if unsafe { SetConsoleMode(io::stdin().as_raw_handle(), mode) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        pub(super) fn hide(&self) -> io::Result<()> {
            Self::set(self.0 & !ENABLE_ECHO_INPUT)
        }

        pub(super) fn restore(&self) -> io::Result<()> {
            Self::set(self.0)
        }
    }
}
