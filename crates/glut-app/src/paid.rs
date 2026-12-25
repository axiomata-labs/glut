//! What a session's model calls cost, its subagents' among them: every surface keeps its own sum, the prices a call
//! counts at are told here alone.

use std::collections::HashMap;

use glut::{Event, Prices, Usage};

use crate::beside;

/// The prices of subagents that run on a model of their own, by their task as their steps name it.
#[derive(Debug, Default)]
pub struct SubPrices(HashMap<String, Prices>);

impl SubPrices {
    /// The model call `event` tells of and the prices it counts at: its subagent's own, else the `session`'s.
    /// `None` for any other event. Its tokens count, never its context: that is the subagent's.
    pub fn call(
        &mut self,
        event: &Event,
        session: Option<Prices>,
    ) -> Option<(Usage, Option<Prices>)> {
        let mut task = None;
        let mut inner = event;
        while let Event::Sub {
            task: named,
            event: wrapped,
            ..
        } = inner
        {
            task = named.as_deref().or(task);
            inner = wrapped;
        }
        match inner {
            Event::Started { prices, .. } => {
                if let Some(task) = task {
                    self.begins(task, *prices);
                }
                None
            }
            Event::Usage {
                input_tokens,
                cached_input_tokens,
                output_tokens,
                ..
            } => {
                let used = Usage {
                    input_tokens: *input_tokens,
                    cached_input_tokens: *cached_input_tokens,
                    output_tokens: *output_tokens,
                };
                let own = task.and_then(|task| self.0.get(task).copied());
                Some((used, own.or(session)))
            }
            _ => None,
        }
    }

    /// Each start says its prices anew: a provider that numbers its calls the same in every reply reuses a task's id.
    /// One beside the turns, whose number is never given again, keeps those it began with.
    fn begins(&mut self, task: &str, own: Option<Prices>) {
        match own {
            Some(own) => {
                self.0.insert(task.to_owned(), own);
            }
            None if task.starts_with(beside::KEY) => {}
            None => {
                self.0.remove(task);
            }
        }
    }

    /// Subagent `number` begins beside the turns (#135) on a session at `session`: another model chosen later sets no
    /// price for it.
    pub fn runs_beside(&mut self, number: u64, session: Option<Prices>) {
        if let Some(prices) = session {
            self.0.insert(beside::key(number), prices);
        }
    }

    /// Another conversation: its subagents are others.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(input: f64) -> Prices {
        Prices {
            input_per_m: input,
            cached_input_per_m: None,
            output_per_m: 0.0,
        }
    }

    fn sub(task: &str, event: Event) -> Event {
        Event::Sub {
            depth: 1,
            task: Some(task.into()),
            event: Box::new(event),
        }
    }

    fn started(prices: Option<Prices>) -> Event {
        Event::Started {
            model: "m".into(),
            cwd: "/w".into(),
            tools: Vec::new(),
            prices,
        }
    }

    fn used() -> Event {
        Event::Usage {
            turn: 1,
            input_tokens: 5,
            cached_input_tokens: 2,
            output_tokens: 1,
        }
    }

    #[test]
    fn a_subagents_call_counts_at_its_own_prices_and_else_at_the_sessions() {
        let mut prices = SubPrices::default();
        let session = Some(at(1.0));
        let (call, paid) = prices.call(&used(), session).unwrap();
        assert_eq!(
            (
                call.input_tokens,
                call.cached_input_tokens,
                call.output_tokens
            ),
            (5, 2, 1)
        );
        assert_eq!(paid, session);
        assert!(
            prices
                .call(&sub("t0", started(Some(at(9.0)))), session)
                .is_none()
        );
        let paid = |prices: &mut SubPrices, task: &str| {
            prices.call(&sub(task, used()), session).unwrap().1
        };
        assert_eq!(paid(&mut prices, "t0"), Some(at(9.0)));
        assert_eq!(paid(&mut prices, "t1"), session);
        // The id again, for one on the session's model.
        prices.call(&sub("t0", started(None)), session);
        assert_eq!(paid(&mut prices, "t0"), session);
    }

    #[test]
    fn one_beside_the_turns_keeps_the_prices_it_began_with() {
        let mut prices = SubPrices::default();
        prices.runs_beside(3, Some(at(1.0)));
        let later = Some(at(7.0));
        prices.call(&sub("#3", started(None)), later);
        let paid = prices.call(&sub("#3", used()), later).unwrap().1;
        assert_eq!(paid, Some(at(1.0)));
        prices.clear();
        assert_eq!(prices.call(&sub("#3", used()), later).unwrap().1, later);
    }
}
