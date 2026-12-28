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

/// How many of another session's subagents at rest are named under it: the newest, the rest stand in the session.
pub const RESTING_NAMED: usize = 3;

/// An agent as the overview shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<At> {
    /// Who it is and what the surface says of it. Its words are a model's or another window's: whoever draws them cleans
    /// them.
    pub at: At,
    pub stands: Stands,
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

/// `agents` as they follow each other, each with how deep it stands, those deeper under the one before them.
pub fn nested<At>(agents: impl IntoIterator<Item = (usize, Entry<At>)>) -> Vec<Entry<At>> {
    let mut all: Vec<Entry<At>> = Vec::new();
    for (depth, entry) in agents {
        let mut among = &mut all;
        for _ in 0..depth {
            // One whose parent is not told of stands where the parent would.
            if among.is_empty() {
                break;
            }
            let last = among.len() - 1;
            among = &mut among[last].under;
        }
        among.push(entry);
    }
    all
}

/// Leaves of the `entries` at rest, the newest first, only the first few ([`RESTING_NAMED`]).
pub fn name_few(entries: &mut Vec<Entry<impl Sized>>) {
    let mut resting = 0;
    entries.retain(|entry| {
        let rests = entry.presses() == Stands::Rests;
        resting += usize::from(rests);
        !rests || resting <= RESTING_NAMED
    });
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

/// What a session cost for [`Entry::cost`]: nothing yet where it has used no token, which is no cost nobody knows.
pub fn cost_of(cost: Option<f64>, unused: bool) -> Option<f64> {
    cost.or(unused.then_some(0.0))
}

/// What `entries` cost together: a subagent's share is in its session's already. `None` where nothing is known, or
/// nothing was spent.
pub fn total<At>(entries: &[Entry<At>]) -> Option<Total> {
    let known: Vec<f64> = entries.iter().filter_map(|entry| entry.cost).collect();
    let usd = known.iter().sum();
    (usd > 0.0).then_some(Total {
        usd,
        at_least: known.len() < entries.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(
        at: &'static str,
        stands: Stands,
        cost: Option<f64>,
        under: Vec<Entry<&'static str>>,
    ) -> Entry<&'static str> {
        Entry {
            at,
            stands,
            cost,
            under,
        }
    }

    #[test]
    fn a_subagent_stands_under_the_one_that_started_it_and_few_at_rest_are_named() {
        use Stands::{Rests, Works};
        let one = |at, stands| one(at, stands, None, vec![]);
        let mut all = nested([
            (0, one("runs", Works)),
            (0, one("newest", Rests)),
            (0, one("its child runs", Rests)),
            (1, one("child", Works)),
            (0, one("second", Rests)),
            (0, one("third", Rests)),
            (0, one("oldest", Rests)),
        ]);
        assert_eq!(all[2].under[0].at, "child");
        name_few(&mut all);
        let named: Vec<_> = all.iter().map(|entry| entry.at).collect();
        assert_eq!(
            named,
            ["runs", "newest", "its child runs", "second", "third"]
        );
        // One whose parent is not told of still stands somewhere.
        assert_eq!(nested([(1, one("lost", Rests))]).len(), 1);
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
        let shown: Vec<_> = rows(&all).iter().map(|(d, e)| (*d, e.at)).collect();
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
        assert_eq!(total(&all[1..]), None);
        // One nobody wrote to yet cost nothing, and nobody wonders what.
        all[1].cost = cost_of(None, true);
        assert_eq!(total(&all), Some(whole));
        assert_eq!(total(&all[1..]), None);
        assert_eq!(
            (cost_of(None, false), cost_of(Some(2.0), true)),
            (None, Some(2.0))
        );
    }
}
