//! What the owner has a session do with the others (#142): its words or its plan passed on (`/send`), the role it plays
//! (`/role`), and the other Glut windows of the machine: which there are (`/sessions`), and what this one is called
//! among them (`/name`).

use std::sync::Arc;

use glut_app::mail::Delivered;
use glut_app::sessions::{Incoming, LOOK_EVERY, Link};
use glut_app::team::{self, Agent as _, Send, To, Unsent};
use glut_app::text::{self, Tone};
use glut_app::{plan, roles, session, tell, tr};
use gpui_kit::*;
use tokio::sync::{mpsc, oneshot};
use tokio::time::MissedTickBehavior;

use super::GlutWindow;
use crate::look;
use crate::talk::{Does, Entry, List, Part};
use crate::texts::{fill, t};

/// The place of the session in the window among all of them.
pub(super) const SHOWN: usize = 0;
/// The words of `/role` for none.
const NO_ROLE: [&str; 2] = ["none", "all-rounder"];
/// The most cells of what a role is for, in the list of them.
const ROLE_CELLS: usize = 120;

impl GlutWindow {
    /// `/send <who> <message>`, `/send <who> plan`: the session in the window passes that on, to another one here or in
    /// another Glut window. With nobody named, whom it goes to is picked from a list.
    pub(super) fn pass_on(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let texts = t();
        let send = team::parse_send(rest).ok_or(texts.send_usage)?;
        if send == Send::Pick {
            return self.list_receivers("", cx);
        }
        let to = self.with_team(cx, |team, agents, _| team.sends(agents, SHOWN, send));
        match to {
            Ok(To::Here { at, text }) => self.pass_on_here(at, text.as_deref(), cx),
            Ok(To::Window { address, text }) => {
                self.with_team(cx, |team, agents, _| {
                    team.send_window(agents, SHOWN, address, text);
                });
                Ok(())
            }
            Err(Unsent::Alone) => Err(texts.send_alone.to_owned()),
            Err(Unsent::Unknown(word)) => {
                Err(fill(texts.send_unknown, &[("name", &text::clean(&word))]))
            }
            Err(Unsent::Which) => {
                self.list_receivers(rest.trim(), cx)?;
                Err(texts.send_which.to_owned())
            }
        }
    }

    /// The owner's `words` — the plan without any — go from the session in the window to the one at `at`.
    fn pass_on_here(
        &mut self,
        at: usize,
        words: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let texts = t();
        let Some(live) = self.live() else {
            return Ok(());
        };
        let from = live.seat.number;
        let message = match words {
            Some(words) => tell::passed_on(from, words),
            None => {
                let plan = live.plan.as_ref().ok_or(texts.send_no_plan)?;
                tell::handed_over(from, &plan.to_build(&live.kept.todos))
            }
        };
        let (number, name, delivered) = self.with_team(cx, |team, agents, _| {
            team.owner_spoke();
            let agent = &mut agents[at];
            (agent.number(), agent.shown(), agent.deliver(message))
        });
        if words.is_none()
            && let Some(plan) = self.live().and_then(|live| live.plan.as_mut())
        {
            plan.state = plan::State::Handed(number);
        }
        let says = match delivered {
            Delivered::Now => texts.sent_now,
            Delivered::AfterTurn | Delivered::WhenFree => texts.sent_later,
            Delivered::OnEnter => texts.sent_waits,
        };
        self.say(fill(says, &[("name", &name)]), Tone::Fine);
        Ok(())
    }

