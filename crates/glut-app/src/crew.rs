//! Every agent at a glance, the same on every surface: who waits for the owner, then who works, then who is done, each
//! with its subagents under it and with what they cost.

/// How an agent stands, in the order the owner reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stands {
    /// It asks, or holds something only the owner's word lets go on.
    Waits,
    Works,
    /// Done, or free for the next task.
    Rests,
}

impl Stands {
    pub const ALL: [Self; 3] = [Self::Waits, Self::Works, Self::Rests];
}

/// An agent as the overview shows it. Its words are a model's or another window's: whoever draws them cleans them.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<At> {
    /// How the surface finds it again: never a row's number, for the rows change their order.
    pub at: At,
    pub name: String,
    pub stands: Stands,
    /// What it does now, asks, or said last.
    pub doing: String,
    pub model: String,
    /// What it cost so far, its subagents included; `None` where nobody knows.
    pub cost: Option<f64>,
    /// Its subagents.
    pub under: Vec<Entry<At>>,
}

impl<At> Entry<At> {
    /// How the most pressing of it and its subagents stands: a session whose subagent asks waits for the owner, too.
    pub fn presses(&self) -> Stands {
        let under = self.under.iter().map(Self::presses);
        under.fold(self.stands, Stands::min)
    }
}

/// What all agents cost together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Total {
    pub usd: f64,
    /// Nobody knows what some of them cost: it is at least this much.
    pub at_least: bool,
}

/// Puts `entries` and what is under them in the owner's order. Those that stand alike keep their places, so no row moves
/// without a reason.
pub fn sort<At>(entries: &mut [Entry<At>]) {
    for entry in entries.iter_mut() {
        sort(&mut entry.under);
    }
    entries.sort_by_key(Entry::presses);
}

/// The sorted `entries` with how deep each stands, as rows.
pub fn rows<At>(entries: &[Entry<At>]) -> Vec<(usize, &Entry<At>)> {
    fn add<'a, At>(entries: &'a [Entry<At>], depth: usize, rows: &mut Vec<(usize, &'a Entry<At>)>) {
        for entry in entries {
            rows.push((depth, entry));
            add(&entry.under, depth + 1, rows);
        }
    }
    let mut all = Vec::new();
    add(entries, 0, &mut all);
    all
}

/// What `entries` cost together: a subagent's share is in its session's already. `None` where nothing is known.
pub fn total<At>(entries: &[Entry<At>]) -> Option<Total> {
    let known: Vec<f64> = entries.iter().filter_map(|entry| entry.cost).collect();
    (!known.is_empty()).then(|| Total {
        usd: known.iter().sum(),
        at_least: known.len() < entries.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(name: &str, stands: Stands, cost: Option<f64>, under: Vec<Entry<u8>>) -> Entry<u8> {
        Entry {
            at: 0,
            name: name.into(),
            stands,
            doing: String::new(),
            model: String::new(),
            cost,
            under,
        }
    }

    #[test]
    fn who_waits_stands_first_and_a_session_as_its_most_pressing_subagent() {
        use Stands::{Rests, Waits, Works};
        let mut all = vec![
            one("done", Rests, None, vec![]),
            one("builds", Works, None, vec![]),
            one(
                "leads",
                Works,
                None,
                vec![
                    one("read", Rests, None, vec![]),
                    one("looks", Works, None, vec![]),
                    one("asks", Waits, None, vec![]),
                ],
            ),
            one("tests", Works, None, vec![]),
            one("asks too", Waits, None, vec![]),
        ];
        sort(&mut all);
        let shown: Vec<_> = rows(&all)
            .iter()
            .map(|(d, e)| (*d, e.name.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (0, "leads"),
                (1, "asks"),
                (1, "looks"),
                (1, "read"),
                (0, "asks too"),
                (0, "builds"),
                (0, "tests"),
                (0, "done"),
            ]
        );
        assert_eq!(all[0].presses(), Waits);
        let before = all.clone();
        sort(&mut all);
        assert_eq!(all, before, "nothing moves without a reason");
    }

    #[test]
    fn a_subagents_cost_is_counted_once() {
        let sub = one("reads", Stands::Rests, Some(0.25), vec![]);
        let mut all = vec![one("a", Stands::Works, Some(1.0), vec![sub])];
        let whole = Total {
            usd: 1.0,
            at_least: false,
        };
        assert_eq!(total(&all), Some(whole));
        all.push(one("b", Stands::Rests, None, vec![]));
        assert_eq!(
            total(&all),
            Some(Total {
                at_least: true,
                ..whole
            })
        );
        assert_eq!(total::<u8>(&all[1..]), None);
    }
}
