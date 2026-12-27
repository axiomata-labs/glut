//! What is made, as Windows tells it: for each folder a command writes in, all that is made at any depth below it.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ACTION_ADDED, FILE_ACTION_RENAMED_NEW_NAME, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    ReadDirectoryChangesW,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

use super::{Answer, MOST_NEW_FOLDERS, Refusals, Rules};
use crate::group::Group;
use crate::paths::Real as _;
use crate::win::owned;

/// The most folders followed, each with all below it: with the one that ends the watch, as many as can be waited for.
const MOST_TOPS: usize = 63;
/// How much of what was made is kept until it is asked for, in the numbers the system writes it in: 256 KiB.
const KEPT: usize = 64 * 1024;
/// How long until something refused that could not be moved, open as it was in the command, is tried again.
const AGAIN: Duration = Duration::from_millis(50);
/// How long a command may hold open what is refused, and so keep it where the owner's programs find it. A virus scanner
/// has let go of a new file by then.
const HELD: Duration = Duration::from_secs(3);

/// A watch over a command's folders, until it is stopped.
#[derive(Debug)]
pub struct Watcher {
    /// Set when the watch is to end.
    end: Arc<OwnedHandle>,
    /// The command, once it runs.
    command: Arc<OnceLock<Group>>,
    thread: Option<JoinHandle<Vec<String>>>,
}

impl Watcher {
    /// Watches `folders` by `rules`, moving what they refuse below `quarantine`; `None` where nothing can be watched.
    pub fn start(rules: Rules, mut folders: Vec<PathBuf>, quarantine: PathBuf) -> Option<Self> {
        // What lies in another one is told with it.
        folders.sort();
        let mut tops: Vec<PathBuf> = Vec::new();
        for folder in folders {
            if !tops.last().is_some_and(|top| folder.starts_with(top)) {
                tops.push(folder);
            }
        }
        let end = Arc::new(event().ok()?);
        let command = Arc::default();
        let mut watch = Watch {
            command: Arc::clone(&command),
            blind: tops.len().saturating_sub(MOST_TOPS),
            why: None,
            dropped: false,
            ended: false,
            stuck: Vec::new(),
            refusals: Refusals::new(rules, quarantine),
        };
        let ends = Arc::clone(&end);
        let (follows, followed) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("glut-sandbox-watch".into())
            .spawn(move || {
                // Asked here: the system takes back what a thread has asked when that thread ends.
                let tops = watch.follow(tops);
                let _ = follows.send(());
                watch.run(tops, &ends)
            })
            .ok()?;
        // Before the command starts: nothing it makes comes before.
        followed.recv().ok()?;
        Some(Watcher {
            end,
            command,
            thread: Some(thread),
        })
    }

    /// Tells the watch which command it is over: it ends one that holds open what no command may make.
    pub fn over(&self, command: Group) {
        let _ = self.command.set(command);
    }

    /// Stops the watch once it has taken what is waiting, and returns its notes.
    pub fn stop(mut self) -> Vec<String> {
        self.stopped()
    }

    fn stopped(&mut self) -> Vec<String> {
        let Some(thread) = self.thread.take() else {
            return Vec::new();
        };
        // SAFETY: the event is this watch's own.
        unsafe { SetEvent(self.end.as_raw_handle()) };
        thread.join().unwrap_or_default()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.stopped();
    }
}

/// An event nobody has set yet, which stays set until it is taken back.
fn event() -> io::Result<OwnedHandle> {
    // SAFETY: no rights and no name: one only this process knows.
    owned(unsafe { CreateEventW(null(), 1, 0, null()) })
}

fn is_set(event: &OwnedHandle) -> bool {
    // SAFETY: takes no pointers, and the event is open.
    unsafe { WaitForSingleObject(event.as_raw_handle(), 0) == WAIT_OBJECT_0 }
}

/// A folder the system tells of, and the question it is asked for what was made there.
struct Top {
    path: PathBuf,
    folder: File,
    told: OwnedHandle,
    /// The question is open: the system has said neither yes nor no yet.
    open: bool,
    /// Where the system writes while the question is open; it keeps their addresses.
    question: Box<OVERLAPPED>,
    answers: Box<[u32]>,
}

// SAFETY: what the question points to belongs to it alone, and any thread may take its answer.
unsafe impl Send for Top {}