    /// Lists whom `words` can go to: a click writes `/send` into the field with the one picked.
    fn list_receivers(&mut self, words: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.sync_team(cx);
        let writes = |to: &dyn std::fmt::Display| Does::Writes(format!("/send {to} {words}"));
        let here = self.behind.iter().map(|one| {
            let live = &one.live;
            let state = one.state().says().unwrap_or(t().session_rests);
            let about = std::iter::once(state.to_owned()).chain(live.seat.role.clone());
            Entry {
                name: format!("{} · {}", live.seat.number, live.shown()),
                about: about.collect::<Vec<_>>().join(" · "),
                now: false,
                does: writes(&live.seat.number),
            }
        });
        let parts = [
            Part {
                name: t().send_here.to_owned(),
                entries: here.collect(),
            },
            Part {
                name: t().send_windows.to_owned(),
                entries: self.window_entries(words),
            },
        ];
        let parts: Vec<Part> = parts
            .into_iter()
            .filter(|part| !part.entries.is_empty())
            .collect();
        if parts.is_empty() {
            return Err(t().send_alone.to_owned());
        }
        let list = List {
            title: t().send_title.to_owned(),
            parts,
            foot: None,
        };
        if let Some(live) = self.live() {
            live.talk.offer(list);
        }
        Ok(())
    }

    /// `/send` for the agent at `address` stands in the field, for the owner to write on.
    pub(crate) fn begin_send(&mut self, address: &str, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        self.write(format!("/send {address} "), cx);
        self.keys_to_message(cx);
    }

    /// How the sessions behind the window and the agents of other windows are named in `/send`.
    pub(super) fn receivers(&self) -> Vec<String> {
        let here = self.behind.iter().map(|one| {
            let seat = &one.live.seat;
            seat.name.clone().unwrap_or_else(|| seat.number.to_string())
        });
        let others = self.team.others().into_iter().map(|seat| seat.address);
        here.chain(others).collect()
    }

    /// The agents of the other Glut windows as last seen, each to have `words` sent to it.
    fn window_entries(&self, words: &str) -> Vec<Entry> {
        let others = self.team.others().into_iter().map(|seat| {
            let address = text::clean(&seat.address);
            let does = if seat.works {
                tr!(sessions_works)
            } else {
                tr!(sessions_waits)
            };
            let about = [
                text::clean(&seat.project),
                text::clean(&seat.model),
                session::mode_label_of(&seat.mode).to_string(),
                does.to_owned(),
            ];
            Entry {
                about: about.join(" · "),
                now: false,
                does: Does::Writes(format!("/send {address} {words}")),
                name: address,
            }
        });
        others.collect()
    }

    /// `/role`: the roles to pick from; `/role <name>` the one the session in the window plays from now on, `/role
    /// none` none.
    pub(super) fn role(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let texts = t();
        let Some(live) = self.live() else {
            return Ok(());
        };
        if rest.is_empty() {
            let now = live.seat.role.clone();
            let none = Entry {
                name: text::sentence(tr!(all_rounder)),
                about: tr!(all_rounder_detail).to_owned(),
                now: now.is_none(),
                does: Does::Runs(format!("role {}", NO_ROLE[0])),
            };
            let roles = live.parts.config.agents.list().iter().map(|agent| {
                let about = text::clean(&agent.description).replace('\n', " ");
                let about = text::cut(&about, ROLE_CELLS);
                Entry {
                    name: text::clean(&agent.name),
                    about: format!("{about} — {}", roles::said(&live.parts, &agent.name)),
                    now: now.as_ref() == Some(&agent.name),
                    does: Does::Runs(format!("role {}", agent.name)),
                }
            });
            let list = List {
                title: texts.role_title.to_owned(),
                parts: vec![Part {
                    name: String::new(),
                    entries: std::iter::once(none).chain(roles).collect(),
                }],
                foot: None,
            };
            live.talk.offer(list);
            return Ok(());
        }
        let name = Some(rest).filter(|name| !NO_ROLE.contains(name));
        live.play(name)?;
        let said = match name {
            Some(name) => {
                let about = roles::said(&live.parts, name);
                fill(texts.role_plays, &[("name", &name), ("about", &about)])
            }
            None => texts.role_none.to_owned(),
        };
        live.talk.say(text::clean(&said), Tone::Fine);
        // The others hear what it is now.
        self.sync_team(cx);
        Ok(())
    }

