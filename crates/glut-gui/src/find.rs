//! What is looked for in a text, and where it stands there: letter for letter in any case, a space for any room between
//! two words. One function finds what is counted and what is marked — in the panel's list, and in the conversation,
//! whose texts are gone through here as [`crate::steps`] draws them, folded ones too.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use glut_app::finder::{compose, lower};
use glut_app::text::Thinking;
use gpui_kit::*;
use schimmer::parts::{self, ChatPlace, hits_in};
use schimmer::shell::Palette;

use crate::plain::Plains;
use crate::steps::{self, Ids};
use crate::talk::{Call, OWN, Said, Talk};

/// How strongly the ground of a place shows that is not the one the owner is at.
const FOUND_GROUND: f32 = 0.16;
/// How much of a text that is shown for its place alone stands on either side of it, bytes.
const ROUND: usize = 600;

/// The words that are looked for, as they were typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sought(Vec<char>);

impl Sought {
    /// `None` where nothing is looked for.
    pub fn new(words: &str) -> Option<Self> {
        let words: Vec<&str> = words.split_whitespace().collect();
        let words = words.join(" ");
        let mut letters = Vec::new();
        let mut at = 0;
        while let Some((letter, next)) = letter_at(&words, at) {
            letters.push(letter);
            at = next;
        }
        (!letters.is_empty()).then_some(Self(letters))
    }

    /// It in letters, as Schimmer's parts look for it.
    pub fn words(&self) -> String {
        self.0.iter().collect()
    }

    /// Whether it stands nowhere but where `other` does, being longer.
    pub fn narrows(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0)
    }

    /// Where it stands in `text`, in bytes, one after the other.
    pub fn spots(&self, text: &str) -> Vec<Range<usize>> {
        let mut spots = Vec::new();
        let mut from = 0;
        while let Some(at) = self.may_begin(text, from) {
            let Some((_, next)) = letter_at(text, at) else {
                break;
            };
            from = match self.reaches(text, at) {
                Some(end) => {
                    spots.push(at..end);
                    end
                }
                None => next,
            };
        }
        spots
    }

    /// The next place from `from` on that has to be looked at closely: long outputs are mostly plain letters, and those
    /// are told from its first one by the byte.
    fn may_begin(&self, text: &str, from: usize) -> Option<usize> {
        let first = u8::try_from(*self.0.first()?).ok().filter(u8::is_ascii);
        let bytes = text.as_bytes();
        (from..bytes.len()).find(|&at| {
            let byte = bytes[at];
            if !byte.is_ascii() {
                return text.is_char_boundary(at);
            }
            // A mark may follow, and make it another letter.
            let marked = bytes.get(at + 1).is_some_and(|next| !next.is_ascii());
            marked || Some(byte.to_ascii_lowercase()) == first
        })
    }

    /// Where it ends in `text` if it begins at `at`.
    fn reaches(&self, text: &str, mut at: usize) -> Option<usize> {
        for wanted in &self.0 {
            let (letter, next) = letter_at(text, at)?;
            at = next;
            if *wanted == ' ' {
                if !letter.is_whitespace() {
                    return None;
                }
                while let Some((_, next)) =
                    letter_at(text, at).filter(|(letter, _)| letter.is_whitespace())
                {
                    at = next;
                }
            } else if letter != *wanted {
                return None;
            }
        }
        Some(at)
    }
}

/// The letter `text` has at `at`, in lower case and with its marks, and where the next one begins.
fn letter_at(text: &str, at: usize) -> Option<(char, usize)> {
    let mut rest = text[at..].chars();
    let mut letter = rest.next()?;
    let mut next = at + letter.len_utf8();
    for mark in rest.take_while(|mark| !mark.is_ascii()) {
        let Some(both) = compose(letter, mark) else {
            break;
        };
        letter = both;
        next += mark.len_utf8();
    }
    Some((lower(letter), next))
}