impl Top {
    fn follow(path: PathBuf) -> io::Result<Self> {
        let folder = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY)
            // The owner may still rename or delete it.
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
            .open(&path)?;
        let mut top = Top {
            path,
            folder,
            told: event()?,
            open: false,
            question: Box::default(),
            answers: vec![0; KEPT].into_boxed_slice(),
        };
        top.ask()?;
        Ok(top)
    }

    /// Asks for what is made from now on; the system keeps what is made between two questions.
    fn ask(&mut self) -> io::Result<()> {
        *self.question = OVERLAPPED {
            hEvent: self.told.as_raw_handle(),
            ..OVERLAPPED::default()
        };
        // SAFETY: the question and the room for its answer stay where they are until it is answered or taken back
        // (`Drop`).
        let asked = unsafe {
            ReadDirectoryChangesW(
                self.folder.as_raw_handle(),
                self.answers.as_mut_ptr().cast(),
                size_of_val(&*self.answers) as u32,
                1,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                std::ptr::null_mut(),
                &raw mut *self.question,
                None,
            )
        };
        if asked == 0 {
            return Err(io::Error::last_os_error());
        }
        self.open = true;
        Ok(())
    }

    /// Whether the open question is answered.
    fn is_answered(&self) -> bool {
        is_set(&self.told)
    }

    /// What was made since the last answer; `None` where it was more than the system kept.
    fn made(&mut self) -> io::Result<Option<Vec<PathBuf>>> {
        self.open = false;
        let mut len = 0;
        // SAFETY: the question is this folder's own, and answered.
        let answered = unsafe {
            GetOverlappedResult(
                self.folder.as_raw_handle(),
                &raw const *self.question,
                &raw mut len,
                0,
            )
        };
        if answered == 0 {
            return Err(io::Error::last_os_error());
        }
        // Rounded up: the last name may end in the middle of a number, and would lose its last letter.
        let units = (len as usize).div_ceil(size_of::<u32>());
        Ok((units > 0).then(|| {
            read(&self.answers[..units.min(self.answers.len())])
                .into_iter()
                .map(|below| self.path.join(below))
                .collect()
        }))
    }
}

impl Drop for Top {
    fn drop(&mut self) {
        // One the system refused (the folder is gone) is never answered: to wait for it would be for ever.
        if !self.open {
            return;
        }
        let mut len = 0;
        // SAFETY: the system writes into the answer until the question is taken back; waited for before it is freed.
        unsafe {
            CancelIoEx(self.folder.as_raw_handle(), &raw const *self.question);
            GetOverlappedResult(
                self.folder.as_raw_handle(),
                &raw const *self.question,
                &raw mut len,
                1,
            );
        }
    }
}

/// The names of what was made, from the system's answer: entries of three numbers — how far the next one lies, what
/// happened, how many bytes the name has — with the name behind them.
fn read(answer: &[u32]) -> Vec<OsString> {
    let mut made = Vec::new();
    let mut rest = answer;
    while let [next, happened, len, name @ ..] = rest {
        if [FILE_ACTION_ADDED, FILE_ACTION_RENAMED_NEW_NAME].contains(happened) {
            let units = name
                .iter()
                .flat_map(|two| [*two as u16, (*two >> 16) as u16]);
            let units: Vec<u16> = units.take(*len as usize / size_of::<u16>()).collect();
            made.push(OsString::from_wide(&units));
        }
        if *next == 0 {
            break;
        }
        rest = rest
            .get(*next as usize / size_of::<u32>()..)
            .unwrap_or_default();
    }
    made
}

/// The watch's own state, on its thread.
struct Watch {
    refusals: Refusals,
    /// What is refused and could not be moved yet, since when.
    stuck: Vec<(PathBuf, Instant)>,
    command: Arc<OnceLock<Group>>,
    /// Folders the watch could not follow: only the check after the command sees into them.
    blind: usize,
    /// The first of them, and what kept the watch from it.
    why: Option<String>,
    /// More was made at once than the system kept.
    dropped: bool,
    /// The command was ended for what it held open.
    ended: bool,
}

impl Watch {
    /// The first [`MOST_TOPS`] of `tops`, each asked for what is made there from now on.
    fn follow(&mut self, tops: Vec<PathBuf>) -> Vec<Top> {
        let mut followed = Vec::new();
        for top in tops.into_iter().take(MOST_TOPS) {
            match Top::follow(top.clone()) {
                Ok(top) => followed.push(top),
                Err(err) => self.lose(&top, &err),
            }
        }
        followed
    }

