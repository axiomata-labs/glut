//! A program ended with everything it started: a process group on Unix, a job on Windows.
//!
//! [`lead`] before the program is started, [`Group::of`] right after it. Not a fence: on Unix a child that leaves its
//! group (`setsid`, a daemon) is out of reach — the sandbox is the place for that.

use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};

/// Has `command` start as the first of a group of its own. On Windows it stands still until [`Group::of`] has put it
/// into its job, so that nothing it starts is left out: every program started so needs its group.
pub fn lead(command: &mut Command) {
    system::lead(command);
}

/// Has `command` start apart from this program's terminal, to go on when this one ends: what the terminal is told by
/// its keys (⌃C) and by its closing is none of it.
pub fn apart(command: &mut Command) {
    system::apart(command);
}

/// A running program's group, killed whole so its children go with it.
///
/// Shared by whoever may stop the program and the task that reaps it. Once it is reaped the group is forgotten
/// ([`Group::finish`]): an id kept after that could later name another group of the owner's.
#[derive(Clone)]
pub struct Group(Arc<Mutex<Option<system::Known>>>);

impl std::fmt::Debug for Group {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Group")
    }
}

impl Group {
    /// The group of the program `id`, started after [`lead`]; none where it is gone already.
    pub fn of(id: Option<u32>) -> Self {
        Group(Arc::new(Mutex::new(id.and_then(system::Known::of))))
    }

    /// Kills the group, if it is still known.
    pub fn kill(&self) {
        if let Some(known) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            known.kill();
        }
    }

    /// Asks the group to end, where the system has a way to ask; else kills it.
    pub fn ask_to_end(&self) {
        if let Some(known) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            known.ask_to_end();
        }
    }

    /// Kills what is left of the group and forgets it — right after its first program was reaped. While a member of
    /// the group lives, its id cannot be given to another, so this kill still hits only the program's own.
    pub fn finish(&self) {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(known) = known {
            known.kill();
        }
    }

    /// Forgets the group and leaves running what still runs of it, for a program that ended by itself.
    pub fn let_go(&self) {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(known) = known {
            known.let_go();
        }
    }
}

/// The code a program [`Group::kill`] ended leaves on Windows: the one ⌃C gives it there, for it was ended from outside
/// too.
#[cfg(windows)]
pub(crate) const STOPPED: u32 =
    windows_sys::Win32::Foundation::STATUS_CONTROL_C_EXIT.cast_unsigned();

/// Finishes its group when dropped, whichever way the code holding it ends.
pub struct Guard(pub Group);

impl Guard {
    /// Hands the group on, for a program that outlives the code that started it: whoever takes it finishes it.
    pub fn hand_on(mut self) -> Group {
        std::mem::replace(&mut self.0, Group::of(None))
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.finish();
    }
}

#[cfg(unix)]
mod system {
    use std::os::unix::process::CommandExt as _;
    use std::process::Command;

    use rustix::process::{Pid, Signal, kill_process_group};

    pub(super) fn lead(command: &mut Command) {
        command.process_group(0);
    }

    pub(super) fn apart(command: &mut Command) {
        lead(command);
    }

    /// The first program's id is its group's.
    pub(super) struct Known(Pid);

    impl Known {
        pub(super) fn of(id: u32) -> Option<Self> {
            Pid::from_raw(i32::try_from(id).ok()?).map(Known)
        }

        pub(super) fn kill(&self) {
            // Already gone is fine: the group ended by itself.
            let _ = kill_process_group(self.0, Signal::KILL);
        }

        pub(super) fn ask_to_end(&self) {
            let _ = kill_process_group(self.0, Signal::TERM);
        }

        pub(super) fn let_go(&self) {}
    }
}

#[cfg(windows)]
pub(crate) use system::{end_job, job_of};

