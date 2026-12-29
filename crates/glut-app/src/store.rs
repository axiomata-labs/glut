//! Sessions kept to open again (T25): every session is `~/.glut/sessions/<id>.json` — the folder it worked in, a
//! title, when, what it cost, and its conversation — written after every turn, readable by the owner alone (a
//! conversation can hold anything the session read). `glut -c` goes on with the folder's newest, `glut -r` and
//! `/resume` pick one.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use glut::Message;
use serde::{Deserialize, Serialize};

use crate::budget::{Budget, Spent};
use crate::held::{By, Held};
use crate::marks::Marks;
use crate::projects;

/// The folder of the sessions, below `~/.glut`.
const DIR: &str = "sessions";
/// The folder of the sessions' long results (T54), below `~/.glut`: one folder per session, by its id.
const RESULTS_DIR: &str = "results";
/// The most sessions a list shows.
const LISTED: usize = 50;
/// A session file larger than this is not read. Measured (TUI9f): 10,000 steps whose every tenth result is as long
/// as the conversation keeps one write 70 MB — a session Glut saved must open again.
const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// How long a title is.
const TITLE_CHARS: usize = 72;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub cwd: PathBuf,
    pub title: String,
    /// The project it belongs to (glut-gui S1): set as it is first kept and never asked again, so it stays when the
    /// folder goes — or given by whoever starts it in a copy (a helper's). Before the conversation, so a file's head
    /// holds it, and the branch where it worked in a worktree, which is as of its last save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub cost: Option<f64>,
    /// The session's budget (`/budget`), kept with it and back after `/resume`; `/clear` starts without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<crate::budget::Budget>,
    /// Budgeted tokens the session used from its start, for a token budget continued after `/resume`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_tokens: Option<u64>,
    pub conversation: Vec<Message>,
    /// Where each of the owner's messages began, for rewinding to before it (T11, TUI4a).
    #[serde(default)]
    pub marks: Vec<Mark>,
    /// The session this one was forked from (T14, TUI4b): the sessions are a tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The task list as the last turn left it (T81): a session opened again goes on with it, as a next turn does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub todos: Vec<glut::planning::TodoItem>,
    /// The subagents beside its turns whose end its model was not told yet (#135): opened again, it is.
    #[serde(default, skip_serializing_if = "is_nothing")]
    pub beside: glut::background::Kept,
    /// The name the owner gave its window among the Glut windows of the machine (T83, `/name`): it comes back with
    /// the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// A branch a rewind cut off (G1): the snapshot run that kept the folder as the branch left it. Opening the
    /// branch asks once whether its files come back; answered, it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_files: Option<String>,
    /// The goal it works towards (`/goal`): opened again, it stands still until the owner lets it go on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<crate::goal::Kept>,
    /// The documents the owner gave it from outside its folders: opened again, it reads them still.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<glut::documents::Given>,
}

fn is_nothing(kept: &glut::background::Kept) -> bool {
    *kept == glut::background::Kept::default()
}

/// Where and when a kept session worked, without what it said (T44).
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    /// The session's id and title (T64b: an editor lists them).
    pub id: Option<String>,
    pub title: Option<String>,
    pub cwd: PathBuf,
    /// The project it was kept with, and the branch of its worktree.
    pub project: Option<PathBuf>,
    pub branch: Option<String>,
    pub updated: DateTime<Utc>,
    pub cost: Option<f64>,
    /// The provider and model it ended on: an editor's list of models used lately (T64b).
    pub provider: Option<String>,
    pub model: Option<String>,
}

/// One of the owner's messages that started a turn: how long the conversation was before it, its first line, and the
/// run it started — whose first snapshot is the folder as it was before the message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    /// `None` once a compaction rewrote the conversation before it.
    #[serde(default)]
    pub at: Option<usize>,
    pub prompt: String,
    #[serde(default)]
    pub run: Option<String>,
}

impl Session {
    /// A new session in `cwd`.
    pub fn new(cwd: &Path, provider: &str, model: &str) -> Self {
        /// Sessions made by this process so far: two in one millisecond (a fork right after its parent) still get
        /// ids of their own.
        static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let now = Utc::now();
        let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let again = if made == 0 {
            String::new()
        } else {
            format!("-{made}")
        };
        Session {
            id: format!(
                "{}-{}{again}",
                now.format("%Y%m%d-%H%M%S%3f"),
                std::process::id()
            ),
            cwd: cwd.to_path_buf(),
            title: String::new(),
            project: None,
            branch: None,
            created: now,
            updated: now,
            provider: provider.to_owned(),
            model: model.to_owned(),
            cost: None,
            budget: None,
            used_tokens: None,
            conversation: Vec::new(),
            marks: Vec::new(),
            parent: None,
            todos: Vec::new(),
            beside: glut::background::Kept::default(),
            window: None,
            branch_files: None,
            goal: None,
            documents: Vec::new(),
        }
    }

