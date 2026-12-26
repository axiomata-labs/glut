//! Junctions: on Windows anybody may put one in a folder's place, a model's command too, and whatever goes on through
//! it is where it leads. Git knows symbolic links alone and takes a junction for a folder of the project: it would
//! record what lies behind it, write there and delete there (security audit 2026-12-26). So wherever Glut's own git
//! works over a folder a command writes, they are looked for first. Elsewhere there are none, and nothing is looked
//! for.

use std::collections::BTreeSet;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// The junctions below `folder`, by their paths from there with `/` between the parts. None is entered, nor a folder
/// called as one of `passed`.
///
/// # Errors
///
/// More than `most` things to look through, or a junction whose name is no text.
pub fn below(folder: &Path, passed: &[&str], most: usize) -> Result<Vec<String>, String> {
    if !cfg!(windows) {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    let mut seen = 0_usize;
    let mut left = vec![(folder.to_path_buf(), String::new())];
    while let Some((dir, at)) = left.pop() {
        // One that lets nobody look lets git look no more.
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > most {
                return Err(format!(
                    "{} holds too much to look through",
                    folder.display()
                ));
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if !kind.is_dir() && !kind.is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let path = format!("{at}{}", name.to_string_lossy());
            if kind.is_dir() {
                if !passed
                    .iter()
                    .any(|passed| name.eq_ignore_ascii_case(passed))
                {
                    left.push((entry.path(), format!("{path}/")));
                }
            } else if is_one(&entry.path()) {
                if name.to_str().is_none() {
                    return Err(format!("{path} leads elsewhere, and its name is no text"));
                }
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// The junctions that `paths`, each from `folder` as git writes them, lead through or name: the first on each way.
pub fn on_the_way<'a>(folder: &Path, paths: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    if !cfg!(windows) {
        return found;
    }
    // Most files share their folders.
    let mut plain: BTreeSet<&str> = BTreeSet::new();
    for path in paths {
        let path = path.trim_end_matches('/');
        let ends = path
            .match_indices('/')
            .map(|(at, _)| at)
            .chain([path.len()]);
        for end in ends {
            let part = &path[..end];
            if plain.contains(part) {
                continue;
            }
            if found.contains(part) {
                break;
            }
            if is_one(&folder.join(part)) {
                found.insert(part.to_owned());
                break;
            }
            plain.insert(part);
        }
    }
    found
}

/// The call of git [`kept_out`] asks.
pub const IGNORED: [&str; 4] = ["check-ignore", "--no-index", "-z", "--stdin"];

/// `ways` as pathspecs that keep a `git add` given a folder (`-- .`) from them: no `.gitignore` says otherwise of one, as
/// it does of a line in an exclude list. Those that `git` ignores — told [`IGNORED`] over the same folder and with the
/// same settings — are not among them: it leaves them out by itself, and fails where one is named.
///
/// # Errors
///
/// Git does not say within `limit` (a command writes the lists it reads), or there are more than a command line holds:
/// without them git would go through them all.
pub fn kept_out(ways: &[String], git: Command, limit: Duration) -> Result<Vec<String>, String> {
    if ways.is_empty() {
        return Ok(Vec::new());
    }
    let ignored = answer(git, ways.join("\0") + "\0", limit)
        .map_err(|err| format!("git check-ignore failed: {err}"))?;
    let ignored: BTreeSet<&str> = ignored.split('\0').collect();
    specs(ways.iter().filter(|way| !ignored.contains(way.as_str())))
}

/// `ways` as pathspecs that leave them out.
///
/// # Errors
///
/// More than a command line holds.
pub fn specs<'a>(ways: impl IntoIterator<Item = &'a String>) -> Result<Vec<String>, String> {
    let specs = ways
        .into_iter()
        .map(|way| format!(":(top,exclude,literal){way}"));
    on_a_line(specs.collect())
}

/// What `git`, asked for [`IGNORED`], answers to `asked`.
fn answer(mut git: Command, asked: String, limit: Duration) -> std::io::Result<String> {
    let mut child = git
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // Both beside it: git answers while it reads.
    if let Some(mut input) = child.stdin.take() {
        std::thread::spawn(move || input.write_all(asked.as_bytes()));
    }
    let (sent, got) = std::sync::mpsc::channel();
    if let Some(mut output) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut said = Vec::new();
            let read = output.read_to_end(&mut said);
            let _ = sent.send(read.map(|_| said));
        });
    }
    let Ok(said) = got.recv_timeout(limit) else {
        child.kill()?;
        child.wait()?;
        return Err(std::io::ErrorKind::TimedOut.into());
    };
    // It ends with 1 where it ignores none.
    match child.wait()?.code() {
        Some(0 | 1) => Ok(String::from_utf8_lossy(&said?).into_owned()),
        code => Err(std::io::Error::other(format!("it ended with {code:?}"))),
    }
}

