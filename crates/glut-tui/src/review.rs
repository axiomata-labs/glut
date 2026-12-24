//! Review: verified edits (T17). What a turn — or the whole session — changed, file by file and hunk by hunk, from
//! the snapshot before it to the folder now; each hunk accepted, rejected (put back at once, the model told which
//! and why) or commented, and files marked reviewed. A rejected hunk is put back only where the file still reads as
//! the change left it: whatever changed since is never overwritten.

use std::collections::{HashMap, HashSet};

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

pub use glut_app::review::{Before, Fate, FileDiff, Hunk, Sign, parse};

pub use crate::session::Scope;
use glut_app::text;

use crate::theme;

/// A tab in a hunk's line.
const TAB: &str = "    ";

/// What became of a hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Accepted,
    Commented,
}

/// What the owner types in the review: why a hunk is rejected, or a comment on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typing {
    Why(String),
    Comment(String),
}

/// What a key in the review asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    /// Load the change again, of this scope.
    Load(Scope),
    /// Put the selected hunk back; the model is told, with why when the owner said.
    Reject {
        path: String,
        hunk: Hunk,
        fate: Fate,
        why: String,
    },
    /// Take the last hunk put back into the file again.
    Undo,
    /// Tell the model what the owner says about the selected hunk.
    Comment {
        path: String,
        hunk: Hunk,
        text: String,
    },
}

/// The review: the change it shows, where the owner is in it, and what they decided — kept for the session, so a
/// review opened again shows its accepted hunks and reviewed files.
#[derive(Debug, Default)]
pub struct Review {
    pub open: bool,
    pub scope: Option<Scope>,
    /// Since before what: the owner's message the change starts at.
    pub since: String,
    pub files: Vec<FileDiff>,
    pub file: usize,
    pub hunk: usize,
    pub typing: Option<Typing>,
    /// What was put back, the last at the end: the file before it, and what the model was told of it.
    pub undo: Vec<(Before, String)>,
    /// The file the change shown next stands at, where one is to be seen.
    pub next: Option<String>,
    verdicts: HashMap<u64, Verdict>,
    reviewed: HashSet<u64>,
    /// The first line of the hunks shown, kept so the selection stays in view.
    scroll: usize,
}

impl Review {
    /// Shows `diff`, the change of `scope` since before `since`; the place in it kept where the file still is.
    pub fn show(&mut self, scope: Scope, since: String, diff: &str) {
        let here = self.files.get(self.file).map(|file| file.path.clone());
        let place = self.next.take().or(here);
        self.files = parse(diff);
        self.scope = Some(scope);
        self.since = since;
        self.file = place
            .and_then(|path| self.files.iter().position(|file| file.path == path))
            .unwrap_or(0);
        self.hunk = self.hunk.min(
            self.current()
                .map_or(0, |file| file.hunks.len().saturating_sub(1)),
        );
        self.typing = None;
        self.open = true;
    }

    pub fn current(&self) -> Option<&FileDiff> {
        self.files.get(self.file)
    }

    fn selected(&self) -> Option<(&FileDiff, &Hunk)> {
        let file = self.current()?;
        Some((file, file.hunks.get(self.hunk)?))
    }

    pub fn is_reviewed(&self, file: &FileDiff) -> bool {
        self.reviewed.contains(&file.key())
    }

    /// How many files are reviewed, of how many.
    pub fn progress(&self) -> (usize, usize) {
        let done = self
            .files
            .iter()
            .filter(|file| self.is_reviewed(file))
            .count();
        (done, self.files.len())
    }

    /// A key in the review.
    pub fn key(&mut self, key: crossterm::event::KeyEvent) -> Action {
        use crossterm::event::KeyCode;
        if let Some(typing) = &mut self.typing {
            let text = match typing {
                Typing::Why(text) | Typing::Comment(text) => text,
            };
            match key.code {
                KeyCode::Esc => self.typing = None,
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char(c) => text.push(c),
                KeyCode::Enter => {
                    let typed = self.typing.take();
                    let Some((file, hunk)) = self.selected() else {
                        return Action::None;
                    };
                    let (path, fate, hunk) = (file.path.clone(), file.fate(), hunk.clone());
                    return match typed {
                        Some(Typing::Why(why)) => Action::Reject {
                            path,
                            hunk,
                            fate,
                            why: why.trim().to_owned(),
                        },
                        Some(Typing::Comment(text)) if !text.trim().is_empty() => Action::Comment {
                            path,
                            hunk,
                            text: text.trim().to_owned(),
                        },
                        _ => Action::None,
                    };
                }
                _ => {}
            }
            return Action::None;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Action::Close,
            KeyCode::Down | KeyCode::Char('j') => self.step_hunk(true),
            KeyCode::Up | KeyCode::Char('k') => self.step_hunk(false),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => self.step_file(true),
            KeyCode::Left | KeyCode::Char('h') | KeyCode::BackTab => self.step_file(false),
            KeyCode::Char('a') => {
                if let Some((file, hunk)) = self.selected() {
                    let key = hunk.key(&file.path);
                    self.verdicts.insert(key, Verdict::Accepted);
                    self.mark_if_all_accepted();
                    self.step_hunk(true);
                }
            }
            KeyCode::Char('r') if self.selected().is_some() => {
                self.typing = Some(Typing::Why(String::new()));
            }
            KeyCode::Char('u') => return Action::Undo,
            KeyCode::Char('c') if self.selected().is_some() => {
                self.typing = Some(Typing::Comment(String::new()));
            }
            KeyCode::Char('v') => {
                if let Some(key) = self.current().map(FileDiff::key)
                    && !self.reviewed.remove(&key)
                {
                    self.reviewed.insert(key);
                    self.step_file(true);
                }
            }
            KeyCode::Char('s') => {
                let other = match self.scope {
                    Some(Scope::Turn) => Scope::Session,
                    _ => Scope::Turn,
                };
                return Action::Load(other);
            }
            _ => {}
        }
        Action::None
    }