    /// What the session spent so far, as its budget counts it.
    pub fn spent(&self) -> Spent {
        Spent {
            usd: self.cost,
            tokens: self.used_tokens.unwrap_or(0),
        }
    }

    /// Works towards `goal` from now on, or towards none: a session with no name yet has the goal's.
    pub fn pursues(&mut self, goal: Option<crate::goal::Kept>) {
        if let Some(goal) = &goal
            && self.title.is_empty()
        {
            self.title = title_of(&goal.aim.text);
        }
        self.goal = goal;
    }

    /// Counts `usage` to what the session spent: its tokens, and its money where the model's prices are known.
    pub fn spend(&mut self, usage: &glut::Usage, prices: Option<glut::Prices>) {
        let tokens = self.used_tokens.get_or_insert(0);
        *tokens = tokens.saturating_add(usage.budgeted_tokens());
        if let Some(prices) = prices {
            *self.cost.get_or_insert(0.0) += prices.cost_usd(usage);
        }
    }

    /// What is left of its budget: the budget of a session it starts or goes on in, which costs from nothing.
    pub fn budget_left(&self) -> Option<Budget> {
        self.budget.map(|limit| limit.left(self.spent()))
    }

    /// Its budget, once what it spent reached it: nothing more is paid in it. `priced`: its model's prices are known,
    /// so money counts.
    pub fn budget_over(&self, priced: bool) -> Option<Budget> {
        self.budget
            .filter(|limit| crate::budget::reached(*limit, self.spent(), priced))
    }

    /// A copy to go on with where another Glut has this one open, in what is left of its budget.
    pub fn copy_in_budget(&self) -> Self {
        let mut copy = self.copy();
        copy.budget = self.budget_left();
        copy
    }

    /// A session of its own that goes on from this one, its fork (T14); what this one cost stays its own.
    pub fn copy(&self) -> Self {
        let mut copy = Self::new(&self.cwd, &self.provider, &self.model);
        copy.parent = Some(self.id.clone());
        copy.project.clone_from(&self.project);
        copy.title.clone_from(&self.title);
        copy.conversation.clone_from(&self.conversation);
        copy.marks.clone_from(&self.marks);
        copy.todos.clone_from(&self.todos);
        copy.beside.clone_from(&self.beside);
        copy.documents.clone_from(&self.documents);
        copy
    }

    pub fn dir(home: &Path) -> PathBuf {
        home.join(glut::providers::DIR).join(DIR)
    }

    /// Keeps the session; a session without a message yet is not worth a file — unless it had one and was rewound
    /// to its start.
    ///
    /// # Errors
    ///
    /// A message when it cannot be written.
    pub fn save(&mut self, home: &Path) -> Result<(), String> {
        let dir = Self::dir(home);
        let path = dir.join(format!("{}.json", self.id));
        if self.conversation.is_empty() && !path.exists() {
            return Ok(());
        }
        self.updated = Utc::now();
        if self.cwd.is_dir() {
            let found = projects::of(&self.cwd, home);
            self.branch = found.branch;
            self.project.get_or_insert(found.project);
        }
        let text = serde_json::to_string(self).map_err(|err| err.to_string())?;
        glut::providers::make_private_dir(&dir)
            .and_then(|()| glut::providers::write_replacing(&dir, &path, text.as_bytes(), 0o600))
            .map_err(|err| format!("{}: {err}", path.display()))
    }

    /// The session `id`.
    ///
    /// # Errors
    ///
    /// A message when there is no such session or it cannot be read.
    pub fn load(home: &Path, id: &str) -> Result<Self, String> {
        if !is_id(id) {
            return Err(format!("no session {id}"));
        }
        let mut session = read(&Self::dir(home).join(format!("{id}.json")))?;
        Marks::load(home).name(&mut session);
        Ok(session)
    }