/// `words`, where a command line holds them with what else a call of git is told.
///
/// # Errors
///
/// There are too many.
pub fn on_a_line(words: Vec<String>) -> Result<Vec<String>, String> {
    // Windows takes 32,767 characters; each word may stand in quotes.
    const MOST: usize = 24_000;
    let long: usize = words.iter().map(|word| word.len() + 3).sum();
    if long > MOST {
        return Err("the folder holds more junctions than git can be told of".into());
    }
    Ok(words)
}

/// Whether one of `ways` ([`on_the_way`], [`below`]) is `path` or on the way to it.
pub fn leads<'a>(ways: impl IntoIterator<Item = &'a String>, path: &str) -> bool {
    ways.into_iter().any(|way| {
        let rest = path.strip_prefix(way.as_str());
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// Takes the junctions `ways` of `folder` away; what they lead to stays as it is.
///
/// # Errors
///
/// The first that stays, and why: whoever goes on works where it leads.
pub fn remove<'a>(folder: &Path, ways: impl IntoIterator<Item = &'a String>) -> Result<(), String> {
    for way in ways {
        let path = folder.join(way);
        // The junction alone: the system removes no folder this way that holds anything.
        std::fs::remove_dir(&path)
            .map_err(|err| format!("{} leads elsewhere and stays: {err}", path.display()))?;
    }
    Ok(())
}

/// Whether a junction lies at `path`, or anything else that leads elsewhere and that git takes for a folder.
#[cfg(windows)]
fn is_one(path: &Path) -> bool {
    use std::os::windows::fs::{FileTypeExt as _, OpenOptionsExt as _};
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FileAttributeTagInfo, GetFileInformationByHandleEx,
    };
    /// What a symbolic link says of itself; git knows those.
    const SYMBOLIC_LINK: u32 = 0xA000_000C;

    let leads = std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink_dir());
    if !leads {
        return false;
    }
    let opened = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path);
    let Ok(file) = opened else {
        // Not known: taken for the one git does not know.
        return true;
    };
    let mut said = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: the handle is open, and `said` is the structure this class fills, of the size named.
    let told = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut said).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    told == 0 || said.ReparseTag != SYMBOLIC_LINK
}

#[cfg(not(windows))]
fn is_one(_path: &Path) -> bool {
    false
}

/// Puts a junction to `to` at `at`.
#[cfg(all(windows, any(test, feature = "testing")))]
pub fn make(at: &Path, to: &Path) {
    // `cmd` takes a `/` for the beginning of a switch.
    let [at, to] = [at, to].map(|path| path.to_string_lossy().replace('/', "\\"));
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J", &at, &to])
        .output()
        .expect("cmd");
    assert!(made.status.success(), "{made:?}");
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn junctions_are_found_and_taken_away_alone() {
        let top = std::env::temp_dir().join(format!("glut-junctions-{}", std::process::id()));
        let (work, outside) = (top.join("work"), top.join("outside"));
        for dir in [
            work.join("src/deep"),
            work.join("node_modules"),
            outside.join("in"),
        ] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(outside.join("in/kept.txt"), "kept").unwrap();
        for at in ["way", "src/deep/way", "node_modules/way"] {
            make(&work.join(at), &outside);
        }
        assert_eq!(
            below(&work, &["node_modules"], 100).unwrap(),
            ["src/deep/way", "way"]
        );
        assert_eq!(below(&work, &[], 100).unwrap().len(), 3);
        assert!(below(&work, &[], 2).is_err());
        let paths = [
            "way/in/kept.txt",
            "src/deep/way/",
            "src/deep/other",
            "wayward",
            "node_modules/a",
        ];
        let ways = on_the_way(&work, paths);
        assert_eq!(ways.iter().collect::<Vec<_>>(), ["src/deep/way", "way"]);
        let led: Vec<bool> = paths
            .iter()
            .map(|path| leads(&ways, path.trim_end_matches('/')))
            .collect();
        assert_eq!(led, [true, true, false, false, false]);
        remove(&work, &ways).unwrap();
        assert!(!work.join("way").exists() && outside.join("in/kept.txt").exists());
        // A folder stays.
        std::fs::write(work.join("src/deep/file"), "").unwrap();
        assert!(remove(&work, [&"src".to_owned()]).is_err());
        std::fs::remove_dir_all(top).unwrap();
        assert!(!outside.exists());
    }
}