#[cfg(windows)]
mod system {
    use std::io;
    use std::os::windows::io::{AsRawHandle as _, OwnedHandle};
    use std::os::windows::process::CommandExt as _;
    use std::process::Command;

    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread,
        PROCESS_SET_QUOTA, PROCESS_TERMINATE, ResumeThread, THREAD_SUSPEND_RESUME,
        TerminateProcess,
    };

    use crate::win::{self, owned};

    pub(super) fn apart(command: &mut Command) {
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }

    pub(super) fn lead(command: &mut Command) {
        command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
    }

    /// The job the program and all it starts run in: nothing in it can leave, and closing it ends them.
    pub(super) struct Known(OwnedHandle);

    impl Known {
        pub(super) fn of(id: u32) -> Option<Self> {
            // Whoever started it still holds the program, so its id is no other's.
            let program = win::program(id, PROCESS_SET_QUOTA | PROCESS_TERMINATE).ok()?;
            let held = job_of(&program).and_then(|job| {
                resume(id)?;
                Ok(Known(job))
            });
            if held.is_err() {
                // It stands still and would for ever, or runs where nobody could end what it starts.
                // SAFETY: the handle is open and may end the program.
                unsafe { TerminateProcess(program.as_raw_handle(), 1) };
            }
            held.ok()
        }

        pub(super) fn kill(&self) {
            // SAFETY: the handle is this job's own.
            unsafe { TerminateJobObject(self.0.as_raw_handle(), super::STOPPED) };
        }

        pub(super) fn let_go(&self) {
            // Refused, what is left of it ends with the job: nothing that could be told to anyone.
            let _ = limit(&self.0, 0);
        }

        /// Windows asks only a program with a window or a console of its own; these have neither.
        pub(super) fn ask_to_end(&self) {
            self.kill();
        }
    }

    /// A new job with `program` in it, and all it starts from then on. They end when the job's last handle is closed:
    /// they go with Glut too, however it ends.
    pub(crate) fn job_of(program: &OwnedHandle) -> io::Result<OwnedHandle> {
        // SAFETY: no name and no list of rights: a job only this process knows.
        let job = owned(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) })?;
        limit(&job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)?;
        // SAFETY: both handles are open.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), program.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// How long a program that was ended may still be in a call: into a drive that does not answer, say. None of its own
    /// code runs any more by then.
    const LAST_CALLS: std::time::Duration = std::time::Duration::from_secs(10);

    /// Ends all that runs in `job`, and waits until it is gone: to be ended is only asked for, and what is in the middle
    /// of a call goes on until that is done.
    pub(crate) fn end_job(job: &OwnedHandle) {
        // SAFETY: the handle is the job's.
        unsafe { TerminateJobObject(job.as_raw_handle(), super::STOPPED) };
        let asked = std::time::Instant::now();
        while asked.elapsed() < LAST_CALLS && running(job).is_ok_and(|count| count > 0) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// How many programs run in `job`.
    fn running(job: &OwnedHandle) -> io::Result<u32> {
        let mut counted = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the structure this class fills, by its size.
        let told = unsafe {
            QueryInformationJobObject(
                job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut counted).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if told == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(counted.ActiveProcesses)
    }

    /// Gives `job` the limits `flags`, and no other.
    fn limit(job: &OwnedHandle, flags: JOB_OBJECT_LIMIT) -> io::Result<()> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = flags;
        // SAFETY: the structure this class takes, by its size.
        let set = unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Lets the program `id`, started standing still, run. The standard library does not give out the handle of its
    /// first thread, so the thread is found by its program.
    fn resume(id: u32) -> io::Result<()> {
        // SAFETY: takes no pointers.
        let threads = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..THREADENTRY32::default()
        };
        // SAFETY: the entry says its own size.
        let mut found = unsafe { Thread32First(threads.as_raw_handle(), &raw mut entry) };
        while found != 0 {
            if entry.th32OwnerProcessID == id {
                // SAFETY: takes no pointers.
                let thread =
                    owned(unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) })?;
                // SAFETY: the handle is open and may resume the thread.
                if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                return Ok(());
            }
            // SAFETY: as above.
            found = unsafe { Thread32Next(threads.as_raw_handle(), &raw mut entry) };
        }
        Err(io::Error::other("the program has no thread to start"))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    use super::*;

    /// A shell that starts a long sleeper holding its output open, and waits for it. It writes once the sleeper is
    /// there: one just being started escapes what is sent to the group, until the next kill ([`Group::finish`]).
    fn with_a_child() -> Command {
        #[cfg(unix)]
        let (shell, args) = ("/bin/sh", ["-c", "sleep 60 & echo up; wait"]);
        #[cfg(windows)]
        let (shell, args) = ("cmd", ["/c", "echo up& ping -n 60 127.0.0.1"]);
        let mut command = Command::new(shell);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        command
    }

    #[test]
    fn a_program_ends_with_what_it_started() {
        for end in [
            Group::kill,
            Group::finish,
            Group::ask_to_end,
            |group: &Group| {
                drop(Guard(group.clone()));
            },
        ] {
            let mut command = with_a_child();
            lead(&mut command);
            let mut child = command.spawn().unwrap();
            let group = Group::of(Some(child.id()));
            let mut out = child.stdout.take().unwrap();
            // It runs: something is written.
            out.read_exact(&mut [0]).unwrap();
            let began = Instant::now();
            end(&group);
            assert!(!child.wait().unwrap().success());
            // What the shell started holds the output open: only its end closes it.
            out.read_to_end(&mut Vec::new()).unwrap();
            assert!(began.elapsed() < Duration::from_secs(20));
            group.finish();
            group.kill();
        }
    }

    #[test]
    fn how_a_program_ended_by_itself_is_told() {
        #[cfg(unix)]
        let mut command = Command::new("/bin/sh");
        #[cfg(unix)]
        command.args(["-c", "exit 3"]);
        #[cfg(windows)]
        let mut command = Command::new("cmd");
        #[cfg(windows)]
        command.args(["/c", "exit 3"]);
        lead(&mut command);
        let mut child = command.spawn().unwrap();
        let _group = Group::of(Some(child.id()));
        assert_eq!(child.wait().unwrap().code(), Some(3));
        Group::of(None).kill();
    }
}
