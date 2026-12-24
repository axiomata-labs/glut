//! The owner's editor beside the window (T64c, `/ide`): each session the owner looks at is connected to the one that
//! has its folder open, so its file and selection go with their messages and the gate's questions stand there as diffs
//! too. An answer there is one to the question on the card (`glut_app::ide::Link`).

use std::sync::Arc;

use glut_app::ide::{self, Found, Look};
use glut_app::text::Tone;
use glut_app::tr;
use gpui_kit::Context;

use super::commands::of_one;
use super::{GlutWindow, Stage};
use crate::talk::{Does, Entry};

/// The editors the window knows of the owner's choice among several.
#[derive(Default)]
pub(super) struct Editors {
    /// The one they picked last, by its port: the next session in its folder takes it unasked.
    picked: Option<u16>,
    /// Those offered unasked so far.
    offered: Vec<u16>,
}

impl GlutWindow {
    /// Connects the session in the window to the editor that has its folder open, where it is to none yet: looked for
    /// as the session comes up, and again as the window comes to the front — the editor may have been opened since.
    pub(super) fn meet_editor(&mut self, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        // An arena's model reads nothing of the owner's.
        if live.passes {
            return;
        }
        match live.editor.look(&live.parts.home, &live.parts.config.cwd) {
            Look::Nothing => {}
            Look::One(found) => self.connect_editor(found),
            Look::Several(fitting) => {
                let picked = self.editors.picked;
                if let Some(found) = fitting.iter().find(|found| Some(found.port) == picked) {
                    return self.connect_editor(found.clone());
                }
                let offered = &mut self.editors.offered;
                if fitting.iter().any(|found| !offered.contains(&found.port)) {
                    offered.extend(fitting.iter().map(|found| found.port));
                    self.offer_editors(&fitting);
                    cx.notify();
                }
            }
        }
    }

    fn connect_editor(&mut self, found: Found) {
        let runtime = self.runtime.clone();
        if let Some(live) = self.live() {
            let _inside = runtime.enter();
            let reports = live.reports();
            live.editor.connect(found, reports);
        }
    }

    fn offer_editors(&mut self, fitting: &[Found]) {
        let home = self.home.clone();
        let entries = fitting.iter().map(|found| {
            let (name, about) = ide::told_apart(found, &home);
            Entry {
                name,
                about,
                now: false,
                does: Does::Runs(format!("ide on {}", found.port)),
            }
        });
        let list = of_one(tr!(ide_title), entries.collect());
        if let Some(live) = self.live() {
            live.talk.offer(list);
        }
    }

    /// `/ide`: which editor the session is connected to; `on` connects, asking among several, `off` lets go.
    pub(super) fn editor_command(&mut self, rest: &str) -> Result<(), String> {
        let Some(live) = self.live() else {
            return Ok(());
        };
        let (word, port) = rest.split_once(' ').unwrap_or((rest, ""));
        if word == "off" {
            let parts = Arc::clone(&live.parts);
            live.editor.let_go(&parts);
            self.say(tr!(ide_off), Tone::Fine);
            return Ok(());
        }
        if let ("", Some(name)) = (word, live.editor.name()) {
            self.say(tr!(ide_now, ide = name), Tone::Fine);
            return Ok(());
        }
        if !matches!(word, "" | "on") {
            return Err(tr!(ide_ways, word = glut_app::text::clean(rest)).to_string());
        }
        let mut fitting = ide::fitting(&live.parts.home, &live.parts.config.cwd);
        if let Ok(port) = port.trim().parse::<u16>() {
            fitting.retain(|found| found.port == port);
            self.editors.picked = Some(port);
        }
        match fitting.len() {
            0 => self.say(tr!(ide_none), Tone::Quiet),
            1 => {
                if let Some(live) = self.live() {
                    live.tells_editor = true;
                }
                self.connect_editor(fitting.remove(0));
            }
            _ => self.offer_editors(&fitting),
        }
        Ok(())
    }
}
