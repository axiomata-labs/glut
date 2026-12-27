//! A change of files as Schimmer's diff draws it (glut-gui G9): what draws as nothing made visible, and the unchanged
//! stretches folded until the owner unfolds them.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use glut_app::diff::{self, Line, Piece};
use glut_app::review::{self, FileDiff, Shown};
use glut_app::text;
use schimmer::parts::{Change, DiffFold, DiffLine, DiffRow, DiffWords, Unfold};

use crate::texts::{fill, t};

/// The most cells of a line in one row: a longer one goes on in rows of its own without a number. The view breaks a row
/// to its room, but lays out all of it at once.
pub const MOST_CELLS: usize = 2_000;
/// A tab in a diff: marked where the line changed, for a tab turned into blanks is a change too.
pub const TAB: &str = "    ";
const TAB_CHANGED: &str = "→   ";
/// How a `\r` before a line's break reads behind it.
const RETURN_SIGN: &str = " ␍";
/// The room inside the slab a diff stands in, px.
pub const SLAB_PAD: f32 = 14.;
/// How many lines of a gap one press unfolds.
const UNFOLDED: usize = 20;
/// The rows of a change a card shows whole; of more it shows so many at the head and at the tail, the rest under a fold
/// of its own, numbered past every gap's.
const WHOLE_ROWS: usize = 18;
const HEAD_ROWS: usize = 10;
const TAIL_ROWS: usize = 6;
const CUT: usize = usize::MAX;

/// A file as a change leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// Its path, cleaned.
    pub path: String,
    pub new_file: bool,
    pub pieces: Vec<Piece>,
}

impl Changed {
    /// `old` (`None`: there was none) turned into `new`; `None` where they are too large to show.
    pub fn of(path: &str, old: Option<&str>, new: &str) -> Option<Self> {
        Some(Self {
            path: text::clean(path).replace('\n', " "),
            new_file: old.is_none(),
            pieces: diff::folded(diff::lines(old, new)?, diff::CONTEXT),
        })
    }

    /// How many lines came and how many went.
    pub fn counts(&self) -> (usize, usize) {
        let count = |wanted: diff::Change| {
            self.pieces
                .iter()
                .filter(|piece| matches!(piece, Piece::Line(line) if line.change == wanted))
                .count()
        };
        (count(diff::Change::Added), count(diff::Change::Removed))
    }
}

/// How far the owner unfolded the gaps of a change: per gap, the lines shown after the change before it and before the
/// change after it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Unfolded {
    gaps: HashMap<usize, (usize, usize)>,
}

impl Unfolded {
    pub fn unfold(&mut self, gap: usize, way: Unfold) {
        let (head, tail) = self.gaps.entry(gap).or_default();
        match way {
            Unfold::Up => *head = head.saturating_add(UNFOLDED),
            Unfold::Down => *tail = tail.saturating_add(UNFOLDED),
            Unfold::All => *head = usize::MAX,
        }
    }

    /// The lines shown of gap `gap`, which hides `hidden`, at its head and at its tail.
    fn of(&self, gap: usize, hidden: usize) -> (usize, usize) {
        let (head, tail) = self.gaps.get(&gap).copied().unwrap_or_default();
        let head = head.min(hidden);
        (head, tail.min(hidden - head))
    }
}

/// What a diff says beside its code, in Glut's language: Schimmer's own words are German or English.
pub fn words() -> DiffWords {
    let texts = t();
    DiffWords {
        added: texts.diff_added.into(),
        removed: texts.diff_removed.into(),
        unchanged: texts.diff_unchanged.into(),
        line: texts.diff_line.into(),
        hidden: Rc::new(move |count| match count {
            0 => texts.diff_hidden_rest.into(),
            1 => texts.diff_hidden_one.into(),
            count => fill(texts.diff_hidden, &[("n", &count)]).into(),
        }),
        unfold_up: texts.diff_above.into(),
        unfold_down: texts.diff_below.into(),
        unfold_all: texts.diff_all.into(),
        ..DiffWords::default()
    }
}

/// The change of `files` as Schimmer's diff rows, its gaps numbered in order over all of them; more than one file has
/// each under its name.
pub fn rows(files: &[Changed], unfolded: &Unfolded) -> Arc<[DiffRow]> {
    let mut out = Vec::new();
    let mut gap = 0;
    for file in files {
        if files.len() > 1 {
            out.push(DiffRow::File(file.path.clone().into()));
        }
        for (at, piece) in file.pieces.iter().enumerate() {
            match piece {
                Piece::Line(line) => push_line(&mut out, line),
                Piece::Folded(hidden) => {
                    let ends = (at == 0, at + 1 == file.pieces.len());
                    push_gap(&mut out, gap, hidden, ends, unfolded);
                    gap += 1;
                }
            }
        }
    }
    out.into()
}

