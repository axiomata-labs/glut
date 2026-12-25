//! What a setting's command offers without a word (`/links`, `/motion`, …): the words it takes, each with what it does
//! as its manual page writes it — one text for both, in the owner's language —, the ones in force marked.

use crate::picker::{Item, Pick, Picker};

/// A word a command takes, and what it does.
type Word = (String, String);

/// The words `/name` takes, in its manual page's order: `/links plain — …`; `/notify tiles on|off — …` is two.
fn words(name: &str) -> Vec<Word> {
    words_of(name, crate::manual::page(name))
}

/// The words of the manual page `page` of `/name`.
fn words_of(name: &str, page: &str) -> Vec<Word> {
    let command = format!("/{name} ");
    let mut words = Vec::new();
    for line in page.lines() {
        let Some((usage, what)) = line
            .strip_prefix(&command)
            .and_then(|line| line.split_once(" — "))
        else {
            continue;
        };
        let (before, last) = usage.rsplit_once(' ').unwrap_or(("", usage));
        for each in last.split('|') {
            let word = format!("{before} {each}");
            words.push((word.trim().to_owned(), what.replace('`', "")));
        }
    }
    words
}

/// The words `/name` takes as a slip hears them: `on · off`.
pub fn known(name: &str) -> String {
    joined(words(name))
}

fn joined(words: Vec<Word>) -> String {
    let words: Vec<String> = words.into_iter().map(|(word, _)| word).collect();
    words.join(" · ")
}

/// The list `/name` opens. `now`: the words in force, each with what else there is to say of it.
pub fn picker(name: &str, now: &[(String, Option<String>)]) -> Picker {
    let words = words(name);
    let widest = words.iter().map(|(word, _)| word.chars().count()).max();
    let widest = widest.unwrap_or_default();
    let mut current = None;
    let items = words
        .into_iter()
        .map(|(word, what)| {
            // A word with a blank to fill (`after <s>`) goes into the input for the owner to finish.
            let pick = match word.split_once('<') {
                Some((before, _)) => Pick::Input(format!("/{name} {before}")),
                None => Pick::Command(format!("{name} {word}")),
            };
            let detail = match now.iter().find(|(is, _)| *is == word) {
                Some((_, aside)) => {
                    current.get_or_insert_with(|| pick.clone());
                    let aside = aside.as_deref().map(|aside| format!(" ({aside})"));
                    format!(
                        "{}{} · {what}",
                        tr!(language_now),
                        aside.unwrap_or_default()
                    )
                }
                None => what,
            };
            Item::plain(format!("{word:<widest$}"), detail, pick)
        })
        .collect();
    let about = crate::commands::COMMANDS
        .iter()
        .find(|command| command.name == name)
        .map_or("", |command| command.short());
    Picker::new(format!("/{name} · {about}"), items, current.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every language's page names the words its command takes, or the list would lack one there.
    #[test]
    fn each_settings_page_names_its_words_in_every_language() {
        let expected = [
            ("vim", "on · off"),
            ("thinking", "off · folded · open"),
            ("footer", "powerline · plain"),
            ("cache", "ping · 1h · off · compact on · compact off"),
            ("motion", "full · calm · off"),
            ("links", "clickable · plain"),
            ("images", "inline · blocks · off"),
            ("nudge", "on · off"),
            ("suggest", "on · off"),
            ("reader", "on · off"),
        ];
        for lang in glut::lang::Lang::ALL {
            let known = |name| joined(words_of(name, crate::manual::page_in(lang, name)));
            for (name, words) in expected {
                assert_eq!(known(name), words, "{} /{name}", lang.code());
            }
            let notify = known("notify");
            assert!(
                notify.starts_with("on · asks · off · system · after <")
                    && notify.ends_with("> · tiles on · tiles off"),
                "{}: {notify}",
                lang.code()
            );
        }
    }

    #[test]
    fn the_word_in_force_is_marked_and_one_with_a_blank_goes_into_the_input() {
        let now = [
            ("asks".to_owned(), None),
            ("after <s>".to_owned(), Some("10".to_owned())),
        ];
        let picker = picker("notify", &now);
        let items = picker.shown();
        assert_eq!(
            items[picker.selected].pick,
            Pick::Command("notify asks".into())
        );
        assert!(items[1].detail.starts_with("now · "));
        let after = items.iter().find(|item| item.label.starts_with("after"));
        let after = after.expect("a turn's end after so many seconds");
        assert_eq!(after.pick, Pick::Input("/notify after ".into()));
        assert!(after.detail.starts_with("now (10) · "), "{}", after.detail);
    }
}
