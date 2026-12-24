//! A change of a file line by line, for a surface that draws it (the window's Details, glut-gui G9): what stayed,
//! what went and what came, numbered on both sides, the unchanged stretches folded to their edges. No crate of its
//! own: the common head and tail are split off, the middle matched by its longest common lines while that stays
//! small, else shown as gone and come whole.

/// What happened to a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Same,
    Added,
    Removed,
}

/// What a changed line ends in, where the two sides differ in that: else a change of the line ends alone would show
/// the same line gone and come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// `\r\n`.
    CarriageReturn,
    /// The file's last line, without a line break.
    NoBreak,
}

/// One line of the change: its number on the old side, on the new side, and its text without the line break.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub change: Change,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
    pub end: Option<End>,
}

/// A piece of the change as it is shown: a line, or unchanged lines folded away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Line(Line),
    /// They stay at hand: a surface may unfold them.
    Folded(Vec<Line>),
}

/// The most cells the middle's table may have (old lines × new lines): past it the middle shows as gone and come
/// whole, rather than a window that stalls on a large rewrite.
const MOST_CELLS: usize = 4_000_000;
/// The most bytes both sides may have together: past it no change is made out, and the surface says so.
pub const MOST_BYTES: usize = 2 * 1024 * 1024;
/// The most lines both sides may have together, likewise.
pub const MOST_LINES: usize = 40_000;
/// The unchanged lines shown around each change.
pub const CONTEXT: usize = 3;

/// `old` turned into `new`, line by line (`old` `None`: a new file); `None` where they are too large to show.
pub fn lines(old: Option<&str>, new: &str) -> Option<Vec<Line>> {
    let before = old.unwrap_or_default();
    if before.len() + new.len() > MOST_BYTES
        || before.lines().count() + new.lines().count() > MOST_LINES
    {
        return None;
    }
    let ends = Ends::of(old, new);
    // Neither side ends in a break: that is no difference, also where the old last line has others after it now.
    let closed = |text: &str| {
        let open = !ends.no_break && !text.is_empty() && !text.ends_with('\n');
        format!("{text}{}", if open { "\n" } else { "" })
    };
    let (before, after) = (closed(before), closed(new));
    let old: Vec<&str> = before.split_inclusive('\n').collect();
    let new: Vec<&str> = after.split_inclusive('\n').collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (old_mid, new_mid) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut out = Vec::with_capacity(old.len().max(new.len()));
    let mut numbers = (0u32, 0u32);
    let mut push = |out: &mut Vec<Line>, change: Change, text: &str| {
        let old = (change != Change::Added).then(|| {
            numbers.0 += 1;
            numbers.0
        });
        let new = (change != Change::Removed).then(|| {
            numbers.1 += 1;
            numbers.1
        });
        out.push(Line {
            change,
            old,
            new,
            text: bare(text).to_owned(),
            end: ends.shown(change, text),
        });
    };
    for text in &old[..head] {
        push(&mut out, Change::Same, text);
    }
    for (change, text) in middle(old_mid, new_mid) {
        push(&mut out, change, text);
    }
    for text in &old[old.len() - tail..] {
        push(&mut out, Change::Same, text);
    }
    Some(out)
}