    /// A hunk commented: kept as such.
    pub fn commented(&mut self, path: &str, hunk: &Hunk) {
        self.verdicts.insert(hunk.key(path), Verdict::Commented);
    }

    fn mark_if_all_accepted(&mut self) {
        let Some(file) = self.current() else { return };
        let all = !file.hunks.is_empty()
            && file
                .hunks
                .iter()
                .all(|hunk| self.verdicts.get(&hunk.key(&file.path)) == Some(&Verdict::Accepted));
        if all {
            let key = file.key();
            self.reviewed.insert(key);
        }
    }

    fn step_hunk(&mut self, forward: bool) {
        let count = self.current().map_or(0, |file| file.hunks.len());
        if forward && self.hunk + 1 < count {
            self.hunk += 1;
        } else if forward && self.file + 1 < self.files.len() {
            self.step_file(true);
        } else if !forward && self.hunk > 0 {
            self.hunk -= 1;
        } else if !forward && self.file > 0 {
            self.step_file(false);
            self.hunk = self
                .current()
                .map_or(0, |file| file.hunks.len().saturating_sub(1));
        }
    }

    fn step_file(&mut self, forward: bool) {
        if forward && self.file + 1 < self.files.len() {
            self.file += 1;
        } else if !forward && self.file > 0 {
            self.file -= 1;
        } else {
            return;
        }
        self.hunk = 0;
        self.scroll = 0;
    }

    /// The review's lines, `width` columns wide and `height` rows high: the files, then the current file's hunks
    /// around the selected one, then the keys or what the owner types.
    pub fn lines(&mut self, width: usize, height: usize) -> Vec<Line<'static>> {
        let fit =
            |text: &str, room: usize| crate::transcript::cut(&crate::transcript::clean(text), room);
        let mut top = Vec::new();
        // The files: at most a third of the rows, around the current one.
        let shown = (height / 3).clamp(1, 8).min(self.files.len().max(1));
        let first = self
            .file
            .saturating_sub(shown.saturating_sub(1) / 2)
            .min(self.files.len().saturating_sub(shown));
        if self.files.is_empty() {
            top.push(Line::from(Span::styled(
                fit(&format!("  {}", tr!(review_nothing)), width),
                theme::quiet(),
            )));
        }
        for (at, file) in self.files.iter().enumerate().skip(first).take(shown) {
            let (added, removed) = file.added_removed();
            let chosen = at == self.file;
            let mark = if chosen { "▸ " } else { "  " };
            let state = if self.is_reviewed(file) {
                format!(" ✓ {}", tr!(review_reviewed))
            } else {
                String::new()
            };
            let kind = if file.created {
                format!(" {}", tr!(review_new))
            } else if file.deleted {
                format!(" {}", tr!(review_gone))
            } else {
                String::new()
            };
            let tail = format!("{kind}  +{added} −{removed}{state}");
            let name = fit(&file.path, width.saturating_sub(tail.chars().count() + 2));
            let style = if chosen {
                theme::glow()
            } else {
                Style::default()
            };
            top.push(Line::from(vec![
                Span::styled(mark, theme::glow()),
                Span::styled(name, style.add_modifier(Modifier::BOLD)),
                Span::styled(tail, theme::quiet()),
            ]));
        }
        top.push(Line::from(Span::styled("─".repeat(width), theme::quiet())));