    /// The sessions of folder `cwd`, newest first. Which ones they are is told by the files' heads: of the others, and
    /// of what the list has no room for, no conversation is read.
    pub fn list(home: &Path, cwd: &Path) -> Vec<Session> {
        let mut found: Vec<(DateTime<Utc>, PathBuf)> = Self::files(home)
            .filter_map(|path| {
                // A head that does not say it (a file of an older Glut): the whole file does.
                let (folder, updated) = match head_at(&path) {
                    Some(head) => (head.cwd, head.updated),
                    None => read(&path)
                        .map(|session| (session.cwd, session.updated))
                        .ok()?,
                };
                (folder == cwd).then_some((updated, path))
            })
            .collect();
        found.sort_by_key(|(updated, _)| std::cmp::Reverse(*updated));
        let marks = Marks::load(home);
        found
            .into_iter()
            .filter_map(|(_, path)| read(&path).ok())
            .take(LISTED)
            .map(|mut session| {
                marks.name(&mut session);
                session
            })
            .collect()
    }

    /// The files of every kept session. A plain file only: a FIFO would hold whoever reads them up on its opening (the
    /// welcome draws from them).
    fn files(home: &Path) -> impl Iterator<Item = PathBuf> + use<> {
        std::fs::read_dir(Self::dir(home))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.path())
    }

    /// Where and when every kept session worked (T44, the projects), read from each file's head alone: a session is
    /// written with its folder and its last save before its conversation, which can be megabytes.
    pub fn heads(home: &Path) -> Vec<Head> {
        let marks = Marks::load(home);
        Self::files(home)
            .filter_map(|path| {
                let mut head = head_at(&path)?;
                if let Some(name) = head.id.as_deref().and_then(|id| marks.name_of(id)) {
                    head.title = Some(name.to_owned());
                }
                Some(head)
            })
            .collect()
    }

    /// Every kept session, of every folder.
    pub fn all(home: &Path) -> Vec<Session> {
        let mut all = Vec::new();
        Self::each(home, |session| all.push(session));
        all
    }

    /// Every kept session, of every folder, handed over one at a time: a reader that keeps only part of each (the
    /// search, T55) holds one whole session at once, never all of them.
    pub fn each(home: &Path, mut take: impl FnMut(Session)) {
        let marks = Marks::load(home);
        Self::files(home)
            .filter_map(|path| read(&path).ok())
            .for_each(|mut session| {
                marks.name(&mut session);
                take(session);
            });
    }

    /// The images this session's conversation holds.
    pub fn images(&self) -> impl Iterator<Item = &glut::images::Image> {
        self.conversation.iter().flat_map(|message| &message.images)
    }

    /// The files Glut keeps for this session alone or with others: its images, and the documents it was given.
    pub fn kept_files(&self) -> impl Iterator<Item = &PathBuf> {
        let documents = self.documents.iter().map(|given| &given.path);
        self.images().map(|image| &image.path).chain(documents)
    }

    /// Deletes the kept session `id` (T45, `/resume`'s ⌫), and of its images and documents those `keep` does not name —
    /// the ones no other session, nor the screen, still holds. Returns how many images went.
    ///
    /// # Errors
    ///
    /// A message when there is no such session, its file cannot be removed, or it is open — in this program too: its
    /// next save would bring the file back.
    pub fn delete(home: &Path, id: &str, keep: &[PathBuf]) -> Result<usize, String> {
        // Held while it goes, so nobody opens it meanwhile; who holds it for that moment does not matter.
        let _held = Held::take(home, id, By::Terminal).map_err(|_| tr!(session_open_elsewhere))?;
        let session = Self::load(home, id)?;
        let path = Self::dir(home).join(format!("{id}.json"));
        std::fs::remove_file(&path).map_err(|err| format!("{}: {err}", path.display()))?;
        // Its name and its pin are of no more use; best effort, an unused one does nothing.
        let _ = Marks::forget(home, &[id]);
        // Its long results' whole texts go with it (T54); best effort, a folder left is only space.
        let _ = std::fs::remove_dir_all(results_dir(home, id));
        // A session that cannot be read may hold any image: then none goes.
        let files = std::fs::read_dir(Self::dir(home))
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
                    .count()
            })
            .unwrap_or(0);
        let others: Vec<Session> = Self::all(home);
        if others.len() != files {
            return Ok(0);
        }
        let held: Vec<PathBuf> = others
            .iter()
            .flat_map(Session::kept_files)
            .chain(keep)
            .cloned()
            .collect();
        let (images, documents) = (glut::images::dir(home), glut::documents::dir(home));
        let mut gone = 0;
        let mut seen = Vec::new();
        for file in session.kept_files() {
            if held.contains(file) || seen.contains(&file) {
                continue;
            }
            seen.push(file);
            // Only a file Glut keeps goes: one of its own names, in its own folder.
            let is_image =
                file.parent() == Some(images.as_path()) && glut::images::kept_media(file).is_some();
            let is_document =
                file.parent() == Some(documents.as_path()) && glut::documents::is_copy(file);
            if (is_image || is_document) && std::fs::remove_file(file).is_ok() && is_image {
                gone += 1;
            }
        }
        Ok(gone)
    }

    /// `sessions` as a tree: each session followed by its forks, indented by how deep they are; roots (and forks
    /// whose parent is not among them) newest first.
    pub fn as_tree(sessions: Vec<Session>) -> Vec<(usize, Session)> {
        let ids: Vec<String> = sessions.iter().map(|session| session.id.clone()).collect();
        let (roots, mut forks): (Vec<Session>, Vec<Session>) =
            sessions.into_iter().partition(|session| {
                session
                    .parent
                    .as_ref()
                    .is_none_or(|parent| !ids.contains(parent))
            });
        let mut out = Vec::new();
        fn walk(
            session: Session,
            depth: usize,
            forks: &mut Vec<Session>,
            out: &mut Vec<(usize, Session)>,
        ) {
            let id = session.id.clone();
            out.push((depth, session));
            let (children, rest): (Vec<Session>, Vec<Session>) = std::mem::take(forks)
                .into_iter()
                .partition(|fork| fork.parent.as_deref() == Some(id.as_str()));
            *forks = rest;
            for child in children {
                walk(child, depth + 1, forks, out);
            }
        }
        for root in roots {
            walk(root, 0, &mut forks, &mut out);
        }
        // A parent chain that runs in a circle (a file edited by hand) has no root: its sessions stand as roots.
        for left in std::mem::take(&mut forks) {
            out.push((0, left));
        }
        out
    }
}