/// Where any of the `words` stands in `text`, each looked for by itself, none over another.
pub fn any_of(words: &str, text: &str) -> Vec<Range<usize>> {
    let sought = words.split_whitespace().filter_map(Sought::new);
    let mut spots: Vec<_> = sought.flat_map(|word| word.spots(text)).collect();
    spots.sort_by_key(|spot| (spot.start, std::cmp::Reverse(spot.end)));
    let mut free = 0;
    spots.retain(|spot| {
        let over = spot.start < free;
        free = free.max(spot.end);
        !over
    });
    spots
}

/// A place in the conversation that holds what is looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// What was said where it lies, by its place in the conversation.
    pub said: usize,
    /// The text it lies in, by the id it is drawn under.
    pub text: SharedString,
    /// Which of that text's places it is.
    pub nth: usize,
    /// The rows that have to be open for it to be drawn, the outer one first, and whether each is open by itself.
    pub opens: Vec<(SharedString, bool)>,
}

/// The places in a conversation, from the top down.
#[derive(Debug, Default)]
pub struct Found {
    pub places: Vec<Place>,
    /// Where those of each text stand in it, in bytes.
    texts: HashMap<SharedString, Vec<Range<usize>>>,
}

impl Found {
    /// Where `sought` stands in `talk`, whose texts are drawn under `path` with the thinking as `thinking` has it: in
    /// the owner's words, the model's thinking and answers, Glut's notes, what the steps were called with and what they
    /// gave back. `within`: only in the texts that held something before, for fewer words of the same.
    pub fn in_talk(
        sought: &Sought,
        talk: &Talk,
        path: &str,
        thinking: Thinking,
        within: Option<&Self>,
        plains: &mut Plains,
    ) -> Self {
        let mut looking = Looking {
            sought,
            words: sought.words(),
            thinking,
            within,
            plains,
            said: None,
            opens: Vec::new(),
            found: Self::default(),
        };
        looking.talk(talk, path);
        looking.found
    }
}

/// The conversation being gone through.
struct Looking<'a> {
    sought: &'a Sought,
    words: String,
    thinking: Thinking,
    within: Option<&'a Found>,
    plains: &'a mut Plains,
    /// Which entry of the conversation is at hand, an agent's own ones aside: they lie in it.
    said: Option<usize>,
    /// The rows round the text at hand.
    opens: Vec<(SharedString, bool)>,
    found: Found,
}