/// A line without its break.
fn bare(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

/// Which line ends a change has to show: those the two sides do not share.
struct Ends {
    returns: bool,
    no_break: bool,
}

impl Ends {
    fn of(old: Option<&str>, new: &str) -> Self {
        // `Some(true)`: every break is `\r\n`, `Some(false)`: none, `None`: both kinds.
        let kind = |text: &str| {
            let returns = text.matches("\r\n").count();
            match text.matches('\n').count() {
                _ if returns == 0 => Some(false),
                breaks if breaks == returns => Some(true),
                _ => None,
            }
        };
        let has_break = |text: &str| text.is_empty() || text.ends_with('\n');
        Self {
            returns: kind(new).is_none() || old.is_some_and(|old| kind(old) != kind(new)),
            no_break: old.is_some_and(|old| has_break(old) != has_break(new)),
        }
    }

    fn shown(&self, change: Change, line: &str) -> Option<End> {
        if change == Change::Same {
            None
        } else if self.returns && line.ends_with("\r\n") {
            Some(End::CarriageReturn)
        } else if self.no_break && !line.ends_with('\n') {
            Some(End::NoBreak)
        } else {
            None
        }
    }
}

/// The middle matched by its longest common lines; gone and come whole where the table would be too large.
fn middle<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<(Change, &'a str)> {
    let whole = || {
        old.iter()
            .map(|text| (Change::Removed, *text))
            .chain(new.iter().map(|text| (Change::Added, *text)))
            .collect()
    };
    if old.is_empty() || new.is_empty() || old.len().saturating_mul(new.len()) > MOST_CELLS {
        return whole();
    }
    // `common[i][j]`: the longest common lines of `old[i..]` and `new[j..]`, in one row-major table.
    let width = new.len() + 1;
    let mut common = vec![0u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = if old[i] == new[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(old.len() + new.len());
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            out.push((Change::Same, old[i]));
            i += 1;
            j += 1;
        } else if common[(i + 1) * width + j] >= common[i * width + j + 1] {
            out.push((Change::Removed, old[i]));
            i += 1;
        } else {
            out.push((Change::Added, new[j]));
            j += 1;
        }
    }
    out.extend(old[i..].iter().map(|text| (Change::Removed, *text)));
    out.extend(new[j..].iter().map(|text| (Change::Added, *text)));
    out
}

/// The lines with every unchanged stretch longer than its edges folded: `context` lines kept beside each change.
pub fn folded(lines: Vec<Line>, context: usize) -> Vec<Piece> {
    let changed: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.change != Change::Same)
        .map(|(at, _)| at)
        .collect();
    let near = |at: usize| {
        let after = changed.partition_point(|&changed| changed < at);
        let before_gap = after.checked_sub(1).map(|before| at - changed[before]);
        let after_gap = changed.get(after).map(|&next| next - at);
        before_gap.is_some_and(|gap| gap <= context) || after_gap.is_some_and(|gap| gap <= context)
    };
    let mut out = Vec::new();
    let mut hidden = Vec::new();
    for (at, line) in lines.into_iter().enumerate() {
        if line.change != Change::Same || near(at) {
            if !hidden.is_empty() {
                out.push(Piece::Folded(std::mem::take(&mut hidden)));
            }
            out.push(Piece::Line(line));
        } else {
            hidden.push(line);
        }
    }
    if !hidden.is_empty() {
        out.push(Piece::Folded(hidden));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(old: Option<&str>, new: &str) -> Vec<Line> {
        super::lines(old, new).expect("small enough")
    }

    fn signs(lines: &[Line]) -> String {
        lines
            .iter()
            .map(|line| match line.change {
                Change::Same => format!(" {}", line.text),
                Change::Added => format!("+{}", line.text),
                Change::Removed => format!("-{}", line.text),
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn a_changed_line_is_gone_and_come_numbered_on_both_sides() {
        let lines = lines(Some("a\nb\nc\n"), "a\nB\nc\n");
        assert_eq!(signs(&lines), " a|-b|+B| c");
        assert_eq!((lines[1].old, lines[1].new), (Some(2), None));
        assert_eq!((lines[2].old, lines[2].new), (None, Some(2)));
        assert_eq!((lines[3].old, lines[3].new), (Some(3), Some(3)));
    }

    #[test]
    fn the_middle_keeps_what_it_has_in_common() {
        let lines = lines(Some("x\n1\n2\n3\ny"), "x\n1\nnew\n3\ny\nend");
        assert_eq!(signs(&lines), " x| 1|-2|+new| 3| y|+end");
    }

    #[test]
    fn a_new_file_is_all_come() {
        assert_eq!(signs(&lines(None, "one\ntwo")), "+one|+two");
        assert!(
            lines(Some("same"), "same")
                .iter()
                .all(|line| line.change == Change::Same)
        );
    }

    #[test]
    fn long_unchanged_stretches_fold_to_their_edges() {
        let old: String = (1..=20).map(|n| format!("{n}\n")).collect();
        let new = old.replace("10\n", "ten\n");
        let pieces = folded(lines(Some(&old), &new), 2);
        let hidden = |piece: Option<&Piece>| match piece {
            Some(Piece::Folded(lines)) => lines.len(),
            _ => 0,
        };
        assert_eq!(hidden(pieces.first()), 7);
        assert_eq!(hidden(pieces.last()), 8);
        assert_eq!(pieces.len(), 1 + 2 + 2 + 2 + 1);
    }

    #[test]
    fn a_large_rewrite_shows_whole_rather_than_stall() {
        let old: String = (0..3_000).map(|n| format!("a{n}\n")).collect();
        let new: String = (0..3_000).map(|n| format!("b{n}\n")).collect();
        let lines = lines(Some(&old), &new);
        assert_eq!(lines.len(), 6_000);
        assert!(
            lines[..3_000]
                .iter()
                .all(|line| line.change == Change::Removed)
        );
    }

    #[test]
    fn a_change_of_the_line_ends_alone_is_seen() {
        let returned = lines(Some("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(signs(&returned), "-a|-b|+a|+b");
        assert_eq!(returned[0].end, Some(End::CarriageReturn));
        assert_eq!(returned[2].end, None);
        let closed = lines(Some("a\nb"), "a\nb\n");
        assert_eq!(signs(&closed), " a|-b|+b");
        assert_eq!((closed[1].end, closed[2].end), (Some(End::NoBreak), None));
        // Shared by both sides, they are no change to show.
        let shared = lines(Some("a\r\nb\r\n"), "a\r\nc\r\n");
        assert!(shared.iter().all(|line| line.end.is_none()));
        assert!(lines(None, "a").iter().all(|line| line.end.is_none()));
    }

    #[test]
    fn an_empty_side_and_repeated_lines_are_counted_once() {
        assert!(lines(Some(""), "").is_empty());
        assert_eq!(signs(&lines(Some("a\nb\n"), "")), "-a|-b");
        assert_eq!(signs(&lines(Some(""), "a\n")), "+a");
        assert_eq!(signs(&lines(Some("x\nx\n"), "x\nx\nx\n")), " x| x|+x");
        assert_eq!(signs(&lines(Some("x\nx\nx\n"), "x\n")), " x|-x|-x");
    }

    #[test]
    fn what_is_too_large_is_not_made_out() {
        assert!(super::lines(None, &"a\n".repeat(MOST_LINES + 1)).is_none());
        assert!(super::lines(Some(&"a".repeat(MOST_BYTES)), "b").is_none());
    }
}