    /// Answers what is made in `tops` until `end` is set, then once more what is waiting.
    fn run(mut self, mut tops: Vec<Top>, end: &OwnedHandle) -> Vec<String> {
        loop {
            // The end first, which is told of before any folder: a program that goes on making files would put it off.
            let handles: Vec<HANDLE> = std::iter::once(end.as_raw_handle())
                .chain(tops.iter().map(|top| top.told.as_raw_handle()))
                .collect();
            let wait = match self.stuck.is_empty() {
                true => INFINITE,
                false => AGAIN.as_millis() as u32,
            };
            // SAFETY: as many handles as said, all open.
            let which =
                unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, wait) };
            match (which.wrapping_sub(WAIT_OBJECT_0)) as usize {
                _ if which == WAIT_TIMEOUT => {}
                at if (1..=tops.len()).contains(&at) => {
                    if let Err(err) = self.take(&mut tops[at - 1]) {
                        let lost = tops.remove(at - 1);
                        self.lose(&lost.path, &err);
                    }
                }
                _ => break,
            }
            self.try_again(false);
        }
        for top in &mut tops {
            // What is waiting, then what the system kept meanwhile.
            for _ in 0..2 {
                if top.is_answered()
                    && let Err(err) = self.take(top)
                {
                    self.lose(&top.path, &err);
                    break;
                }
            }
        }
        self.try_again(true);
        self.refusals.told(self.blind, self.why, self.dropped)
    }

    /// `folder` is followed no longer, for `err`.
    fn lose(&mut self, folder: &Path, err: &io::Error) {
        self.blind += 1;
        self.why
            .get_or_insert_with(|| format!("{}: {err}", folder.display()));
    }

    /// Answers what was made in `top`, and asks on.
    fn take(&mut self, top: &mut Top) -> io::Result<()> {
        let made = top.made()?;
        // Asked on first: what is made meanwhile is told then.
        top.ask()?;
        let Some(made) = made else {
            self.dropped = true;
            self.look_into(top.path.clone());
            return Ok(());
        };
        // Each folder's name as it stands on the disk: a command may have named it in other letters, or by its short
        // name.
        let mut real: HashMap<PathBuf, PathBuf> = HashMap::new();
        for path in made {
            let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
                continue;
            };
            let folder = real
                .entry(folder.to_path_buf())
                .or_insert_with(|| folder.real().unwrap_or_else(|_| folder.to_path_buf()));
            let path = folder.join(name);
            // Not a link: that would be followed.
            let named = match name.to_string_lossy().contains('~') && !path.is_symlink() {
                true => path
                    .real()
                    .ok()
                    .filter(|real| real.parent() == Some(folder))
                    .unwrap_or(path),
                false => path,
            };
            self.answer(&named);
        }
        Ok(())
    }

    /// What `path`, new, becomes: moved away if the rules refuse it, else looked into if it is a folder: one moved
    /// here whole is all the system tells of.
    fn answer(&mut self, path: &Path) {
        let Some(folder) = path.parent() else {
            return;
        };
        if matches!(self.refuse(path), Answer::Allowed)
            && !self.refusals.rules.is_git_dir(folder)
            && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
        {
            self.look_into(path.to_path_buf());
        }
    }

    /// Answers all that lies below the folder `top`.
    fn look_into(&mut self, top: PathBuf) {
        let mut pending = vec![top];
        for _ in 0..MOST_NEW_FOLDERS {
            let Some(dir) = pending.pop() else {
                return;
            };
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
                let answer = self.refuse(&entry.path());
                if is_folder && matches!(answer, Answer::Allowed | Answer::Known) {
                    pending.push(entry.path());
                }
            }
        }
    }

    /// What becomes of the new `path`; one that is refused and could not be moved is tried again.
    fn refuse(&mut self, path: &Path) -> Answer {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Answer::Allowed;
        };
        let answer = self.refusals.answer(folder, name);
        if matches!(answer, Answer::Stuck(_)) && !self.stuck.iter().any(|(stuck, _)| stuck == path)
        {
            self.stuck.push((path.to_path_buf(), Instant::now()));
        }
        answer
    }

    /// Tries once more to move what is refused and still there, and ends a command that holds it open; the `last` time
    /// says what stays.
    fn try_again(&mut self, last: bool) {
        for (path, since) in std::mem::take(&mut self.stuck) {
            let Answer::Stuck(err) = self.refusals.answer_at(&path) else {
                continue;
            };
            if last {
                self.refusals.tell_stuck(&path, &err);
                continue;
            }
            self.stuck.push((path, since));
        }
        let held = self.stuck.iter().find(|(_, since)| since.elapsed() > HELD);
        if let (Some((path, _)), Some(command)) = (held, self.command.get())
            && !std::mem::replace(&mut self.ended, true)
        {
            self.refusals.tell_ended(path);
            command.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_may_not_be_goes_as_soon_as_it_is_there() {
        let top = std::env::temp_dir().join(format!("glut-watch-{}", std::process::id()));
        crate::own::goes_with_the_test(&top);
        let _ = std::fs::remove_dir_all(&top);
        let (root, away) = (top.join("project"), top.join("away"));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::create_dir_all(top.join("outside/deep/.git")).unwrap();
        crate::own::make_dir_all(&away).unwrap();
        let (top, root) = (top.real().unwrap(), root.real().unwrap());
        let found = super::super::super::scan::search(&root, &[], &[]);
        let rules = Rules::new(&root, &[], &[], &found);
        let tops = vec![root.clone(), root.join("sub")];
        // It goes on when the thread that started it has ended.
        let starts = std::thread::spawn(move || Watcher::start(rules, tops, away));
        let watcher = starts.join().unwrap().unwrap();
        let gone = |path: &Path| {
            for _ in 0..200 {
                if std::fs::symlink_metadata(path).is_err() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        // In other letters than the folder's own, deep in a new folder, and brought along by one moved here whole.
        std::fs::create_dir(root.join("SUB").join(".Git")).unwrap();
        assert!(gone(&root.join("sub/.git")));
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/.envrc"), "x").unwrap();
        assert!(gone(&root.join("a/b/.envrc")));
        std::fs::rename(top.join("outside"), root.join("inside")).unwrap();
        assert!(gone(&root.join("inside/deep/.git")));
        // One held open is moved once it is let go.
        let open = OpenOptions::new()
            .write(true)
            .create(true)
            .share_mode(FILE_SHARE_READ)
            .open(root.join("a/.envrc"))
            .unwrap();
        std::thread::sleep(Duration::from_millis(200));
        drop(open);
        assert!(gone(&root.join("a/.envrc")));
        std::fs::write(root.join("a/kept.txt"), "x").unwrap();
        let notes = watcher.stop();
        assert_eq!(notes.len(), 4, "{notes:?}");
        assert!(root.join("a/kept.txt").is_file());
        std::fs::remove_dir_all(top).unwrap();
    }

    /// Neither a folder that goes nor a program that never stops making files keeps the watch from its end.
    #[test]
    fn the_watch_ends_when_it_is_told_to() {
        let top = std::env::temp_dir().join(format!("glut-watch-end-{}", std::process::id()));
        crate::own::goes_with_the_test(&top);
        let _ = std::fs::remove_dir_all(&top);
        let [away, gone, busy] = ["away", "gone", "busy"].map(|name| top.join(name));
        crate::own::make_dir_all(&away).unwrap();
        for folder in [&gone, &busy] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let watch = |root: &Path| {
            let root = root.real().unwrap();
            let found = super::super::super::scan::search(&root, &[], &[]);
            let rules = Rules::new(&root, &[], &[], &found);
            Watcher::start(rules, vec![root], away.clone()).unwrap()
        };
        let (send, ended) = std::sync::mpsc::channel();
        let ends = |watcher: Watcher| {
            let send = send.clone();
            std::thread::spawn(move || send.send(watcher.stop()));
            ended.recv_timeout(Duration::from_secs(20))
        };
        let watcher = watch(&gone);
        std::fs::remove_dir_all(&gone).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        ends(watcher).expect("the folder is gone");

        let watcher = watch(&busy);
        let making = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (on, folder) = (Arc::clone(&making), busy.clone());
        let maker = std::thread::spawn(move || {
            for number in 0.. {
                if !on.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                std::fs::write(folder.join(format!("{number}.txt")), "").unwrap();
            }
        });
        std::thread::sleep(Duration::from_millis(100));
        let stopped = ends(watcher);
        making.store(false, std::sync::atomic::Ordering::Relaxed);
        maker.join().unwrap();
        stopped.expect("files are made all the time");
        std::fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn the_systems_answer_is_read_entry_by_entry() {
        let entry = |happened: u32, name: &str, last: bool| {
            let units: Vec<u16> = name.encode_utf16().collect();
            let mut out = vec![0, happened, units.len() as u32 * 2];
            out.extend(units.chunks(2).map(|two| {
                u32::from(two[0]) | u32::from(two.get(1).copied().unwrap_or_default()) << 16
            }));
            out[0] = if last { 0 } else { out.len() as u32 * 4 };
            out
        };
        let answer = [
            entry(FILE_ACTION_ADDED, r"a\ä.txt", false),
            entry(2, "removed", false),
            entry(FILE_ACTION_RENAMED_NEW_NAME, "even", true),
        ]
        .concat();
        assert_eq!(read(&answer), [r"a\ä.txt", "even"]);
        assert!(read(&[]).is_empty() && read(&[0, 1]).is_empty());
    }
}