impl Looking<'_> {
    /// Whether the text `id` may hold it.
    fn may(&self, id: &str) -> bool {
        self.within
            .is_none_or(|within| within.texts.contains_key(id))
    }

    fn text(&mut self, id: impl Into<SharedString>, text: &str) {
        let id = id.into();
        if self.may(&id) {
            self.spots(id, text);
        }
    }

    /// A text one of Schimmer's parts marks, which finds the places by its own rule.
    fn drawn(&mut self, id: SharedString, text: &str) {
        if self.may(&id) {
            let spots = hits_in(text, &self.words);
            self.found_in(id, spots);
        }
    }

    /// One drawn as Markdown: its words alone, without what makes them bold, a link or a table.
    fn markdown(&mut self, id: SharedString, source: &str) {
        if self.may(&id) {
            let words = self.plains.of(&id, source);
            self.drawn(id, &words);
        }
    }

    fn spots(&mut self, id: SharedString, text: &str) {
        let spots = self.sought.spots(text);
        self.found_in(id, spots);
    }

    fn found_in(&mut self, id: SharedString, spots: Vec<Range<usize>>) {
        if spots.is_empty() {
            return;
        }
        let (said, opens) = (self.said.unwrap_or_default(), &self.opens);
        self.found.places.extend((0..spots.len()).map(|nth| Place {
            said,
            text: id.clone(),
            nth,
            opens: opens.clone(),
        }));
        self.found.texts.insert(id, spots);
    }

    /// Goes through what lies under the row `id`, which is open `by_itself` or not.
    fn under(
        &mut self,
        id: impl Into<SharedString>,
        by_itself: bool,
        inside: impl FnOnce(&mut Self),
    ) {
        self.opens.push((id.into(), by_itself));
        inside(self);
        self.opens.pop();
    }

    fn talk(&mut self, talk: &Talk, path: &str) {
        let mut ids = Ids::new(path);
        let around = self.said;
        for (index, said) in talk.said.iter().enumerate() {
            self.said = around.or(Some(index));
            let id = ids.entry(index);
            match said {
                Said::Mine { text, .. } => self.drawn(steps::words_of(&id), text),
                Said::Letter(letter) => {
                    self.under(
                        id.clone(),
                        !steps::is_long_letter(&letter.text),
                        |looking| {
                            looking.markdown(steps::words_of(&id), &letter.text);
                        },
                    );
                }
                Said::Own { call, .. } => self.step(call, &id),
                Said::Thinking { text, .. } => {
                    if self.thinking != Thinking::Off {
                        self.under(id.clone(), self.thinking == Thinking::Open, |looking| {
                            looking.text(steps::thought_of(&id), text.trim());
                        });
                    }
                }
                Said::Answer { text, calls } => {
                    if !text.trim().is_empty() {
                        self.markdown(steps::words_of(&id), text);
                    }
                    for (call, id) in ids.steps(calls) {
                        self.step(call, &id);
                    }
                }
                Said::Note { text, .. } => self.text(id, text),
                // A list is there to pick from, and has a field of its own to look for more.
                Said::List(_) => {}
            }
        }
        self.said = around;
    }

    fn step(&mut self, call: &Call, id: &SharedString) {
        // What a row cannot hold stands whole under it. Of the two the fuller one is gone through, which may be another
        // than for the words before.
        let (target, whole) = (steps::target_of(id), steps::asked_of(id));
        let may = self.may(&target) || self.may(&whole);
        let asked =
            call.asked.as_deref().filter(|_| may).filter(|asked| {
                self.sought.spots(asked).len() > self.sought.spots(&call.target).len()
            });
        if may && asked.is_none() {
            self.spots(target, &call.target);
        }
        if let Some(refused) = &call.refused {
            self.text(steps::said_of(id, 0), refused);
        }
        self.under(id.clone(), call.name == OWN, |looking| {
            if let Some(asked) = asked {
                looking.spots(whole, asked);
            }
            looking.text(steps::called_of(id), &call.called);
            if let Some(inner) = &call.inner {
                looking.talk(inner, id);
            }
            let (output, shown) = (steps::output_of(id), call.output.trim_end());
            // A subagent answers as a model does.
            let look = |looking: &mut Self| {
                if call.inner.is_some() {
                    looking.markdown(output.clone(), shown);
                } else {
                    looking.text(output.clone(), shown);
                }
            };
            if steps::is_long(shown) {
                // In an area of its own it would be out of sight.
                looking.under(steps::whole_of(&output), false, look);
            } else {
                look(looking);
            }
        });
    }
}

/// Where a search was closed, in a text that is only shown for what was found in it: the lines round it stay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    text: SharedString,
    spot: Range<usize>,
}

impl Found {
    /// `place`, to be kept beyond the search.
    pub fn left_at(&self, place: &Place) -> Option<Left> {
        let spot = self.texts.get(&place.text)?.get(place.nth)?.clone();
        Some(Left {
            text: place.text.clone(),
            spot,
        })
    }
}

impl Left {
    /// The lines round it in the text drawn under `id`, which says `text` now, where that is the one it lies in.
    pub fn round(&self, id: &str, text: &str) -> Option<String> {
        let here = self.text == id && text.get(self.spot.clone()).is_some();
        here.then(|| lines_round(text, &self.spot).0)
    }

    /// Whether it lies in the text drawn under `id`.
    pub fn is_in(&self, id: &str) -> bool {
        self.text == id
    }
}

