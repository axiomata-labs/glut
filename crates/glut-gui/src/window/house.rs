//! What Glut does for itself while the window is open, as the terminal does it at its start: once a day it cleans its
//! own `~/.glut` (T82) and looks for a newer Glut and for updates of the owner's plugins (#159, glut-plugins P4); after
//! an update it says once that there is news (#158). With what the owner does about it: `/clean`, `/update`, `/news`
//! and their sections of the settings.

use std::path::PathBuf;
use std::time::Duration;

use glut::clean::Keep;
use glut_app::prefs::{self, Prefs};
use glut_app::text::{self, Tone};
use glut_app::{clean, export, tr, version};
use gpui_kit::*;
use schimmer::parts::{Dialog, Key, Toast, show_toast};

use super::commands::Question;
use super::{GlutWindow, PageKind};
use crate::settings::{AskedAbout, AskedStorage, SITE, Said, days_said, sized};
use crate::texts::{fill, t};

/// How often the window sees to its chores, each of which keeps its own day.
const EVERY: Duration = Duration::from_secs(60 * 60);
/// How often it looks whether one under way is over.
const LOOK: Duration = Duration::from_secs(1);

/// The chores under way: a pass over `~/.glut` and a look at the plugins' updates, each on a thread of its own, and one
/// for a newer Glut.
#[derive(Default)]
struct Chores {
    threads: Vec<std::thread::JoinHandle<()>>,
    look: Option<tokio::task::JoinHandle<()>>,
}

impl Chores {
    fn over(&self) -> bool {
        self.threads
            .iter()
            .all(std::thread::JoinHandle::is_finished)
            && self
                .look
                .as_ref()
                .is_none_or(tokio::task::JoinHandle::is_finished)
    }
}

/// What the window keeps of its chores.
#[derive(Default)]
pub(super) struct House {
    /// The count of `~/.glut` asked for last: an earlier one that ends after it is not shown.
    counts: u64,
    cleaning: bool,
    /// What was told already: the newer Glut, and how many plugins wait.
    newer: Option<String>,
    waiting: usize,
}

/// What would take sessions away for good, asked before it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Clears {
    /// A pass by these terms, which frees so many bytes.
    Now {
        keep: Keep,
        sessions: u64,
        bytes: u64,
    },
    /// Sessions kept for so many days only.
    Term { days: u32, sessions: u64 },
}

/// `said`, and how many sessions went with it: they are small, so what was freed does not tell.
fn with_sessions(said: String, report: &clean::Report) -> String {
    match clean::sessions_gone(report) {
        0 => said,
        n => format!("{said} {}", fill(t().storage_sessions_gone, &[("n", &n)])),
    }
}

