//! What lies where in a message's lines — words, paragraphs, quotes, brackets — and what changes them, for the vi mode.

use super::{Buffer, Reach, Target, stands};

/// How many spaces `>` puts before a line and `<` takes away.
const STEP: usize = 4;
/// How far a tab reaches at most, in spaces.
const TAB: usize = 8;

/// The cursor after `p`: on the last character put, or — several lines of it — on the first.
pub(super) fn ends_on(text: &mut impl Buffer, at: (usize, usize), end: (usize, usize)) {
    if at.0 == end.0 {
        text.go(end.0, end.1.saturating_sub(1));
    } else {
        text.go(at.0, at.1);
    }
    stands(text);
}

/// The text from `from` up to `to`.
pub(super) fn between(lines: &[String], from: (usize, usize), to: (usize, usize)) -> String {
    let piece = |row: usize| -> String {
        let start = if row == from.0 { from.1 } else { 0 };
        let end = if row == to.0 { to.1 } else { usize::MAX };
        let line = lines[row].chars();
        line.skip(start).take(end.saturating_sub(start)).collect()
    };
    (from.0..=to.0).map(piece).collect::<Vec<_>>().join("\n")
}

/// Takes the text from `from` up to `to` out.
pub(super) fn cut(text: &mut impl Buffer, from: (usize, usize), to: (usize, usize)) {
    let mut line: Vec<char> = text.chars(from.0)[..from.1].to_vec();
    line.extend(&text.chars(to.0)[to.1..]);
    text.put_line(from.0, &line);
    text.lines_mut().drain(from.0 + 1..=to.0);
}

/// Every character from `from` up to `to` becomes what `makes` it.
pub(super) fn over(
    text: &mut impl Buffer,
    from: (usize, usize),
    to: (usize, usize),
    makes: impl Fn(char) -> char,
) {
    for row in from.0..=to.0 {
        let mut chars = text.chars(row);
        let start = if row == from.0 { from.1 } else { 0 };
        let end = if row == to.0 { to.1 } else { chars.len() }.min(chars.len());
        for c in chars.iter_mut().take(end).skip(start) {
            *c = makes(*c);
        }
        text.put_line(row, &chars);
    }
}

/// `c` as `way` makes it: `u` small, `U` a capital, `~` the other of the two; `ß` becomes its one-letter `ẞ`. One whose
/// other case is more than one letter stays as it is.
pub(super) fn cased(c: char, way: char) -> char {
    let small = way == 'u' || way == '~' && c.is_uppercase();
    let other: Vec<char> = if small {
        c.to_lowercase().collect()
    } else {
        c.to_uppercase().collect()
    };
    match other[..] {
        [one] => one,
        _ if c == 'ß' => 'ẞ',
        _ => c,
    }
}

/// `line` a step further in, or back: its tabs become spaces. An empty one stays.
pub(super) fn shift(line: &mut String, further: bool) {
    if line.is_empty() {
        return;
    }
    let indent = indent_of(line);
    let wide = indent.chars().fold(0, |at, c| {
        if c == '\t' {
            at - at % TAB + TAB
        } else {
            at + 1
        }
    });
    let to = if further {
        wide + STEP
    } else {
        wide.saturating_sub(STEP)
    };
    line.replace_range(..indent.len(), &" ".repeat(to));
}

/// The spaces `line` begins with.
pub(super) fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// The first character that is no space, or the last of a line of spaces.
pub(super) fn first_letter(chars: &[char]) -> usize {
    let letter = chars.iter().position(|c| !c.is_whitespace());
    letter.unwrap_or(chars.len().saturating_sub(1))
}

/// `}` and `{`: the empty line after the paragraph line `row` is in, or before it, the `count`th; the text's last line
/// or its first where none is.
pub(super) fn paragraph(
    lines: &[String],
    row: usize,
    forward: bool,
    count: usize,
) -> Option<usize> {
    let end = if forward { lines.len() - 1 } else { 0 };
    let mut at = row;
    for left in (0..count).rev() {
        let mut within = false;
        loop {
            within |= !lines[at].is_empty();
            if at == end {
                if left > 0 {
                    return None;
                }
                break;
            }
            at = if forward { at + 1 } else { at - 1 };
            if within && lines[at].is_empty() {
                break;
            }
        }
    }
    Some(at)
}