/// The lines of `text` round `spot`, which part of it they are, and by how much a place in it moved to the right.
fn lines_round(text: &str, spot: &Range<usize>) -> (String, Range<usize>, usize) {
    let mut from = spot.start.saturating_sub(ROUND);
    while !text.is_char_boundary(from) {
        from -= 1;
    }
    let mut until = (spot.end + ROUND).min(text.len());
    while !text.is_char_boundary(until) {
        until += 1;
    }
    // Whole lines, where there are some.
    if from > 0 {
        from += text[from..spot.start].find('\n').map_or(0, |at| at + 1);
    }
    if until < text.len() {
        until = spot.end
            + text[spot.end..until]
                .rfind('\n')
                .unwrap_or(until - spot.end);
    }
    let before = if from > 0 { "…\n" } else { "" };
    let after = if until < text.len() { "\n…" } else { "" };
    let shown = format!("{before}{}{after}", &text[from..until]);
    (shown, from..until, before.len())
}

/// What the conversation is drawn with while something is looked for in it.
pub struct Marked<'a> {
    pub found: &'a Found,
    /// The words, as Schimmer's parts look for them.
    pub words: SharedString,
    /// The place the owner is at.
    pub at: Option<&'a Place>,
    /// It is to be brought into sight, once, in this conversation.
    pub jumps: &'a Rc<Cell<bool>>,
    pub reader: &'a ChatPlace,
}

/// The places in one text.
pub struct Spots<'a> {
    spots: Cow<'a, [Range<usize>]>,
    /// Which of them the owner is at.
    at: Option<usize>,
    marked: &'a Marked<'a>,
}

impl<'a> Marked<'a> {
    /// Those in the text drawn under `id`, which says `text` now.
    pub fn of(&'a self, id: &str, text: &str) -> Option<Spots<'a>> {
        // It may have changed since it was looked through: words still come.
        self.about(id).filter(|found| {
            let mut spots = found.spots.iter();
            spots.all(|spot| text.get(spot.clone()).is_some())
        })
    }

    /// Those in the text drawn under `id`, whatever it says now: a Markdown's are counted in its words alone.
    pub fn about(&'a self, id: &str) -> Option<Spots<'a>> {
        let spots = self.found.texts.get(id)?;
        Some(Spots {
            spots: Cow::Borrowed(spots),
            at: self.at.filter(|at| at.text == id).map(|at| at.nth),
            marked: self,
        })
    }
}

impl Spots<'_> {
    /// What Schimmer's parts mark them by, and what brings the one the owner is at into sight.
    pub fn sought(&self) -> parts::Sought {
        let sought = parts::Sought::new(self.marked.words.clone());
        let Some(at) = self.at else {
            return sought;
        };
        let (jumps, reader) = (Rc::clone(self.marked.jumps), self.marked.reader.clone());
        sought.current(at).on_place(move |place, window, cx| {
            if jumps.replace(false) {
                reader.into_sight(place, window, cx);
            }
        })
    }

    /// The lines of `text` round the place the owner is at — round the first where they are at none —, and the places
    /// in them: for a text that is only shown for what was found in it.
    pub fn round(self, text: &str) -> (String, Self) {
        let nth = self.at.unwrap_or_default();
        let Some(spot) = self.spots.get(nth).cloned() else {
            return (String::new(), self);
        };
        let (shown, part, ahead) = lines_round(text, &spot);
        let inside = |other: &&Range<usize>| other.start >= part.start && other.end <= part.end;
        let first = self.spots.iter().take_while(|spot| !inside(spot)).count();
        let spots = self.spots.iter().filter(inside).map(|spot| {
            let moved = |at: usize| at - part.start + ahead;
            moved(spot.start)..moved(spot.end)
        });
        let round = Spots {
            spots: spots.collect(),
            at: self.at.map(|at| at - first),
            marked: self.marked,
        };
        (shown, round)
    }

    /// `text` with each of them marked, and what brings the one the owner is at into sight.
    pub fn mark(&self, text: SharedString, palette: &Palette) -> AnyElement {
        let looks = self.spots.iter().enumerate().map(|(nth, spot)| {
            let look = if self.at == Some(nth) {
                HighlightStyle {
                    color: Some(palette.chosen_ink),
                    background_color: Some(palette.chosen),
                    ..HighlightStyle::default()
                }
            } else {
                HighlightStyle {
                    background_color: Some(palette.ink.opacity(FOUND_GROUND)),
                    ..HighlightStyle::default()
                }
            };
            (spot.clone(), look)
        });
        let styled = StyledText::new(text).with_highlights(looks);
        let Some(spot) = self.at.and_then(|at| self.spots.get(at)) else {
            return styled.into_any_element();
        };
        let (layout, from) = (styled.layout().clone(), spot.start);
        let (jumps, reader) = (Rc::clone(self.marked.jumps), self.marked.reader.clone());
        // Laid out after the text beside it, whose lines are this frame's.
        let jump = canvas(
            move |bounds, window, cx| {
                if !jumps.replace(false) {
                    return;
                }
                let line = layout.position_for_index(from).map(|at| {
                    let line = size(bounds.size.width, layout.line_height());
                    Bounds::new(point(bounds.left(), at.y), line)
                });
                reader.into_sight(line.unwrap_or(bounds), window, cx);
            },
            |_, (), _, _| {},
        );
        div()
            .relative()
            .child(styled)
            .child(div().absolute().inset_0().child(jump.size_full()))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use glut::Event;
    use glut_app::text::Thinking;

    use super::{Found, Sought, any_of};
    use crate::plain::Plains;
    use crate::talk::Talk;

    fn found<'a>(words: &str, text: &'a str) -> Vec<&'a str> {
        let spots = Sought::new(words).expect("words").spots(text);
        spots.into_iter().map(|spot| &text[spot]).collect()
    }