/// How much of a session file holds its head: its id, folder, title and times come first, as [`Session`] lists them.
const HEAD_BYTES: u64 = 8 * 1024;

/// The head of the session file at `path`, where its first bytes hold one.
fn head_at(path: &Path) -> Option<Head> {
    let file = glut::providers::open_no_follow(path).ok()?;
    let mut bytes = Vec::new();
    file.take(HEAD_BYTES).read_to_end(&mut bytes).ok()?;
    head_of(&String::from_utf8_lossy(&bytes))
}

/// The folder and the last save the start of a session file names; `None` where it names them not.
fn head_of(text: &str) -> Option<Head> {
    // What was said may hold objects with keys of the same names (a provider's own blocks).
    let text = text
        .split_once("\"conversation\":")
        .map_or(text, |(head, _)| head);
    // A key is found only as a key: inside a string (a title) its quotes are escaped.
    let field = |name: &str| -> Option<String> {
        let key = format!("\"{name}\":");
        let at = text.find(&key)? + key.len();
        serde_json::Deserializer::from_str(&text[at..])
            .into_iter::<String>()
            .next()?
            .ok()
    };
    let cost = text.split_once("\"cost\":").and_then(|(_, rest)| {
        let end = rest.find([',', '}']).unwrap_or(rest.len());
        rest[..end].trim().parse().ok()
    });
    Some(Head {
        id: field("id"),
        title: field("title"),
        cwd: PathBuf::from(field("cwd")?),
        project: field("project").map(PathBuf::from),
        branch: field("branch"),
        cost,
        updated: field("updated")?.parse().ok()?,
        provider: field("provider"),
        model: field("model"),
    })
}

/// Whether `id` can be a session's: a file's name, and no way out of a folder.
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn read(path: &Path) -> Result<Session, String> {
    let file = glut::providers::open_no_follow(path).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => "no such session".to_owned(),
        _ => format!("{}: {err}", path.display()),
    })?;
    let mut text = String::new();
    file.take(MAX_BYTES)
        .read_to_string(&mut text)
        .map_err(|err| format!("{}: {err}", path.display()))?;
    let session: Session =
        serde_json::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
    // The id names the file a later save writes: one that could step out of the folder is refused.
    if !is_id(&session.id) {
        return Err(format!("{}: no session id", path.display()));
    }
    Ok(session)
}

/// A title from the first message: its first line, cut short.
pub fn title_of(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim();
    if line.chars().count() <= TITLE_CHARS {
        return line.to_owned();
    }
    let mut short: String = line.chars().take(TITLE_CHARS - 1).collect();
    short.push('…');
    short
}