/// The change of one file under review as Schimmer's diff rows (T17): each hunk under a head of its own, by which the
/// owner acts on it, the stretches between them folded. `head` names a hunk by its number.
pub fn review_rows(
    shown: &[Shown],
    unfolded: &Unfolded,
    head: impl Fn(usize) -> String,
) -> Arc<[DiffRow]> {
    let mut out = Vec::new();
    let mut gap = 0;
    let mut begun = None;
    for (at, Shown { hunk, piece }) in shown.iter().enumerate() {
        let from = out.len();
        match piece {
            Piece::Line(line) => push_line(&mut out, line),
            Piece::Folded(hidden) => {
                let ends = (at == 0, at + 1 == shown.len());
                push_gap(&mut out, gap, hidden, ends, unfolded);
                gap += 1;
            }
        }
        let Some(hunk) = *hunk else { continue };
        for row in &mut out[from..] {
            if let DiffRow::Line(line) = row {
                line.hunk = Some(hunk);
                if begun != Some(hunk) {
                    begun = Some(hunk);
                    line.head = Some(head(hunk).into());
                }
            }
        }
    }
    out.into()
}

/// A diff of several files as one run of rows, only to be read: each file under its name, its parts under their lines.
pub fn whole(files: &[FileDiff]) -> Arc<[DiffRow]> {
    let mut out = Vec::new();
    let mut before = 0;
    for file in files {
        let path = text::clean(&file.path).replace('\n', " ");
        out.push(DiffRow::File(path.into()));
        if let Some(why) = file.note.as_deref().filter(|_| file.hunks.is_empty()) {
            out.push(DiffRow::Note(text::clean(why).into()));
        }
        let shown = review::pieces(file, None);
        let head = |hunk: usize| crate::changes::lines(&file.hunks[hunk]);
        let rows = review_rows(&shown, &Unfolded::default(), head);
        out.extend(rows.iter().cloned().map(|mut row| {
            // A part's number is its own among all the files'.
            if let DiffRow::Line(line) = &mut row {
                line.hunk = line.hunk.map(|hunk| hunk + before);
            }
            row
        }));
        before += file.hunks.len();
    }
    out.into()
}

/// `rows` as a card shows them: all of a small change, of a long one its head and its tail — as much more of it as the
/// owner unfolded — and between them how many lines are hidden, and how many of those came and went.
pub fn shortened(rows: Arc<[DiffRow]>, unfolded: &Unfolded) -> Arc<[DiffRow]> {
    if rows.len() <= WHOLE_ROWS {
        return rows;
    }
    let between = &rows[HEAD_ROWS..rows.len() - TAIL_ROWS];
    let (head, _) = unfolded.of(CUT, between.len());
    let hidden = &between[head..];
    if hidden.is_empty() {
        return rows;
    }
    let (mut lines, mut came, mut went) = (0u32, 0, 0);
    for row in hidden {
        match row {
            DiffRow::Line(line) => {
                // A piece of a long line goes on without a number.
                lines += u32::from(line.old.or(line.new).is_some());
                came += u32::from(line.change == Change::Added && line.new.is_some());
                went += u32::from(line.change == Change::Removed && line.old.is_some());
            }
            DiffRow::Fold(fold) => lines += fold.hidden,
            DiffRow::Note(_) | DiffRow::File(_) => {}
        }
    }
    let mut fold = DiffFold::new(CUT, lines);
    // None where all of it is the rest of one long line, begun above.
    if lines > 0 {
        fold = fold.label(format!("+{came} −{went}"));
    }
    let ways: &[Unfold] = if hidden.len() > UNFOLDED {
        &[Unfold::Up, Unfold::All]
    } else {
        &[Unfold::All]
    };
    let mut out = rows[..HEAD_ROWS + head].to_vec();
    out.push(DiffRow::Fold(fold.ways(ways.iter().copied())));
    out.extend_from_slice(&rows[rows.len() - TAIL_ROWS..]);
    out.into()
}