    #[test]
    fn words_are_found_in_any_case_and_over_any_room_between_them() {
        assert_eq!(
            found("the retry", "The Retry; the\n   retry. thereTry"),
            ["The Retry", "the\n   retry"]
        );
        assert_eq!(found("ärger", "Ärger über ÄRGER"), ["Ärger", "ÄRGER"]);
        assert_eq!(found("aa", "aaaaa"), ["aa", "aa"], "one after the other");
        assert_eq!(found("a b", "a "), Vec::<&str>::new());
        assert_eq!(found(" end ", "the end"), ["end"]);
        // A letter whose small one is longer keeps its own place.
        assert_eq!(found("x", "İİx"), ["x"]);
        assert!(Sought::new(" \n").is_none());
        // Marks written apart are the letter's, and no mark is found without it.
        assert_eq!(found("zürich", "in Zu\u{308}rich"), ["Zu\u{308}rich"]);
        assert_eq!(found("Zu\u{308}", "Zürich"), ["Zü"]);
        assert_eq!(found("u", "u\u{308} u"), ["u"]);
        assert_eq!(found("が", "か\u{3099}"), ["か\u{3099}"]);
        assert_eq!(found("重试", "先重试 重试"), ["重试", "重试"]);
    }

    #[test]
    fn typed_on_only_what_held_the_words_before_is_gone_through_and_nothing_is_lost() {
        let mut talk = Talk::default();
        let long = format!(r#"{{"command":"echo {} needles need"}}"#, "x ".repeat(80));
        talk.event(&Event::tool_call(1, "a", "bash", &long));
        talk.event(&Event::tool_call(
            1,
            "b",
            "write_file",
            r#"{"path":"n.rs","content":"a need\nb"}"#,
        ));
        talk.event(&Event::AssistantText {
            turn: 1,
            text: "**need**les and nee".into(),
        });
        talk.note("straw");
        let mut plains = Plains::default();
        let mut look = |words: &str, within: Option<&Found>| {
            let sought = Sought::new(words).expect("words");
            Found::in_talk(&sought, &talk, "s", Thinking::Folded, within, &mut plains)
        };
        let mut before = look("n", None);
        for words in ["ne", "nee", "need", "needl", "needles"] {
            let (narrowed, whole) = (look(words, Some(&before)), look(words, None));
            assert_eq!(narrowed.places, whole.places, "{words}");
            assert!(!whole.places.is_empty());
            before = narrowed;
        }
        assert!(
            Sought::new("nee")
                .zip(Sought::new("ne"))
                .is_some_and(|(now, was)| now.narrows(&was))
        );
        // What a file was written with is found under the step that wrote it.
        let written = look("a need", None).places;
        assert_eq!(written.len(), 1);
        assert!(written[0].text.ends_with("/called") && written[0].opens.len() == 1);
    }

    #[test]
    fn each_word_is_marked_by_itself_and_none_twice() {
        let text = "Retry the retrying upload";
        let marked = |words| -> Vec<&str> {
            any_of(words, text)
                .into_iter()
                .map(|spot| &text[spot])
                .collect()
        };
        assert_eq!(marked("upload retry"), ["Retry", "retry", "upload"]);
        assert_eq!(marked("retry retrying try"), ["Retry", "retrying"]);
        assert!(marked("").is_empty());
    }

    #[test]
    fn a_conversation_is_gone_through_from_the_top_with_the_rows_round_each_place() {
        let mut talk = Talk::default();
        let mut told = |event: Event| talk.event(&event);
        told(Event::ReasoningDelta {
            turn: 1,
            text: "a needle?".into(),
        });
        told(Event::tool_call(
            1,
            "c",
            "task",
            r#"{"description":"needle"}"#,
        ));
        for event in [
            Event::tool_call(1, "in", "bash", r#"{"command":"find needle"}"#),
            Event::tool_result(1, "in", "bash", true, "needle needle"),
        ] {
            told(Event::Sub {
                depth: 1,
                task: Some("c".into()),
                event: Box::new(event),
            });
        }
        // Twice the same id: a provider without its own.
        told(Event::tool_call(2, "c", "bash", r#"{"command":"ls"}"#));
        told(Event::tool_result(
            2,
            "c",
            "bash",
            true,
            &"needle\n".repeat(16),
        ));
        talk.note("no more needles");
        let sought = Sought::new("needle").expect("words");
        let found = |thinking| {
            let found = Found::in_talk(&sought, &talk, "s", thinking, None, &mut Plains::default());
            let places = found.places.into_iter().map(|place| {
                let opens: Vec<String> = place
                    .opens
                    .iter()
                    .map(|(id, by_itself)| format!("{id}:{by_itself}"))
                    .collect();
                (place.text.to_string(), place.nth, opens.join(" "))
            });
            places.collect::<Vec<_>>()
        };
        let place = |text: &str, nth, opens: &str| (text.to_owned(), nth, opens.to_owned());
        let all = found(Thinking::Folded);
        assert_eq!(
            all[..5],
            [
                place("s/0/thought", 0, "s/0:false"),
                place("s/call/c/1/target", 0, ""),
                place("s/call/c/1/call/in/1/target", 0, "s/call/c/1:false"),
                place(
                    "s/call/c/1/call/in/1/output",
                    0,
                    "s/call/c/1:false s/call/c/1/call/in/1:false"
                ),
                place(
                    "s/call/c/1/call/in/1/output",
                    1,
                    "s/call/c/1:false s/call/c/1/call/in/1:false"
                ),
            ]
        );
        // A long result is shown in full.
        assert_eq!(
            all[5],
            place(
                "s/call/c/2/output",
                0,
                "s/call/c/2:false s/call/c/2/output/whole:false"
            )
        );
        assert_eq!(all.len(), 5 + 16 + 1);
        assert_eq!(found(Thinking::Open)[0].2, "s/0:true");
        assert_eq!(found(Thinking::Off).len(), all.len() - 1);
    }
}