    /// `/sessions`: the other Glut windows of the machine to write to; `/sessions off` takes no message from them,
    /// `/sessions on` does again.
    pub(super) fn windows(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let texts = t();
        let off = match rest {
            "" => {
                let Some(link) = self.team.link.clone() else {
                    return Err(text::sentence(tr!(sessions_unlinked)));
                };
                // Who came meanwhile stands there the next time.
                self.runtime.spawn(async move { link.look().await });
                let entries = self.window_entries("");
                if entries.is_empty() {
                    self.say(text::sentence(tr!(windows_none)), Tone::Quiet);
                } else if let Some(live) = self.live() {
                    live.talk.offer(List {
                        title: texts.windows_title.to_owned(),
                        parts: vec![Part {
                            name: String::new(),
                            entries,
                        }],
                        foot: None,
                    });
                }
                return Ok(());
            }
            "on" => false,
            "off" => true,
            _ => return Err(tr!(sessions_usage).to_owned()),
        };
        look::set_window(look::now(cx).window_name, off, cx)?;
        self.team.off = off;
        self.sync_team(cx);
        let said = if off {
            tr!(sessions_off)
        } else {
            tr!(sessions_on)
        };
        self.say(text::sentence(said), Tone::Fine);
        Ok(())
    }

    /// `/name`: what this window is called among the Glut windows of the machine; `/name <new>` calls it otherwise, now
    /// and at every start.
    pub(super) fn window_name(&mut self, name: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(link) = self.team.link.clone() else {
            return Err(text::sentence(tr!(sessions_unlinked)));
        };
        if name.is_empty() {
            let said = tr!(name_now, name = link.name());
            self.say(text::sentence(&said), Tone::Quiet);
            return Ok(());
        }
        link.rename(name)?;
        look::set_window(Some(name.to_owned()), self.team.off, cx)?;
        let said = tr!(name_set, name = name);
        self.say(text::sentence(&said), Tone::Fine);
        Ok(())
    }

    /// This window among the other Glut windows of the machine, from its first session on: they find each other by a
    /// socket in `~/.glut`.
    pub(super) fn meet_others(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        let Some(live) = self.live() else { return };
        let cwd = live.parts.config.cwd.clone();
        // Tried once: a folder that takes no socket takes none a session later.
        if !std::mem::take(&mut self.meets) {
            return;
        }
        let (done, waits) = oneshot::channel();
        self.runtime.spawn(async move {
            let _ = done.send(Link::start(&home, &cwd).await);
        });
        self.when_there(waits, cx, |view, link, cx| match link {
            Some(Ok((link, inlet))) => view.met(link, inlet, cx),
            Some(Err(reason)) => {
                let said = tr!(sessions_failed, reason = text::clean(&reason));
                view.say(text::sentence(&said), Tone::Quiet);
                cx.notify();
            }
            None => {}
        });
    }

    fn met(
        &mut self,
        link: Arc<Link>,
        mut inlet: mpsc::Receiver<Incoming>,
        cx: &mut Context<Self>,
    ) {
        let looking = Arc::downgrade(&link);
        self.runtime.spawn(async move {
            let mut every = tokio::time::interval(LOOK_EVERY);
            every.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                every.tick().await;
                let Some(link) = looking.upgrade() else {
                    return;
                };
                link.look().await;
            }
        });
        let look = look::now(cx);
        self.team.link = Some(link);
        self.team.off = look.window_alone;
        self.team.keep_name(look.window_name.as_deref());
        self.inlet = Some(cx.spawn(async move |this, cx| {
            while let Some(incoming) = inlet.recv().await {
                let took = this.update(cx, |view, cx| {
                    view.with_team(cx, |team, agents, _| team.answers(agents, incoming));
                });
                if took.is_err() {
                    return;
                }
            }
        }));
        self.sync_team(cx);
    }
}