        let bottom = self.bottom(width);
        let room = height.saturating_sub(top.len() + bottom.len());
        let mut body: Vec<Line<'static>> = Vec::new();
        let mut selected_at = 0;
        if let Some(file) = self.files.get(self.file) {
            if let Some(note) = &file.note {
                body.push(Line::from(Span::styled(
                    fit(&format!("  {note}"), width),
                    theme::quiet(),
                )));
            }
            for (at, hunk) in file.hunks.iter().enumerate() {
                let chosen = at == self.hunk;
                if chosen {
                    selected_at = body.len();
                }
                let verdict = match self.verdicts.get(&hunk.key(&file.path)) {
                    Some(Verdict::Accepted) => format!("  ✓ {}", tr!(review_accepted)),
                    Some(Verdict::Commented) => format!("  ✎ {}", tr!(review_commented)),
                    None => String::new(),
                };
                let head = format!(
                    "{}{}{verdict}",
                    if chosen { "▸ " } else { "  " },
                    tr!(
                        review_lines,
                        from = hunk.new_start,
                        to = hunk.new_start + hunk.new_count.saturating_sub(1)
                    )
                );
                body.push(Line::from(Span::styled(
                    fit(&head, width),
                    if chosen {
                        theme::glow().add_modifier(Modifier::BOLD)
                    } else {
                        theme::quiet()
                    },
                )));
                for (sign, text) in &hunk.lines {
                    let (mark, style) = match sign {
                        Sign::New => ("+", Style::default().fg(theme::c().fine)),
                        Sign::Old => ("-", Style::default().fg(theme::c().fault)),
                        Sign::Same => (" ", theme::quiet()),
                    };
                    let bar = if chosen { "│" } else { " " };
                    // Whole, and what draws as nothing named: a change is judged by what is seen of it.
                    let text = text::revealed(&text.replace('\t', TAB));
                    for part in text::pieces(&text, width.saturating_sub(2).max(1)) {
                        body.push(Line::from(vec![
                            Span::styled(bar, theme::glow()),
                            Span::styled(format!("{mark}{part}"), style),
                        ]));
                    }
                }
            }
        }
        // The selected hunk's head in view, with a little of what came before.
        if selected_at < self.scroll {
            self.scroll = selected_at;
        } else if selected_at >= self.scroll + room.saturating_sub(3) {
            self.scroll = selected_at.saturating_sub(room / 3);
        }
        self.scroll = self.scroll.min(body.len().saturating_sub(1));
        let mut lines = top;
        lines.extend(body.into_iter().skip(self.scroll).take(room));
        while lines.len() + bottom.len() < height {
            lines.push(Line::default());
        }
        lines.extend(bottom);
        lines
    }

    fn bottom(&self, width: usize) -> Vec<Line<'static>> {
        let fit = |text: String| crate::transcript::cut(&crate::transcript::clean(&text), width);
        let line = match &self.typing {
            Some(Typing::Why(text)) => Line::from(vec![
                Span::styled(format!(" {} › ", tr!(review_why)), theme::glow()),
                Span::raw(fit(format!("{text}▏"))),
            ]),
            Some(Typing::Comment(text)) => Line::from(vec![
                Span::styled(format!(" {} › ", tr!(review_comment)), theme::glow()),
                Span::raw(fit(format!("{text}▏"))),
            ]),
            None => Line::from(Span::styled(
                fit(format!(" {}", tr!(review_keys))),
                theme::quiet(),
            )),
        };
        vec![line]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs
index 1..2 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,3 @@
 one
-two
+TWO
 three
@@ -10,2 +10,3 @@ fn x()
 ten
 eleven
+twelve
diff --git a/new.txt b/new.txt
new file mode 100644
index 0000000..3
--- /dev/null
+++ b/new.txt
@@ -0,0 +1,2 @@
+hello
+world
\\ No newline at end of file
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/img.png b/img.png
Binary files a/img.png and b/img.png differ
";

    #[test]
    fn keys_accept_reject_comment_and_mark_files_reviewed() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let press = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let mut review = Review::default();
        review.show(Scope::Turn, "fix it".into(), DIFF);
        assert_eq!(review.key(press(KeyCode::Char('a'))), Action::None);
        assert_eq!(review.hunk, 1, "an accepted hunk moves on");
        review.key(press(KeyCode::Char('a')));
        assert!(
            review.is_reviewed(&review.files[0]),
            "all accepted: the file is reviewed"
        );
        assert_eq!(review.file, 1);
        review.key(press(KeyCode::Char('r')));
        for c in "no".chars() {
            review.key(press(KeyCode::Char(c)));
        }
        let Action::Reject {
            path, why, fate, ..
        } = review.key(press(KeyCode::Enter))
        else {
            panic!("a reject");
        };
        assert_eq!(
            (path.as_str(), why.as_str(), fate),
            ("new.txt", "no", Fate::Created)
        );
        review.key(press(KeyCode::Char('c')));
        assert_eq!(
            review.key(press(KeyCode::Enter)),
            Action::None,
            "an empty comment is none"
        );
        assert_eq!(
            review.key(press(KeyCode::Char('s'))),
            Action::Load(Scope::Session)
        );
        assert_eq!(review.key(press(KeyCode::Esc)), Action::Close);
        let lines = review.lines(40, 20);
        assert_eq!(lines.len(), 20);
        for line in &lines {
            assert!(line.width() <= 40, "{line:?}");
        }
        let long = DIFF.replace("+TWO", &format!("+{}evil\u{200b}()", "x".repeat(90)));
        let mut wide = Review::default();
        wide.show(Scope::Turn, "fix it".into(), &long);
        let lines: Vec<String> = wide.lines(40, 24).iter().map(ToString::to_string).collect();
        assert!(
            lines.iter().any(|line| line.contains("evil⟨U+200B⟩()")),
            "{lines:#?}"
        );
        // Shown again unchanged, the decisions stand.
        review.show(Scope::Turn, "fix it".into(), DIFF);
        assert!(review.is_reviewed(&review.files[0]));
    }
}