/// Where session `id` keeps the whole texts of its long results (T54): what `read_full_result` reads in a later turn
/// and `/export full` writes out.
pub fn results_dir(home: &Path, id: &str) -> PathBuf {
    // An id read from inside a file need not be its name: only one that can be a name picks a folder.
    let id = if is_id(id) { id } else { "unnamed" };
    home.join(glut::providers::DIR).join(RESULTS_DIR).join(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deleted_session_takes_the_images_no_one_else_holds() {
        let home = std::env::temp_dir().join(format!("glut-store-delete-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let png: [u8; 70] = [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1,
            8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207,
            0, 4, 255, 1, 7, 0, 1, 255, 226, 35, 158, 89, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
            130,
        ];
        let shared = glut::images::keep(&home, &png, 1).unwrap();
        let mut other = png;
        other[17] = 3; // three pixels wide: another picture
        let own = glut::images::keep(&home, &other, 2);
        let with = |images: Vec<glut::images::Image>| {
            let mut session = Session::new(Path::new("/w"), "p", "m");
            let mut message = glut::Message::user("look");
            message.images = images;
            session.conversation = vec![message];
            session.save(&home).unwrap();
            session
        };
        let mut images = vec![shared.clone()];
        if let Ok(own) = &own {
            images.push(own.clone());
        }
        let gone = with(images);
        let _keeps = with(vec![shared.clone()]);
        let deleted = Session::delete(&home, &gone.id, &[]).unwrap();
        assert!(Session::load(&home, &gone.id).is_err());
        assert!(shared.path.is_file(), "another session holds it");
        if let Ok(own) = own {
            assert_eq!(deleted, 1);
            assert!(!own.path.exists());
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_kept_session_carries_its_budget_and_an_older_file_without_one_still_loads() {
        let home = home();
        // A session saved before `/budget` existed has neither `budget` nor `usedTokens` in its file.
        let mut session = Session::new(Path::new("/w"), "p", "m");
        session.conversation = vec![glut::Message::user("hello")];
        let mut old = serde_json::to_value(&session).unwrap();
        assert!(old.get("budget").is_none() && old.get("usedTokens").is_none());
        old.as_object_mut().unwrap().remove("budget");
        old.as_object_mut().unwrap().remove("usedTokens");
        let dir = Session::dir(&home);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{}.json", session.id)),
            serde_json::to_string(&old).unwrap(),
        )
        .unwrap();
        let loaded = Session::load(&home, &session.id).unwrap();
        assert_eq!(loaded.budget, None);
        assert_eq!(loaded.used_tokens, None);

        // A session with a limit keeps it, and its used tokens, as `/resume` reads them again.
        session.budget = Some(crate::budget::Budget::Usd(2.5));
        session.used_tokens = Some(120_000);
        session.save(&home).unwrap();
        let kept = Session::load(&home, &session.id).unwrap();
        assert_eq!(kept.budget, Some(crate::budget::Budget::Usd(2.5)));
        assert_eq!(kept.used_tokens, Some(120_000));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn what_a_session_spends_counts_against_its_budget_and_the_rest_is_what_is_left() {
        use crate::budget::Budget;
        let mut session = Session::new(Path::new("/w"), "p", "m");
        let usage = glut::Usage {
            input_tokens: 1_000_000,
            cached_input_tokens: 400_000,
            output_tokens: 100_000,
        };
        session.spend(&usage, None);
        assert_eq!(
            (session.spent().usd, session.spent().tokens),
            (None, 700_000),
            "a plan's use: tokens alone, cache reads left out"
        );
        let prices = glut::Prices {
            input_per_m: 1.0,
            output_per_m: 2.0,
            cached_input_per_m: Some(0.0),
        };
        session.spend(&usage, Some(prices));
        assert_eq!(session.spent().tokens, 1_400_000);
        let Budget::Usd(left) = Budget::Usd(2.0).left(session.spent()) else {
            panic!("money stays money");
        };
        assert!((left - 1.2).abs() < 1e-9, "{left}");
        assert_eq!(
            Budget::Tokens(2_000_000).left(session.spent()),
            Budget::Tokens(600_000)
        );
        // Never less than nothing: such a limit is reached before the first call.
        let none = Budget::Tokens(5).left(session.spent());
        assert_eq!(none, Budget::Tokens(0));
        assert!(crate::budget::reached(
            none,
            crate::budget::Spent::default(),
            false
        ));
    }

    #[test]
    fn forks_hang_under_their_session_and_an_orphan_is_a_root() {
        let session = |id: &str, parent: Option<&str>| {
            let mut session = Session::new(Path::new("/w"), "p", "m");
            session.id = id.into();
            session.parent = parent.map(str::to_owned);
            session
        };
        let tree = Session::as_tree(vec![
            session("b", None),
            session("a1", Some("a")),
            session("a", None),
            session("a1x", Some("a1")),
            session("gone", Some("deleted")),
        ]);
        let shown: Vec<(usize, &str)> = tree
            .iter()
            .map(|(depth, s)| (*depth, s.id.as_str()))
            .collect();
        assert_eq!(
            shown,
            [(0, "b"), (0, "a"), (1, "a1"), (2, "a1x"), (0, "gone")]
        );
        let circle = Session::as_tree(vec![
            session("x", Some("y")),
            session("y", Some("x")),
            session("z", Some("z")),
        ]);
        assert_eq!(circle.len(), 3, "a circle loses no session");
    }

    fn home() -> PathBuf {
        let home = std::env::temp_dir().join(format!(
            "glut-sessions-{}-{}",
            std::process::id(),
            glut::own::never_twice()
        ));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    #[test]
    fn a_session_is_kept_listed_by_its_folder_and_read_back_owner_only() {
        let home = home();
        let mut empty = Session::new(Path::new("/w"), "openrouter", "m");
        empty.save(&home).unwrap();
        assert!(
            Session::list(&home, Path::new("/w")).is_empty(),
            "nothing said yet: no file"
        );
        let mut session = Session::new(Path::new("/w"), "openrouter", "m");
        session.title = title_of("Fix the parser\nplease");
        session.conversation = vec![
            Message::user("Fix the parser\nplease"),
            Message::user("and more"),
        ];
        session.save(&home).unwrap();
        let listed = Session::list(&home, Path::new("/w"));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "Fix the parser");
        assert!(Session::list(&home, Path::new("/other")).is_empty());
        let back = Session::load(&home, &session.id).unwrap();
        assert_eq!(back.conversation.len(), 2);
        let file = home
            .join(".glut/sessions")
            .join(format!("{}.json", session.id));
        assert!(glut::own::is_closed(file));
        assert!(Session::load(&home, "../../etc/passwd").is_err());
    }

    #[test]
    fn a_sessions_head_is_read_from_its_start_whatever_its_title_says() {
        let home = std::env::temp_dir().join(format!("glut-heads-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let mut session = Session::new(Path::new("/w/real"), "p", "m");
        session.title =
            r#"a title with "cwd":"/w/fake" and "updated":"2000-01-01T00:00:00Z" in it"#.into();
        session.conversation = vec![Message::user("x".repeat(100_000))];
        session.save(&home).unwrap();
        assert_eq!(
            Session::heads(&home),
            [Head {
                id: Some(session.id.clone()),
                title: Some(session.title.clone()),
                cwd: PathBuf::from("/w/real"),
                project: None,
                branch: None,
                cost: None,
                updated: session.updated,
                provider: Some("p".into()),
                model: Some("m".into()),
            }]
        );
        assert_eq!(head_of("{\"id\":\"x\"}"), None);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_newest_are_listed_first_and_one_of_an_older_glut_too() {
        let home = home();
        let folder = Path::new("/w");
        let mut ids = Vec::new();
        for day in 1..=3 {
            let mut session = Session::new(folder, "p", "m");
            session.conversation = vec![Message::user("words")];
            session.save(&home).unwrap();
            // Its last save, where the head and the whole file name it.
            let file = Session::dir(&home).join(format!("{}.json", session.id));
            let mut kept: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            kept["updated"] = format!("2026-01-0{day}T00:00:00Z").into();
            let text = if day == 3 {
                // An older Glut wrote the conversation first: the head says nothing.
                let rest = kept.as_object_mut().unwrap();
                let said = rest.remove("conversation").unwrap();
                let rest = serde_json::to_string(rest).unwrap();
                format!("{{\"conversation\":{said},{}", &rest[1..])
            } else {
                serde_json::to_string(&kept).unwrap()
            };
            std::fs::write(&file, text).unwrap();
            ids.insert(0, session.id);
        }
        let listed: Vec<String> = Session::list(&home, folder)
            .into_iter()
            .map(|session| session.id)
            .collect();
        assert_eq!(listed, ids);
        let _ = std::fs::remove_dir_all(&home);
    }
}
