//! The section of what Glut keeps on the disk (T82, the terminal's `/clean`): how much it is and what of it can go, how
//! long each kind is kept, and what no term takes away. What is chosen here the window does ([`AskedStorage`]).

use chrono::Utc;
use glut::clean::{KINDS, Keep, Tally};
use glut_app::clean::Report;
use glut_app::text;
use gpui_kit::*;
use schimmer::parts::{Card, Divider, Key, Notice, NoticeTone, Picker, SettingRow};

use super::{Said, Section, SettingsPage};
use crate::panel::reveal_text;
use crate::plans::time_said;
use crate::texts::{fill, t};

/// The terms the page offers, days; one set by a command stands among them.
const TERMS: [u32; 7] = [7, 14, 30, 60, 90, 180, 365];
/// What no term takes away, in the page's order; what else is there is counted under `other`.
const STAYS: [&str; 10] = [
    "images",
    "documents",
    "exports",
    "plugins",
    "worktrees",
    "messages",
    "arena",
    "quarantine",
    "spending",
    "other",
];
/// Those of them whose folder the owner looks into: only they can delete what lies there.
pub const OWNERS: [&str; 2] = ["exports", "quarantine"];

/// What the owner wants of what Glut keeps; a kind is one of `glut_app::clean::ITEMS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedStorage {
    /// It came in sight: it is counted anew.
    Storage,
    Clean,
    /// This kind is kept for so many days.
    Keep(&'static str, u32),
    /// The usual terms in place of those that cannot be read.
    Anew,
    /// The folder of one of [`OWNERS`].
    Reveal(&'static str),
}

impl EventEmitter<AskedStorage> for SettingsPage {}

/// What Glut keeps, as it was counted last.
#[derive(Default)]
pub(super) struct Kept {
    counted: Option<Result<(Keep, Report), String>>,
    /// The terms changed: what can go by them is being counted.
    counting: bool,
    /// A pass is under way.
    cleaning: bool,
    said: Option<Said>,
}

impl SettingsPage {
    /// What there is, by the owner's terms; or why those cannot be read.
    pub fn know_storage(
        &mut self,
        counted: Result<(Keep, Report), String>,
        cx: &mut Context<Self>,
    ) {
        self.kept.counted = Some(counted);
        self.kept.counting = false;
        cx.notify();
    }

    /// What can go is counted by other terms, `keep` where they are known: until then nothing is cleaned by what
    /// stands here.
    pub fn counts_storage(&mut self, keep: Option<Keep>, cx: &mut Context<Self>) {
        self.kept.counting = true;
        if let (Some(keep), Some(Ok((shown, _)))) = (keep, &mut self.kept.counted) {
            *shown = keep;
        }
        cx.notify();
    }

    /// A pass began, or it ended with this.
    pub fn cleans(&mut self, came: Option<Said>, cx: &mut Context<Self>) {
        self.kept.cleaning = came.is_none();
        self.kept.said = came;
        cx.notify();
    }

    /// Why something else could not be done.
    pub fn storage_failed(&mut self, reason: Option<String>, cx: &mut Context<Self>) {
        self.kept.said = reason.map(Said::Wrong);
        cx.notify();
    }

    pub fn show_storage(&mut self, cx: &mut Context<Self>) {
        self.section = Section::Storage;
        cx.notify();
    }

    pub fn storage_in_sight(&self) -> bool {
        self.section == Section::Storage
    }

    /// The terms and what can go, as the page has them.
    #[cfg(test)]
    pub fn storage(&self) -> Option<Result<(Keep, u64), String>> {
        let counted = self.kept.counted.clone()?;
        Some(counted.map(|(keep, now)| (keep, now.freeable_bytes)))
    }

    /// What came of the last pass.
    #[cfg(test)]
    pub fn said_of_storage(&self) -> Option<Said> {
        self.kept.said.clone()
    }

    pub(super) fn storage_cards(&self, cx: &mut Context<Self>) -> Vec<Card> {
        let texts = t();
        let card = Card::new().title(Section::Storage.name());
        let (keep, report) = match &self.kept.counted {
            None => return vec![card.child(SettingRow::new(texts.storage_counting))],
            Some(Err(reason)) => {
                let notice =
                    Notice::new("storage-unread", NoticeTone::Danger, texts.storage_unread)
                        .text(text::sentence(&text::clean(reason)));
                let anew = Key::new("storage-anew", texts.storage_anew)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(AskedStorage::Anew)));
                // Under its words, not beside them: a small window leaves both no room there.
                let card = card.child(notice).child(div().child(anew));
                return vec![card.children(self.storage_said(cx))];
            }
            Some(Ok((keep, report))) => (keep, report),
        };
        let mut cards = vec![
            card.child(self.total_row(report, cx))
                .children(self.storage_said(cx)),
        ];
        let mut terms = Card::new().title(texts.storage_terms);
        for (at, kind) in KINDS.into_iter().enumerate() {
            let Some(days) = keep.days(kind) else {
                continue;
            };
            if at > 0 {
                terms = terms.child(Divider::new());
            }
            terms = terms.child(self.term_row(kind, days, tally(report, kind), cx));
        }
        cards.push(terms);
        let is_there = |kind| tally(report, kind).is_some_and(|tally| tally.bytes > 0);
        if STAYS.into_iter().any(is_there) {
            cards.push(Self::stays_card(report, cx));
        }
        cards
    }

    /// How much it is, what of it can go, and the key that has it go.
    fn total_row(&self, report: &Report, cx: &mut Context<Self>) -> SettingRow {
        let texts = t();
        let goes = if self.kept.counting {
            texts.storage_counting.to_owned()
        } else if report.freeable_bytes > 0 {
            let goes = sized(report.freeable_bytes);
            fill(texts.storage_can_go, &[("size", &goes)])
        } else {
            texts.storage_none_goes.to_owned()
        };
        let last = report.last_run.map_or_else(
            || texts.storage_never.to_owned(),
            |last| {
                let when = time_said(last, Utc::now());
                fill(texts.storage_daily, &[("when", &when)])
            },
        );
        let label = if self.kept.cleaning {
            texts.storage_cleaning
        } else {
            texts.storage_clean
        };
        let clean = Key::new("storage-clean", label)
            .disabled(self.kept.cleaning || self.kept.counting || report.freeable_bytes == 0)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(AskedStorage::Clean)));
        let total = fill(texts.storage_total, &[("size", &sized(report.total_bytes))]);
        SettingRow::new(total)
            .detail(format!("{goes}\n{last}"))
            .control(clean)
    }

    /// A kind the owner sets a term for.
    fn term_row(
        &self,
        kind: &'static str,
        days: u32,
        tally: Option<&Tally>,
        cx: &mut Context<Self>,
    ) -> SettingRow {
        let (name, about) = named(kind);
        let page = cx.entity().downgrade();
        let terms = terms_with(days);
        let picker = Picker::new(
            SharedString::from(format!("storage-{kind}")),
            fill(t().storage_term_of, &[("name", &name)]),
            terms.iter().map(|days| days_said(*days)),
        )
        .width(self.control_width(cx))
        .chosen(terms.iter().position(|term| *term == days))
        .on_pick(move |at, _, cx| {
            if let Some(days) = terms.get(at).copied() {
                page.update(cx, |_, cx| cx.emit(AskedStorage::Keep(kind, days)))
                    .ok();
            }
        });
        SettingRow::new(name)
            .detail(format!("{about}\n{}", takes(tally)))
            .control(picker)
    }

    /// What no term takes away, as far as there is some.
    fn stays_card(report: &Report, cx: &mut Context<Self>) -> Card {
        let mut card = Card::new().title(t().storage_keeps);
        let mut first = true;
        for kind in STAYS {
            let Some(tally) = tally(report, kind).filter(|tally| tally.bytes > 0) else {
                continue;
            };
            if !std::mem::take(&mut first) {
                card = card.child(Divider::new());
            }
            let (name, about) = named(kind);
            let row = SettingRow::new(name).detail(format!("{about}\n{}", takes(Some(tally))));
            card =
                card.child(if OWNERS.contains(&kind) {
                    let id = SharedString::from(format!("storage-reveal-{kind}"));
                    row.control(Key::new(id, reveal_text()).small().on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(AskedStorage::Reveal(kind))),
                    ))
                } else {
                    row
                });
        }
        card
    }

    /// What came of the last pass, to be closed once it is read.
    fn storage_said(&self, cx: &mut Context<Self>) -> Option<Notice> {
        let (tone, words) = match self.kept.said.as_ref()? {
            Said::Trying => return None,
            Said::Well(words) => (NoticeTone::Success, words),
            Said::Heed(words) => (NoticeTone::Warning, words),
            Said::Wrong(words) => (NoticeTone::Danger, words),
        };
        let close = cx.listener(|page, _: &ClickEvent, _, cx| page.storage_failed(None, cx));
        Some(Notice::new("storage-said", tone, words.clone()).closable(t().close, close))
    }
}