/// `ip`, `ap`: the lines of the paragraph line `row` is in, or the empty ones there; `around` with the empty ones after
/// it, or before where none are. As vim counts them.
pub(super) fn paragraphs(
    lines: &[String],
    row: usize,
    around: bool,
    count: usize,
) -> Option<(usize, usize)> {
    let blank = |row: usize| lines[row].trim().is_empty();
    let last = lines.len() - 1;
    let (begins, empty) = (row, blank(row));
    let mut first = begins;
    while first > 0 && blank(first - 1) == empty {
        first -= 1;
    }
    // The next to take, one past what is taken so far.
    let mut next = first;
    let run = |next: &mut usize, of: bool| {
        while *next <= last && blank(*next) == of {
            *next += 1;
        }
    };
    let mut kind = empty;
    for _ in 0..count {
        if next > last {
            return None;
        }
        run(&mut next, kind);
        kind = !kind;
        if around {
            if next > last && empty {
                return None;
            }
            run(&mut next, kind);
            kind = !kind;
        }
    }
    if around && !empty && !blank(next - 1) {
        while first > 0 && blank(first - 1) {
            first -= 1;
        }
    }
    Some((first, next - 1))
}

/// `ge`: the end of the word before the one at `place`, or an empty line; `None` at the text's start.
pub(super) fn before_word(
    lines: &[String],
    place: (usize, usize),
    big: bool,
) -> Option<(usize, usize)> {
    let all = places(lines);
    let empty = |at: usize| lines[all[at].0.0].is_empty();
    let start = all.iter().position(|(at, _)| *at == place)?;
    let kind = |at: usize| class(all[at].1, big);
    let here = kind(start);
    let mut at = start.checked_sub(1)?;
    while here != 0 && kind(at) == here {
        if at == 0 {
            return Some(all[0].0);
        }
        at -= 1;
    }
    while kind(at) == 0 && !empty(at) && at > 0 {
        at -= 1;
    }
    Some(all[at].0)
}

/// What kind of character `c` is, for word motions: 0 space, 1 word (letters, digits, `_`), 2 anything else — in a
/// `big` word anything but space is one kind.
pub(super) fn class(c: char, big: bool) -> u8 {
    if c.is_whitespace() {
        0
    } else if big || c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

/// The first character that is no space.
pub(super) fn first_word(chars: &[char]) -> usize {
    chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0)
}

/// Where one word motion — `w`, `b` or `e` — goes from `place`, onto the next lines and the ones before.
pub(super) fn to_word(
    lines: &[String],
    (row, col): (usize, usize),
    way: char,
    big: bool,
) -> (usize, usize) {
    let line = |row: usize| -> Vec<char> { lines[row].chars().collect() };
    let chars = line(row);
    match way {
        'w' => match next_word(&chars, col, big) {
            Some(at) => (row, at),
            None if row + 1 < lines.len() => (row + 1, first_word(&line(row + 1))),
            None => (row, chars.len()),
        },
        'b' => match previous_word(&chars, col, big) {
            Some(at) => (row, at),
            None if row > 0 => {
                let above = line(row - 1);
                (
                    row - 1,
                    previous_word(&above, above.len(), big).unwrap_or(0),
                )
            }
            None => (row, 0),
        },
        _ => {
            let mut from = col + 1;
            for at in row..lines.len() {
                if let Some(end) = word_end(&line(at), from, big) {
                    return (at, end);
                }
                from = 0;
            }
            let last = lines.len() - 1;
            (last, line(last).len().saturating_sub(1))
        }
    }
}

/// Where an operator over words that went on from line `start` to line `row`, character `col`, ends: before the line
/// break where the last word is the line's last.
pub(super) fn before_line(
    lines: &[String],
    start: usize,
    row: usize,
    col: usize,
) -> (usize, usize) {
    let head: Vec<char> = lines[row].chars().take(col).collect();
    let above = (row - 1).max(start);
    // An empty line counts as a word: the way goes on over it.
    if head.iter().all(|c| c.is_whitespace()) && !lines[above].is_empty() {
        (above, lines[above].chars().count())
    } else {
        (row, col)
    }
}

