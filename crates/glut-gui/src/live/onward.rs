//! What a session goes on with by itself, whether the window shows it or not (S9): a turn begun, the model the owner
//! chose meanwhile, what waited sent on.

use std::path::PathBuf;

use glut::Effort;
use glut_app::session::TurnInput;
use glut_app::text::Tone;
use glut_app::{said, shell, text, tr};
use tokio::runtime::Handle;

use super::{Hold, Live, Waiting};
use crate::asks;
use crate::commands::{self, Known};
use crate::pictures::Picture;
use crate::texts::t;

/// What a message that waited comes to where nobody looks.
enum Next {
    /// A turn on this prompt.
    Turn(String),
    Compact,
    HandOff,
    /// A command of the window's, which does it once it shows the session.
    Window,
}

impl Live {
    /// Begins a turn on `prompt` and its `pictures`, an `/init`'s about `guide`; `false` where there is nothing to
    /// begin on, or something works.
    pub fn go(
        &mut self,
        runtime: &Handle,
        prompt: &str,
        pictures: Vec<Picture>,
        guide: Option<PathBuf>,
    ) -> bool {
        let Some(mut turn) = self.begin_on(prompt, pictures, guide) else {
            return false;
        };
        let (prompt, images) = (
            std::mem::take(&mut turn.prompt),
            std::mem::take(&mut turn.images),
        );
        self.starts(runtime, turn, TurnInput::Message(prompt, images));
        true
    }

    /// Goes on with another provider, model or thinking level — at the end of what works now.
    pub fn switch_to(
        &mut self,
        runtime: &Handle,
        provider: Option<String>,
        model: Option<String>,
        effort: Option<Effort>,
    ) {
        if self.busy() {
            let shown = [provider.as_deref(), model.as_deref()].map(|name| name.map(text::clean));
            let shown: Vec<String> = shown.into_iter().flatten().collect();
            let said = tr!(switch_after_turn, what = shown.join(" · "));
            self.switch_after = Some((provider, model, effort));
            return self.talk.say(said, Tone::Quiet);
        }
        let _inside = runtime.enter();
        if let Err(reason) = self.switch(provider, model, effort) {
            self.hold = Hold::Word;
            self.talk.say(text::clean(&reason), Tone::Fault);
        }
    }

    /// The model the owner chose while something worked, once nothing does any more.
    pub fn switch_late(&mut self, runtime: &Handle) {
        if self.busy() {
            return;
        }
        if let Some((provider, model, effort)) = self.switch_after.take() {
            // It is made anew: with the key there is now.
            self.renews = false;
            self.switch_to(runtime, provider, model, effort);
        }
    }

    /// The session goes on with the key its provider has now, once nothing works any more.
    pub fn renew(&mut self, runtime: &Handle) {
        if !self.renews || self.busy() {
            return;
        }
        self.renews = false;
        self.renewing = true;
        let provider = self.engine.provider.clone();
        let model = self.engine.model_name().to_owned();
        let effort = self.engine.endpoint.effort;
        self.switch_to(runtime, Some(provider), Some(model), effort);
    }

    /// What the owner chose while something worked comes now: another model, or the same one with another key.
    pub fn catch_up(&mut self, runtime: &Handle) {
        self.switch_late(runtime);
        self.renew(runtime);
    }

    /// `words` and their `pictures` were not sent after all: they wait before the others, for the owner's word.
    pub fn put_back(&mut self, words: String, pictures: Vec<Picture>) {
        self.waiting.insert(
            0,
            Waiting {
                number: asks::number(),
                words,
                pictures,
            },
        );
        self.hold = Hold::Word;
    }

    /// Whether what waits first would begin a turn at a spent budget: it stays where it is, for the owner's word. It
    /// may be another agent's letter, which never comes into the owner's field.
    pub fn waits_for_budget(&mut self) -> bool {
        let turn = self.waiting.first().is_some_and(|first| {
            shell::owners_command(&first.words).is_none()
                && matches!(self.next_of(&first.words), Next::Turn(_))
        });
        if !turn || !self.budget_stops() {
            return false;
        }
        self.hold = Hold::Word;
        true
    }

    /// What waits goes on while the window shows another session, one after another, until something works again or a
    /// command needs the window.
    pub fn go_on_unseen(&mut self, runtime: &Handle) {
        self.catch_up(runtime);
        while !self.busy() && self.hold == Hold::Free && !self.waiting.is_empty() {
            if self.waits_for_budget() {
                return;
            }
            let first = &self.waiting[0];
            if let Some((alone, command)) = shell::owners_command(&first.words) {
                self.waiting.remove(0);
                let _inside = runtime.enter();
                self.run_own(command, alone);
                if !alone {
                    self.hold_for_own();
                }
                continue;
            }
            if !first.pictures.is_empty() && self.engine.images == Some(false) {
                let model = text::clean(self.engine.model_name());
                self.talk
                    .say(tr!(model_no_images, model = model), Tone::Fault);
                self.hold = Hold::Word;
                return;
            }
            let next = self.next_of(&first.words);
            if matches!(next, Next::Window) {
                return;
            }
            let Waiting { pictures, .. } = self.waiting.remove(0);
            match next {
                Next::Turn(prompt) => {
                    if self.awaits_output() {
                        self.talk.say(t().own_still_runs, Tone::Quiet);
                    }
                    if !self.go(runtime, &prompt, pictures, None) {
                        return;
                    }
                }
                Next::Compact => {
                    let _inside = runtime.enter();
                    self.compact();
                }
                Next::HandOff => {
                    let _inside = runtime.enter();
                    self.write_handoff();
                }
                Next::Window => return,
            }
        }
    }

    /// Whether what waits needs the window to go on.
    pub fn waits_for_window(&self) -> bool {
        let next = self.waiting.first().filter(|_| self.hold == Hold::Free);
        !self.busy()
            && next.is_some_and(|next| {
                shell::owners_command(&next.words).is_none()
                    && matches!(self.next_of(&next.words), Next::Window)
            })
    }

    fn next_of(&self, words: &str) -> Next {
        let Some((name, rest)) = said::typed(words) else {
            return Next::Turn(words.to_owned());
        };
        let skills = &self.parts.skills;
        let (name, rest) = match commands::known(name, skills) {
            Known::Skill => (name, rest),
            Known::Here if name == "compact" => return Next::Compact,
            Known::Here if name == "handoff" && rest == "write" => return Next::HandOff,
            Known::Here if name == "skill" => {
                rest.split_once(char::is_whitespace).unwrap_or((rest, ""))
            }
            _ => return Next::Window,
        };
        if skills.iter().any(|(known, _)| known == name) {
            Next::Turn(said::skill_prompt(name, rest))
        } else {
            Next::Window
        }
    }
}
