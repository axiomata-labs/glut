//! `/send`: what the owner has one agent's session pass on to another.

use super::{Agents, Team, only_other, resolve};

/// `/send`'s words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Send {
    /// Nobody named: whom to write to is picked from a list.
    Pick,
    /// A message to `to` — a number, a name or a role — or to the only other one; `whole` is the text with that first
    /// word, sent as it is when it names nobody (`/send 3 files changed`).
    Words {
        to: Option<String>,
        text: String,
        whole: String,
    },
    /// The session's last plan with its task list, to be built there.
    Plan { to: Option<String> },
}

/// Reads `/send`'s words; `None`: a number alone, with nothing to send.
pub fn parse_send(rest: &str) -> Option<Send> {
    let rest = rest.trim();
    let to = |word: &str| Some(word.to_owned());
    Some(match rest.split_once(char::is_whitespace) {
        Some((first, text)) if text.trim() == "plan" => Send::Plan { to: to(first) },
        Some((first, text)) => Send::Words {
            to: to(first),
            text: text.trim().to_owned(),
            whole: rest.to_owned(),
        },
        None if rest == "plan" => Send::Plan { to: None },
        None if rest.is_empty() => Send::Pick,
        None if rest.parse::<u8>().is_ok() => return None,
        None => Send::Words {
            to: None,
            text: rest.to_owned(),
            whole: rest.to_owned(),
        },
    })
}

/// Where the owner's words go; without a `text` it is the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum To {
    /// To the agent at this place.
    Here { at: usize, text: Option<String> },
    /// To another Glut window.
    Window { address: String, text: String },
}

/// Why they go nowhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsent {
    /// There is no other agent.
    Alone,
    /// None is called so.
    Unknown(String),
    /// Several could be meant, or a window was named with nothing for it.
    Which,
}

impl Team {
    /// Where `text` — the plan without one — goes from the agent at `from`: to `to`, or `whole` to the only other one
    /// where the word names nobody.
    ///
    /// A window seen counts as named, as a list of them writes it into the field; a mere hyphen does not, or `/send
    /// re-check this` would leave the agent beside.
    ///
    /// # Errors
    ///
    /// Why it goes nowhere.
    pub fn addressed(
        &self,
        agents: &Agents,
        from: usize,
        to: Option<&str>,
        text: Option<String>,
        whole: Option<String>,
    ) -> Result<To, Unsent> {
        if let Some(word) = to {
            if let Some(at) = resolve(agents, word, from) {
                return Ok(To::Here { at, text });
            }
            if self.names_window(word) {
                return match text {
                    Some(text) => Ok(To::Window {
                        address: word.to_owned(),
                        text,
                    }),
                    None => Err(Unsent::Unknown(word.to_owned())),
                };
            }
        }
        let text = match (to, whole) {
            (Some(_), Some(whole)) => Some(whole),
            (Some(word), None) => return Err(Unsent::Unknown(word.to_owned())),
            (None, _) => text,
        };
        // `/send <window>` with nothing after it: the address is no message for the agent beside.
        let address = text.as_deref().map(str::trim);
        if address.is_some_and(|text| self.names_window(text)) {
            return Err(Unsent::Which);
        }
        match only_other(agents, from) {
            Some(at) => Ok(To::Here { at, text }),
            None if agents.len() <= 1 => Err(Unsent::Alone),
            None => Err(Unsent::Which),
        }
    }

    /// [`Team::addressed`] for `/send`'s words; a [`Send::Pick`] is picked from a list and goes nowhere yet.
    ///
    /// # Errors
    ///
    /// Why it goes nowhere.
    pub fn sends(&self, agents: &Agents, from: usize, send: Send) -> Result<To, Unsent> {
        match send {
            Send::Pick => Err(Unsent::Which),
            Send::Words { to, text, whole } => {
                self.addressed(agents, from, to.as_deref(), Some(text), Some(whole))
            }
            // "update plan" is a message when "update" names nobody.
            Send::Plan { to } => {
                let whole = to.as_ref().map(|word| format!("{word} plan"));
                self.addressed(agents, from, to.as_deref(), None, whole)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Send, parse_send};

    #[test]
    fn send_reads_whom_then_the_text_or_the_plan() {
        let words = |to: Option<&str>, text: &str, whole: &str| {
            Some(Send::Words {
                to: to.map(str::to_owned),
                text: text.to_owned(),
                whole: whole.to_owned(),
            })
        };
        assert_eq!(parse_send("hello"), words(None, "hello", "hello"));
        // The first word may name an agent: that shows once it is sent.
        assert_eq!(
            parse_send("look at a.rs"),
            words(Some("look"), "at a.rs", "look at a.rs")
        );
        assert_eq!(parse_send("2 look"), words(Some("2"), "look", "2 look"));
        assert_eq!(parse_send("plan"), Some(Send::Plan { to: None }));
        assert_eq!(
            parse_send("2 plan"),
            Some(Send::Plan {
                to: Some("2".to_owned())
            })
        );
        assert_eq!(parse_send(""), Some(Send::Pick));
        assert_eq!(parse_send("2"), None, "a number alone has nothing to send");
    }
}