/// The start of the next word after `col`, on this line.
fn next_word(chars: &[char], col: usize, big: bool) -> Option<usize> {
    let mut at = col;
    let start = class(*chars.get(at)?, big);
    while at < chars.len() && class(chars[at], big) == start && start != 0 {
        at += 1;
    }
    while at < chars.len() && class(chars[at], big) == 0 {
        at += 1;
    }
    (at < chars.len()).then_some(at)
}

/// The start of the word before `col`, on this line.
fn previous_word(chars: &[char], col: usize, big: bool) -> Option<usize> {
    let mut at = col.min(chars.len());
    while at > 0 && class(chars[at - 1], big) == 0 {
        at -= 1;
    }
    let kind = class(*chars.get(at.checked_sub(1)?)?, big);
    while at > 0 && class(chars[at - 1], big) == kind {
        at -= 1;
    }
    Some(at)
}

/// The end of the first word from `from` on, on this line.
fn word_end(chars: &[char], from: usize, big: bool) -> Option<usize> {
    let mut at = from;
    while class(*chars.get(at)?, big) == 0 {
        at += 1;
    }
    let kind = class(chars[at], big);
    while chars
        .get(at + 1)
        .is_some_and(|next| class(*next, big) == kind)
    {
        at += 1;
    }
    Some(at)
}

/// Where `f`, `F`, `t` or `T` — `kind` — goes for `wanted`, the `count`th on this line. `again`: `;` after a `t` that
/// stands right before one goes on to the next.
pub(super) fn find(
    chars: &[char],
    row: usize,
    col: usize,
    (kind, wanted): (char, char),
    count: usize,
    again: bool,
) -> Option<Target> {
    let forward = kind.is_lowercase();
    let short = matches!(kind, 't' | 'T');
    let is = |at: &usize| chars[*at] == wanted;
    let near = usize::from(again && short && count == 1);
    let at = if forward {
        let from = (col + 1).min(chars.len());
        let skips = usize::from(near == 1 && chars.get(from) == Some(&wanted));
        (from + skips..chars.len()).filter(is).nth(count - 1)?
    } else {
        let to = col.min(chars.len());
        let skips = usize::from(near == 1 && to > 0 && chars[to - 1] == wanted);
        (0..to - skips).rev().filter(is).nth(count - 1)?
    };
    let col = match (forward, short) {
        (true, true) => at - 1,
        (false, true) => at + 1,
        _ => at,
    };
    let reach = if forward { Reach::With } else { Reach::Before };
    Some(Target { row, col, reach })
}

/// `iw`, `aw`: the word at `col`, or the space there; `around` with the space after it, or before where none is.
pub(super) fn word_at(
    chars: &[char],
    col: usize,
    around: bool,
    big: bool,
) -> Option<(usize, usize)> {
    if chars.is_empty() {
        return Some((0, 0));
    }
    let kind = class(*chars.get(col)?, big);
    let same = |c: &char| class(*c, big) == kind;
    let start = col - chars[..col].iter().rev().take_while(|c| same(c)).count();
    let end = col + chars[col..].iter().take_while(|c| same(c)).count();
    if !around {
        return Some((start, end));
    }
    let after = &chars[end..];
    if kind == 0 {
        // The space, and the word after it.
        let next = after.first().map(|c| class(*c, big));
        let word = after.iter().take_while(|c| Some(class(**c, big)) == next);
        return Some((start, end + word.count()));
    }
    let blank = |c: &&char| c.is_whitespace();
    match after.iter().take_while(blank).count() {
        0 => {
            let before = chars[..start].iter().rev().take_while(blank).count();
            Some((start - before, end))
        }
        space => Some((start, end + space)),
    }
}

/// `i"`, `a"`: what stands in the quotes around `col`, or in the next ones on the line; a quote after `\` is none.
/// `around` with the space after them, or before where none is.
pub(super) fn quoted(
    chars: &[char],
    col: usize,
    quote: char,
    around: bool,
) -> Option<(usize, usize)> {
    let mut marks = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if chars[at] == '\\' {
            at += 1;
        } else if chars[at] == quote {
            marks.push(at);
        }
        at += 1;
    }
    let mut pairs = marks
        .as_chunks()
        .0
        .iter()
        .map(|[open, close]| (*open, *close));
    let (from, to) = pairs.find(|(_, close)| *close >= col)?;
    if !around {
        return Some((from + 1, to));
    }
    let blank = |c: &&char| c.is_whitespace();
    let after = chars[to + 1..].iter().take_while(blank).count();
    let before = chars[..from].iter().rev().take_while(blank).count();
    Some(if after > 0 {
        (from, to + 1 + after)
    } else {
        (from - before, to + 1)
    })
}