/// What was counted of `kind`.
fn tally<'a>(report: &'a Report, kind: &str) -> Option<&'a Tally> {
    report.items.iter().find(|item| item.name == kind)
}

/// A kind's name, and what it is.
fn named(kind: &str) -> (&'static str, &'static str) {
    let texts = t();
    match kind {
        "snapshots" => (texts.storage_snapshots, texts.storage_snapshots_about),
        "journals" => (texts.storage_journals, texts.storage_journals_about),
        "sessions" => (texts.storage_sessions, texts.storage_sessions_about),
        "results" => (texts.storage_results, texts.storage_results_about),
        "lean" => (texts.storage_lean, texts.storage_lean_about),
        "images" => (texts.storage_images, texts.storage_images_about),
        "documents" => (texts.storage_documents, texts.storage_documents_about),
        "exports" => (texts.storage_exports, texts.storage_exports_about),
        "quarantine" => (texts.storage_quarantine, texts.storage_quarantine_about),
        "arena" => (texts.storage_arena, texts.storage_arena_about),
        "spending" => (texts.storage_spending, texts.storage_spending_about),
        "plugins" => (texts.plugins_title, texts.storage_plugins_about),
        "worktrees" => (texts.storage_trees, texts.storage_trees_about),
        "messages" => (texts.storage_messages, texts.storage_messages_about),
        _ => (texts.storage_other, texts.storage_other_about),
    }
}