/// The lines of gap `gap` the owner unfolded, and the fold over the rest; `ends`: whether the file begins with it, or
/// ends with it — there no change stands on that side to show more lines of.
fn push_gap(
    out: &mut Vec<DiffRow>,
    gap: usize,
    hidden: &[Line],
    (first, last): (bool, bool),
    unfolded: &Unfolded,
) {
    let (head, tail) = unfolded.of(gap, hidden.len());
    for line in &hidden[..head] {
        push_line(out, line);
    }
    let left = hidden.len() - head - tail;
    if left > 0 {
        let mut ways = Vec::new();
        if left > UNFOLDED {
            if !first {
                ways.push(Unfold::Up);
            }
            if !last {
                ways.push(Unfold::Down);
            }
        }
        ways.push(Unfold::All);
        let fold = DiffFold::new(gap, u32::try_from(left).unwrap_or(u32::MAX));
        out.push(DiffRow::Fold(fold.ways(ways)));
    }
    for line in &hidden[hidden.len() - tail..] {
        push_line(out, line);
    }
}

fn push_line(out: &mut Vec<DiffRow>, line: &Line) {
    let change = match line.change {
        diff::Change::Same => Change::Same,
        diff::Change::Added => Change::Added,
        diff::Change::Removed => Change::Removed,
    };
    let tab = if line.change == diff::Change::Same {
        TAB
    } else {
        TAB_CHANGED
    };
    let mut shown = text::revealed(&line.text.replace('\t', tab));
    match line.end {
        Some(diff::End::CarriageReturn) => shown.push_str(RETURN_SIGN),
        Some(diff::End::NoBreak) => shown.push_str(&format!(" ⟨{}⟩", t().no_break)),
        None => {}
    }
    for (at, part) in text::pieces(&shown, MOST_CELLS).into_iter().enumerate() {
        let number = |number: Option<u32>| number.filter(|_| at == 0);
        out.push(DiffRow::Line(DiffLine::new(
            change,
            number(line.old),
            number(line.new),
            part,
        )));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use schimmer::parts::DiffRow;

    use schimmer::parts::{DiffFold, Unfold};

    use super::{Changed, MOST_CELLS, Unfolded, review_rows, rows, shortened};

    fn changed(old: Option<&str>, new: &str) -> Changed {
        Changed::of("a.rs", old, new).expect("small")
    }

    fn drawn(file: Changed) -> Arc<[DiffRow]> {
        rows(&[file], &Unfolded::default())
    }

    fn shown(rows: &Arc<[DiffRow]>) -> Vec<(Option<u32>, String)> {
        rows.iter()
            .filter_map(|row| match row {
                DiffRow::Line(line) => Some((line.new, line.text.to_string())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_long_change_on_a_card_shows_its_head_its_tail_and_what_is_between() {
        let new: String = (1..=60).map(|n| format!("line {n}\n")).collect();
        let all = drawn(changed(None, &new));
        let mut unfolded = Unfolded::default();
        let card = shortened(Arc::clone(&all), &unfolded);
        let lines: Vec<_> = shown(&card).into_iter().map(|(_, line)| line).collect();
        assert_eq!((lines[0].as_str(), lines.len()), ("line 1", 16));
        assert_eq!(lines.last().map(String::as_str), Some("line 60"));
        let fold = |rows: &Arc<[DiffRow]>| {
            rows.iter().find_map(|row| match row {
                DiffRow::Fold(fold) => Some(fold.clone()),
                _ => None,
            })
        };
        let hidden = fold(&card).expect("what is not shown is said");
        assert_eq!(
            (hidden.hidden, hidden.label.as_deref()),
            (44, Some("+44 −0"))
        );
        // The owner sees more of it, then all.
        unfolded.unfold(hidden.gap, Unfold::Up);
        let more = shortened(Arc::clone(&all), &unfolded);
        assert_eq!(fold(&more).map(|fold| fold.hidden), Some(24));
        unfolded.unfold(hidden.gap, Unfold::All);
        assert_eq!(shortened(Arc::clone(&all), &unfolded), all);
        // A small one stands whole.
        let small = drawn(changed(None, "one\ntwo\n"));
        assert_eq!(shortened(Arc::clone(&small), &Unfolded::default()), small);
    }

    #[test]
    fn a_very_long_line_goes_on_in_rows_of_its_own_to_its_end() {
        let line = format!("ok();{}evil();\n", " ".repeat(2 * MOST_CELLS));
        let shown = shown(&drawn(changed(None, &line)));
        assert_eq!(shown.len(), 3);
        assert_eq!(shown[0].0, Some(1));
        assert!(shown[1..].iter().all(|(number, _)| number.is_none()));
        assert!(shown[2].1.ends_with("evil();"), "{shown:?}");
    }

    #[test]
    fn what_is_hidden_of_one_long_line_is_counted_as_no_line() {
        let all = drawn(changed(None, &"x".repeat(60 * MOST_CELLS)));
        let card = shortened(all, &Unfolded::default());
        let fold = card.iter().find_map(|row| match row {
            DiffRow::Fold(fold) => Some(fold.clone()),
            _ => None,
        });
        let fold = fold.expect("a fold");
        assert_eq!((fold.hidden, fold.label), (0, None));
    }

    #[test]
    fn a_change_of_what_draws_as_nothing_is_seen() {
        let file = changed(Some("\tadmin\n"), "    adm\u{200b}in\n");
        let shown: Vec<String> = drawn(file)
            .iter()
            .filter_map(|row| match row {
                DiffRow::Line(line) => Some(line.text.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(shown, ["→   admin", "    adm⟨U+200B⟩in"]);
    }

    #[test]
    fn a_gap_unfolds_from_either_side_or_whole() {
        let old: String = (1..=100).map(|n| format!("{n}\n")).collect();
        let new = old
            .replacen("1\n", "one\n", 1)
            .replacen("100\n", "hundred\n", 1);
        let files = [changed(Some(&old), &new)];
        let folds = |unfolded: &Unfolded| -> Vec<DiffFold> {
            rows(&files, unfolded)
                .iter()
                .filter_map(|row| match row {
                    DiffRow::Fold(fold) => Some(fold.clone()),
                    _ => None,
                })
                .collect()
        };
        let mut unfolded = Unfolded::default();
        let at_first = folds(&unfolded);
        assert_eq!(at_first.len(), 1);
        assert_eq!(at_first[0].hidden, 92);
        assert_eq!(at_first[0].ways, [Unfold::Up, Unfold::Down, Unfold::All]);
        unfolded.unfold(0, Unfold::Up);
        let lines = shown(&rows(&files, &unfolded));
        assert!(lines.iter().any(|(number, _)| *number == Some(24)));
        assert!(!lines.iter().any(|(number, _)| *number == Some(25)));
        assert_eq!(folds(&unfolded)[0].hidden, 72);
        unfolded.unfold(0, Unfold::All);
        assert!(folds(&unfolded).is_empty());
        assert_eq!(shown(&rows(&files, &unfolded)).len(), 102);
    }

    #[test]
    fn each_hunk_under_review_has_one_head_and_its_lines_know_it() {
        let diff = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n-one\n+ONE\n two\n@@ -9,2 +9,2 @@\n nine\n\
                    -ten\n+TEN\n";
        let now = "ONE\ntwo\n3\n4\n5\n6\n7\n8\nnine\nTEN\nlast\n";
        let shown = glut_app::review::pieces(&glut_app::review::parse(diff)[0], Some(now));
        let rows = review_rows(&shown, &Unfolded::default(), |hunk| format!("part {hunk}"));
        let heads: Vec<(usize, String)> = rows
            .iter()
            .enumerate()
            .filter_map(|(at, row)| match row {
                DiffRow::Line(line) => Some((at, line.head.as_ref()?.to_string())),
                _ => None,
            })
            .collect();
        assert_eq!(heads, [(0, "part 0".into()), (4, "part 1".into())]);
        let folded: Vec<(usize, u32)> = rows
            .iter()
            .filter_map(|row| match row {
                DiffRow::Fold(fold) => Some((fold.gap, fold.hidden)),
                _ => None,
            })
            .collect();
        assert_eq!(folded, [(0, 6), (1, 1)]);
        let mut unfolded = Unfolded::default();
        unfolded.unfold(0, Unfold::All);
        let rows = review_rows(&shown, &unfolded, |_| String::new());
        let of = |at: usize| match &rows[at] {
            DiffRow::Line(line) => (line.hunk, line.new),
            _ => (None, None),
        };
        assert_eq!((of(3), of(9)), ((None, Some(3)), (Some(1), Some(9))));
    }

    #[test]
    fn files_stand_under_their_names_with_gaps_of_their_own() {
        let old: String = (1..=30).map(|n| format!("{n}\n")).collect();
        let new = old.replacen("15\n", "fifteen\n", 1);
        let files = [changed(Some(&old), &new), changed(Some(&old), &new)];
        let rows = rows(&files, &Unfolded::default());
        let gaps: Vec<usize> = rows
            .iter()
            .filter_map(|row| match row {
                DiffRow::Fold(fold) => Some(fold.gap),
                _ => None,
            })
            .collect();
        assert_eq!(gaps, [0, 1, 2, 3]);
        let names = rows.iter().filter(|row| matches!(row, DiffRow::File(_)));
        assert_eq!(names.count(), 2);
    }
}