/// The lines between two brackets that each end, or begin, their own: `{` with nothing after it and `}` with nothing
/// before it.
pub(super) fn whole_lines(
    lines: &[String],
    from: (usize, usize),
    to: (usize, usize),
) -> Option<(usize, usize)> {
    let after = lines[from.0].chars().skip(from.1).count();
    let mut before = lines[to.0].chars().take(to.1);
    (to.0 > from.0 && after == 0 && before.all(char::is_whitespace)).then(|| (from.0 + 1, to.0 - 1))
}

/// A part of the text: from its first character up to the one after its last.
pub(super) type Span = ((usize, usize), (usize, usize));

/// `i(`, `a{` …: what stands in the brackets around `place`, over several lines too, or in the next.
pub(super) fn bracketed(
    lines: &[String],
    place: (usize, usize),
    (open, close): (char, char),
    around: bool,
    count: usize,
) -> Option<Span> {
    let all = places(lines);
    let at = all.iter().position(|(at, _)| *at == place)?;
    // The one that opens before `at`, past every pair between.
    let outer = |at: usize| {
        let before = all[..at].iter().rev().map(|(_, c)| *c);
        matching(before, close, open).map(|back| at - back - 1)
    };
    let mut from = if all[at].1 == open {
        at
    } else if let Some(from) = outer(at) {
        from
    } else {
        // Outside of any: the next one.
        at + all[at..].iter().position(|(_, c)| *c == open)?
    };
    for _ in 1..count {
        from = outer(from)?;
    }
    let to = from + 1 + matching(all[from + 1..].iter().map(|(_, c)| *c), open, close)?;
    let after = |at: usize| {
        let ((row, col), _) = all[at];
        (row, col + 1)
    };
    Some(if around {
        (all[from].0, after(to))
    } else {
        (after(from), all[to].0)
    })
}

/// `%`: the bracket that belongs to the one at `place`, or to the first after it on the line.
pub(super) fn pair_at(lines: &[String], place: (usize, usize)) -> Option<Target> {
    const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
    let all = places(lines);
    let start = all.iter().position(|(at, _)| *at == place)?;
    let here = all[start..].iter().take_while(|(at, _)| at.0 == place.0);
    let is = |c: char| PAIRS.iter().any(|(open, close)| c == *open || c == *close);
    let at = start + here.map(|(_, c)| *c).position(is)?;
    let c = all[at].1;
    let (open, close) = *PAIRS
        .iter()
        .find(|(open, close)| c == *open || c == *close)?;
    let to = if c == open {
        at + 1 + matching(all[at + 1..].iter().map(|(_, c)| *c), open, close)?
    } else {
        at - matching(all[..at].iter().rev().map(|(_, c)| *c), close, open)? - 1
    };
    let ((row, col), _) = all[to];
    let reach = Reach::With;
    Some(Target { row, col, reach })
}

/// Every character with where it stands, and each line's end as a line break.
fn places(lines: &[String]) -> Vec<((usize, usize), char)> {
    let line = |(row, line): (usize, &String)| {
        let mut all: Vec<_> = line
            .chars()
            .enumerate()
            .map(|(col, c)| ((row, col), c))
            .collect();
        all.push(((row, all.len()), '\n'));
        all
    };
    lines.iter().enumerate().flat_map(line).collect()
}

/// How far on the `end` is that closes what is open, past every pair of `opens` and `end` between.
fn matching(chars: impl Iterator<Item = char>, opens: char, end: char) -> Option<usize> {
    let mut deep = 0_usize;
    for (at, c) in chars.enumerate() {
        if c == end {
            if deep == 0 {
                return Some(at);
            }
            deep -= 1;
        } else if c == opens {
            deep += 1;
        }
    }
    None
}