/// How much a kind takes, and how much of it can go.
fn takes(tally: Option<&Tally>) -> String {
    let Some(tally) = tally.filter(|tally| tally.bytes > 0) else {
        return t().storage_empty.to_owned();
    };
    let size = sized(tally.bytes);
    // They are small and gone for good: how many counts.
    if tally.name == "sessions" && tally.count > 0 {
        let facts: [(&str, &dyn std::fmt::Display); 3] = [
            ("count", &tally.count),
            ("size", &size),
            ("n", &tally.freeable_count),
        ];
        return fill(t().storage_sessions_of, &facts);
    }
    if tally.freeable_bytes == 0 {
        return size;
    }
    let goes = sized(tally.freeable_bytes);
    fill(t().storage_of, &[("size", &size), ("goes", &goes)])
}

/// The terms to choose from, the one of `days` among them.
fn terms_with(days: u32) -> Vec<u32> {
    let mut terms = TERMS.to_vec();
    if let Err(at) = terms.binary_search(&days) {
        terms.insert(at, days);
    }
    terms
}

pub fn days_said(days: u32) -> String {
    match days {
        1 => t().storage_day.to_owned(),
        days => fill(t().storage_days, &[("n", &days)]),
    }
}

/// Bytes as the owner's system writes numbers: "1,4 GB". What there is never reads as nothing.
#[expect(clippy::cast_precision_loss, reason = "said with two digits")]
pub fn sized(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["kB", "MB", "GB", "TB"];
    let mut value = bytes as f64 / 1000.;
    let mut unit = 0;
    while value >= 999.5 && unit + 1 < UNITS.len() {
        value /= 1000.;
        unit += 1;
    }
    if bytes > 0 {
        value = value.max(if unit == 0 { 1. } else { 0. });
    }
    let digits = usize::from(unit > 0 && value < 9.95);
    let number = schimmer::formats::current().number(value, digits);
    format!("{number}\u{a0}{}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use glut::clean::KINDS;
    use glut_app::clean::ITEMS;

    use super::{OWNERS, STAYS, named, sized, terms_with};
    use crate::texts::t;

    #[test]
    fn every_kind_glut_counts_has_its_place_and_its_name() {
        for kind in ITEMS {
            // A few bytes: which version's news were seen.
            let placed = KINDS.contains(&kind) || STAYS.contains(&kind) || kind == "version";
            assert!(placed, "{kind} stands nowhere");
            let other = kind == "other" || kind == "version";
            assert_eq!(named(kind).0 == t().storage_other, other, "{kind}");
        }
        assert!(OWNERS.iter().all(|kind| STAYS.contains(kind)));
    }

    #[test]
    fn a_term_set_by_a_command_stands_among_the_others() {
        assert_eq!(terms_with(30), [7, 14, 30, 60, 90, 180, 365]);
        assert_eq!(terms_with(45), [7, 14, 30, 45, 60, 90, 180, 365]);
        assert_eq!(terms_with(3650).last(), Some(&3650));
    }

    #[test]
    fn a_size_has_two_digits_and_something_is_never_nothing() {
        let said = |bytes| sized(bytes).replace(['\u{a0}', ',', '.'], " ");
        assert_eq!(said(0), "0 kB");
        assert_eq!(said(12), "1 kB");
        assert_eq!(said(48_200), "48 kB");
        assert_eq!(said(999_700), "1 0 MB");
        assert_eq!(said(1_440_000_000), "1 4 GB");
        assert_eq!(said(62_000_000_000), "62 GB");
    }
}
