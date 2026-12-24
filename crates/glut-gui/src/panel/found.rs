//! What the sessions' conversations hold of the words in the panel's search: read once something is looked for, kept as
//! their searchable text while the field holds words, and let go with them.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use glut_app::finder::{self, Corpus, Hit};
use gpui_kit::*;
use schimmer::parts::into_sight;

use super::{Asked, SessionsPanel};
use crate::scroll;

/// The search as it stands.
#[derive(Default)]
pub(super) struct Finding {
    /// The words it is about.
    words: String,
    corpus: Option<Arc<Corpus>>,
    /// The sessions whose conversation holds them, by their id.
    hits: HashMap<String, Hit>,
    /// The sessions being read or looked through; newer words take its place.
    work: Option<Task<()>>,
}

impl Finding {
    /// What was found in the conversation of session `id`.
    pub(super) fn of(&self, id: &str) -> Option<&Hit> {
        self.hits.get(id)
    }

    /// Whether the kept sessions are still being read.
    pub(super) fn reads(&self) -> bool {
        self.work.is_some() && self.corpus.is_none() && self.hits.is_empty()
    }

    /// Whether what is found may still change.
    pub(super) fn looks(&self) -> bool {
        self.work.is_some()
    }

    pub(super) fn words(&self) -> &str {
        &self.words
    }
}

impl SessionsPanel {
    /// The words in the search's field changed, or may have: the conversations are looked through for them, off the
    /// window's thread.
    pub(super) fn look(&mut self, cx: &mut Context<Self>) {
        let words = self.search.read(cx).value().trim().to_owned();
        if words == self.finding.words {
            return;
        }
        let corpus = self.finding.corpus.take();
        self.finding = Finding::default();
        self.lit = None;
        self.look_for(words, corpus, cx);
    }

    /// The sessions were read anew: something may have been said in them. What was found stands meanwhile.
    pub(super) fn look_anew(&mut self, cx: &mut Context<Self>) {
        let words = std::mem::take(&mut self.finding.words);
        self.finding.work = None;
        self.look_for(words, None, cx);
    }

    fn look_for(&mut self, words: String, corpus: Option<Arc<Corpus>>, cx: &mut Context<Self>) {
        cx.notify();
        if words.is_empty() {
            return;
        }
        // One letter would find every session; they are read all the same, for the next.
        let enough = finder::enough(&words);
        self.finding.words.clone_from(&words);
        self.finding.corpus.clone_from(&corpus);
        // A session found by its name shows what it holds of the words, too.
        let named: Vec<String> = self
            .entries
            .values()
            .flatten()
            .map(|entry| entry.id.clone())
            .collect();
        let home = self.home.clone();
        self.finding.work = Some(cx.spawn(async move |this, cx| {
            let corpus = match corpus {
                Some(corpus) => corpus,
                None => {
                    let read = cx.background_spawn(async move { Arc::new(Corpus::read(&home)) });
                    let corpus = read.await;
                    let kept = Arc::clone(&corpus);
                    this.update(cx, |panel, _| panel.finding.corpus = Some(kept))
                        .ok();
                    corpus
                }
            };
            let looks = cx.background_spawn(async move {
                if !enough {
                    return HashMap::new();
                }
                let named: Vec<&str> = named.iter().map(String::as_str).collect();
                let hits = corpus.find(&words, None, &named, &[]);
                hits.into_iter()
                    .filter(|hit| hit.snippet.is_some())
                    .map(|hit| (hit.id.clone(), hit))
                    .collect()
            });
            let hits = looks.await;
            this.update(cx, |panel, cx| {
                panel.finding.hits = hits;
                cx.notify();
                // Last: it is this task, which ends with it.
                panel.finding.work = None;
            })
            .ok();
        }));
    }

    /// Before the list is drawn: which sessions the search shows, and which of them the arrows are on — the first,
    /// until they moved; none where the keys are elsewhere.
    pub(super) fn stand_search(&mut self, window: &Window, cx: &App) {
        self.walk = self.walked(cx);
        let there = |id: &String| self.walk.iter().any(|(_, shown)| shown == id);
        self.lit = if self.searches(window, cx) {
            let lit = self.lit.take().filter(there);
            lit.or_else(|| self.walk.first().map(|(_, id)| id.clone()))
        } else {
            None
        };
    }

    /// A key in the search's field, and whether it was the list's: ↑ and ↓ go through what was found, Enter opens the
    /// one they are on at the words, Escape empties the field.
    pub fn key_of_search(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.search.read(cx).value().is_empty() {
            return false;
        }
        match key {
            "escape" => self
                .search
                .update(cx, |field, cx| field.set_value("", window, cx)),
            "enter" => {
                let lit = self.lit.as_ref();
                let taken = self.walk.iter().find(|(_, id)| Some(id) == lit);
                if let Some((project, id)) = taken {
                    cx.emit(Asked::Open {
                        id: id.clone(),
                        project: project.clone(),
                        find: self.finding.of(id).map(|hit| hit.find.clone()),
                    });
                }
            }
            "up" | "down" => {
                let lit = self.lit.as_ref();
                let at = self.walk.iter().position(|(_, id)| Some(id) == lit);
                let to = match at {
                    Some(at) if key == "up" => at.saturating_sub(1),
                    Some(at) => (at + 1).min(self.walk.len().saturating_sub(1)),
                    None => 0,
                };
                self.lit = self.walk.get(to).map(|(_, id)| id.clone());
                self.jumps.set(true);
            }
            "pageup" | "pagedown" => {
                scroll::scrolled_by(&self.scroll, key);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The session the arrows are on, and the words in the field.
    #[cfg(test)]
    pub fn lit(&self) -> Option<&String> {
        self.lit.as_ref()
    }

    #[cfg(test)]
    pub fn words(&self, cx: &App) -> String {
        self.search.read(cx).value().to_string()
    }

    /// What brings the row the arrows are on into sight, lying over it.
    pub(super) fn jump(&self) -> impl IntoElement + use<> {
        let (jumps, area) = (Rc::clone(&self.jumps), self.scroll.clone());
        let at = canvas(
            move |bounds, window, cx| {
                if jumps.replace(false) {
                    into_sight(&area, bounds, window, cx);
                }
            },
            |_, (), _, _| {},
        );
        div().absolute().inset_0().child(at.size_full())
    }
}