impl GlutWindow {
    /// Sees to the chores now and every hour, as long as the window is open.
    pub(super) fn keep_house(&mut self, cx: &mut Context<Self>) {
        self.tell_news(cx);
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(chores) = this.update(cx, |view, _| view.begin_chores()) else {
                    return;
                };
                if Self::see_chores_through(chores, &this, cx).await.is_err() {
                    return;
                }
                cx.background_executor().timer(EVERY).await;
            }
        })
        .detach();
    }

    fn begin_chores(&self) -> Chores {
        let looks = self.begin_looks();
        self.renew_pictures();
        let pass = clean::auto(&self.home, |_| {});
        Chores {
            threads: looks.threads.into_iter().chain(pass).collect(),
            ..looks
        }
    }

    /// The pictures of what is not sent yet: no session's file names them, so nothing else keeps them from a pass.
    fn renew_pictures(&self) {
        let waits = self.each_live().flat_map(|live| &live.waiting);
        let begins = self.begins.iter().flat_map(|begin| &begin.pictures);
        let waits = waits.flat_map(|next| &next.pictures).chain(begins);
        for image in self
            .images_over_fields()
            .chain(waits.flat_map(crate::pictures::Picture::images))
        {
            glut::images::renew(&image.path);
        }
    }

    /// Looks for a newer Glut and for updates of the plugins, where a day went by and the owner lets it.
    fn begin_looks(&self) -> Chores {
        let looks = version::wanted(&self.home);
        let _inside = self.runtime.enter();
        Chores {
            look: version::auto(&self.home, looks),
            threads: version::plugins_auto(&self.home, looks)
                .into_iter()
                .collect(),
        }
    }

    /// Tells what each of the `chores` found as soon as it is there: a plugin's slow publisher holds nothing else up.
    async fn see_chores_through(
        chores: Chores,
        this: &WeakEntity<Self>,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        loop {
            let over = chores.over();
            this.update(cx, |view, cx| view.tell_chores(cx))?;
            if over {
                return Ok(());
            }
            cx.background_executor().timer(LOOK).await;
        }
    }

    fn tell_chores(&mut self, cx: &mut Context<Self>) {
        for done in clean::take_done() {
            let clean::Done::Auto(report) = done else {
                continue;
            };
            if report.freeable_bytes > 0 {
                let size = sized(report.freeable_bytes);
                let says = with_sessions(fill(t().storage_told, &[("size", &size)]), &report);
                self.tell_passing(says, t().behind_look, Self::show_storage, cx);
            }
            self.cleaned_up(cx);
        }
        let newer = version::available();
        if newer != self.house.newer {
            self.house.newer.clone_from(&newer);
            self.tell_itself(cx);
            if let Some(newer) = newer {
                let says = fill(t().about_newer, &[("version", &newer)]);
                self.tell_passing(says, t().behind_look, Self::show_about, cx);
            }
        }
        let waiting = version::plugins_waiting().len();
        if waiting > self.house.waiting {
            let says = match waiting {
                1 => t().about_plugin_waits.to_owned(),
                n => fill(t().about_plugins_wait, &[("n", &n)]),
            };
            let show = |view: &mut Self, cx: &mut Context<Self>| {
                view.plugins("", cx).ok();
            };
            self.tell_passing(says, t().behind_look, show, cx);
        }
        self.house.waiting = waiting;
    }

    /// Says `says` in passing, with a key `label` that does `then`.
    pub(super) fn tell_passing(
        &self,
        says: String,
        label: &'static str,
        then: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let toast = Toast::new(says, t().dismiss).key(label, move |_, cx| {
            view.update(cx, &then).ok();
        });
        show_toast(toast, cx);
    }

    /// After an update the owner hears once that there is news; at a first start all of Glut is.
    fn tell_news(&mut self, cx: &mut Context<Self>) {
        let first_start = !Prefs::kept(&self.home);
        let seen = version::Kept::load(&self.home).seen;
        let news = version::unseen(seen.as_deref(), first_start);
        if !news.is_empty() {
            let says = fill(t().about_updated, &[("version", &version::CURRENT)]);
            self.tell_passing(says, t().about_whats_new, Self::show_about, cx);
        }
        // Where it cannot be kept, the news are told again: no more is lost.
        version::mark_seen(&self.home).ok();
    }

    /// Counts what `~/.glut` holds, for the settings.
    pub(super) fn count_storage(&mut self, cx: &mut Context<Self>) {
        self.house.counts += 1;
        let (nth, home) = (self.house.counts, self.home.clone());
        let counted = cx.background_spawn(async move {
            let keep = Keep::load(&home).map_err(|err| err.to_string())?;
            let report = clean::clean(&home, &keep, true);
            Ok((keep, report))
        });
        cx.spawn(async move |this, cx| {
            let counted = counted.await;
            this.update(cx, |view, cx| {
                if view.house.counts == nth {
                    view.settings
                        .update(cx, |settings, cx| settings.know_storage(counted, cx));
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_storage(&mut self, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.show_storage(cx));
        self.turn_to(PageKind::Settings, cx);
        self.count_storage(cx);
    }

    /// Sessions may be gone from the list, and what is there is less.
    fn cleaned_up(&mut self, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.refresh(cx));
        self.count_storage(cx);
    }

    /// Cleans up now, by the owner's terms; where sessions go with it, they are asked first.
    fn clean_now(&mut self, cx: &mut Context<Self>) {
        if self.house.cleaning || self.asking.is_some() {
            return;
        }
        self.settings
            .update(cx, |settings, cx| settings.counts_storage(None, cx));
        self.count_by(None, cx, |view, counted, cx| match counted {
            Ok((keep, report)) => match clean::sessions_gone(&report) {
                0 => view.passes(keep, cx),
                sessions => view.ask_clears(
                    Clears::Now {
                        keep,
                        sessions,
                        bytes: report.freeable_bytes,
                    },
                    cx,
                ),
            },
            Err(reason) => {
                let said = Said::Wrong(text::sentence(&text::clean(&reason)));
                view.settings
                    .update(cx, |settings, cx| settings.cleans(Some(said), cx));
                view.count_storage(cx);
            }
        });
    }

    /// Asks before sessions go for good, unless something else is asked already.
    fn ask_clears(&mut self, clears: Clears, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return self.count_storage(cx);
        }
        self.ask_owner(Question::Clears(clears));
        cx.notify();
    }

    pub(super) fn clears_answer(&mut self, yes: bool, cx: &mut Context<Self>) {
        let Some(Question::Clears(clears)) = self.asking.take() else {
            return;
        };
        match clears {
            Clears::Now { keep, .. } if yes => self.passes(keep, cx),
            Clears::Term { days, .. } if yes => self.keeps_for("sessions", days, cx),
            _ => self.count_storage(cx),
        }
        cx.notify();
    }

    pub(super) fn clears_dialog(&self, clears: &Clears, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        let (title, about, yes) = match clears {
            Clears::Now {
                keep,
                sessions,
                bytes,
            } => {
                let facts: [(&str, &dyn std::fmt::Display); 3] = [
                    ("n", sessions),
                    ("days", &days_said(keep.sessions)),
                    ("size", &sized(*bytes)),
                ];
                let about = fill(texts.storage_clean_about, &facts);
                (
                    texts.storage_clean_title.to_owned(),
                    about,
                    texts.storage_clean,
                )
            }
            Clears::Term { days, sessions } => (
                fill(texts.storage_term_title, &[("days", &days_said(*days))]),
                fill(texts.storage_term_about, &[("n", sessions)]),
                texts.storage_term_yes,
            ),
        };
        Dialog::new("clears", title)
            .body(about)
            .key(
                Key::new("clears-no", texts.cancel)
                    .on_click(Self::on_yes(cx, |view, cx| view.clears_answer(false, cx))),
            )
            .key(
                Key::new("clears-yes", yes)
                    .grave()
                    .on_click(Self::on_yes(cx, |view, cx| view.clears_answer(true, cx))),
            )
    }

    /// Has what can go counted beside the window, by the owner's terms or with the sessions kept for `days`.
    fn count_by(
        &self,
        days: Option<u32>,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, Result<(Keep, clean::Report), String>, &mut Context<Self>) + 'static,
    ) {
        let home = self.home.clone();
        let counted = cx.background_spawn(async move {
            let mut keep = Keep::load(&home).map_err(|err| err.to_string())?;
            keep.sessions = days.unwrap_or(keep.sessions);
            let report = clean::clean(&home, &keep, true);
            Ok((keep, report))
        });
        cx.spawn(async move |this, cx| {
            let counted = counted.await;
            this.update(cx, |view, cx| act(view, counted, cx)).ok();
        })
        .detach();
    }

    /// One pass by the terms `keep`: those the owner saw.
    fn passes(&mut self, keep: Keep, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.house.cleaning, true) {
            return;
        }
        self.renew_pictures();
        self.settings
            .update(cx, |settings, cx| settings.cleans(None, cx));
        let home = self.home.clone();
        let pass = cx.background_spawn(async move { clean::pass(&home, &keep) });
        cx.spawn(async move |this, cx| {
            let came = pass.await;
            this.update(cx, |view, cx| {
                view.house.cleaning = false;
                let said = match came {
                    Ok(report) if report.freeable_bytes > 0 => {
                        let size = sized(report.freeable_bytes);
                        let freed = fill(t().storage_freed, &[("size", &size)]);
                        Said::Well(with_sessions(freed, &report))
                    }
                    Ok(_) => Said::Well(t().storage_freed_none.to_owned()),
                    Err(reason) => Said::Wrong(text::sentence(&text::clean(&reason))),
                };
                view.settings
                    .update(cx, |settings, cx| settings.cleans(Some(said), cx));
                view.cleaned_up(cx);
            })
            .ok();
        })
        .detach();
    }

    /// What the owner chose in the section of the storage.
    pub(super) fn asked_of_storage(&mut self, asked: &AskedStorage, cx: &mut Context<Self>) {
        let done = match asked {
            AskedStorage::Storage => Ok(()),
            AskedStorage::Clean => return self.clean_now(cx),
            AskedStorage::Keep(kind, days) => return self.wants_term(kind, *days, cx),
            AskedStorage::Anew => Keep::default()
                .save(&self.home)
                .map_err(|err| err.to_string()),
            AskedStorage::Reveal(kind) => {
                if let Some(folder) = self.folder_of(kind) {
                    cx.reveal_path(&folder);
                }
                return;
            }
        };
        self.did_storage(done, cx);
    }

    fn did_storage(&mut self, done: Result<(), String>, cx: &mut Context<Self>) {
        let failed = done.err().map(|reason| text::clean(&reason));
        self.settings
            .update(cx, |settings, cx| settings.storage_failed(failed, cx));
        self.count_storage(cx);
    }

    /// The owner chose to keep a kind for `days`: asked first where that would take away sessions the term of now
    /// keeps.
    fn wants_term(&mut self, kind: &'static str, days: u32, cx: &mut Context<Self>) {
        let shorter = Keep::load(&self.home).is_ok_and(|keep| days < keep.sessions);
        if kind != "sessions" || !shorter {
            return self.keeps_for(kind, days, cx);
        }
        self.settings
            .update(cx, |settings, cx| settings.counts_storage(None, cx));
        self.count_by(None, cx, move |view, now, cx| {
            let now = now.map_or(0, |(_, report)| clean::sessions_gone(&report));
            view.count_by(Some(days), cx, move |view, then, cx| {
                let sessions = then.map_or(0, |(_, report)| clean::sessions_gone(&report));
                if sessions > now {
                    view.ask_clears(Clears::Term { days, sessions }, cx);
                } else {
                    view.keeps_for("sessions", days, cx);
                }
            });
        });
    }

    fn keeps_for(&mut self, kind: &str, days: u32, cx: &mut Context<Self>) {
        let term = glut::clean::term(days);
        let done = clean::keep_command(&self.home, Some(kind), Some(&term)).map(|_| ());
        let keep = Keep::load(&self.home).ok();
        self.settings
            .update(cx, |settings, cx| settings.counts_storage(keep, cx));
        self.did_storage(done, cx);
    }

    /// Where the things of a kind lie that only the owner deletes.
    fn folder_of(&self, kind: &str) -> Option<PathBuf> {
        match kind {
            "exports" => Some(export::dir(&self.home)),
            "quarantine" => Some(self.home.join(glut::providers::DIR).join("quarantine")),
            _ => None,
        }
    }

    /// `/clean`: what Glut keeps, in the settings; `now` cleans up, `keep` with a kind and a term sets that.
    pub(super) fn clean(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let words: Vec<&str> = rest.split_whitespace().collect();
        match words.as_slice() {
            [] | ["keep"] => self.show_storage(cx),
            ["now"] => {
                self.show_storage(cx);
                self.clean_now(cx);
            }
            // Asked first where it takes sessions away, as in the settings.
            ["keep", "sessions", term] => {
                let mut wanted = Keep::default();
                wanted.set("sessions", term)?;
                self.show_storage(cx);
                self.wants_term("sessions", wanted.sessions, cx);
            }
            ["keep", kind, term] => {
                let said = clean::keep_command(&self.home, Some(kind), Some(term))?;
                self.say(said, Tone::Fine);
            }
            _ => return Err(tr!(clean_usage).to_owned()),
        }
        Ok(())
    }

    /// Tells the settings whether Glut looks for newer versions, and which it heard of.
    pub(super) fn tell_itself(&self, cx: &mut Context<Self>) {
        let (looks, newer) = (version::wanted(&self.home), self.house.newer.clone());
        self.settings
            .update(cx, |settings, cx| settings.know_itself(looks, newer, cx));
    }

    pub(crate) fn show_about(&mut self, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.show_about(cx));
        self.turn_to(PageKind::Settings, cx);
        self.tell_itself(cx);
    }

    /// Glut looks for newer versions from now on, at once if none was looked for today; or no more.
    fn look_for_newer(&mut self, on: bool, cx: &mut Context<Self>) -> Result<(), String> {
        prefs::set_update_check(&self.home, on)?;
        if on {
            let looks = self.begin_looks();
            cx.spawn(async move |this, cx| {
                Self::see_chores_through(looks, &this, cx).await.ok();
            })
            .detach();
        } else {
            version::forget_available();
            version::forget_plugins_waiting();
            self.house.newer = None;
            self.house.waiting = 0;
        }
        self.tell_itself(cx);
        Ok(())
    }

    /// What the owner chose in the section about Glut.
    pub(super) fn asked_about(&mut self, asked: &AskedAbout, cx: &mut Context<Self>) {
        match asked {
            AskedAbout::About => self.tell_itself(cx),
            AskedAbout::Site => cx.open_url(SITE),
            AskedAbout::Look(on) => {
                let unkept = self.look_for_newer(*on, cx).err();
                self.settings
                    .update(cx, |settings, cx| settings.not_kept(unkept, cx));
            }
        }
    }

    /// `/update`: which version this is and whether a newer one is out, in the settings; `on` and `off` say whether
    /// Glut looks for one.
    pub(super) fn update(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        match rest {
            "on" => {
                self.look_for_newer(true, cx)?;
                self.say(tr!(update_on), Tone::Fine);
            }
            "off" => {
                self.look_for_newer(false, cx)?;
                self.say(tr!(update_off), Tone::Fine);
            }
            _ => self.show_about(cx),
        }
        Ok(())
    }
}
