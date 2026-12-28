//! The samples of sessions that work together: what one wrote to another and heard back, a message that waits for the
//! owner, the overview's Agents tab, and the question before a session ends with its helpers.

use glut::agents::Catalog;
use glut::permissions::{Mode, Nobody};
use glut::planning::TeamPlan;
use glut::team::{Note, NoteKind};
use glut::{Gate, RuleSet};
use glut_app::squad::line::Came;
use glut_app::squad::{Choice, Part};
use glut_app::{tell, tr};

use super::*;
use crate::overview::Tab;
use crate::window::behind::Behind;

/// What the session in the window asks another.
const ASKED: &str = "The retry pause now starts at 200 ms. Please say so in the docs.";

/// A session behind the window that works on `words` in `mode`.
fn one(words: &str, project: &Path, mode: Mode) -> Live {
    let mut live = live(project);
    guard(&mut live, mode);
    live.begin(words, Vec::new());
    live
}

/// A gate that stands in `mode` before `live`, and Glut's own roles.
fn guard(live: &mut Live, mode: Mode) {
    let parts = live.parts_alone();
    let gate = Gate::new(RuleSet::default(), mode, Arc::new(Nobody));
    parts.tools.set_gate(Arc::new(gate));
    parts.config.agents = Arc::new(Catalog::default().with_glut_own());
}

/// The sessions beside the one in the window that `page` is about.
pub fn pose(view: &mut GlutWindow, page: &str, project: &Path, cx: &mut Context<GlutWindow>) {
    let Stage::Talking(live) = &mut view.stage else {
        return;
    };
    guard(live, Mode::AcceptEdits);
    if page.starts_with("team-guided") || page == "team-choose" {
        return guided(view, page, project, cx);
    }
    let mut docs = one(
        "Write the docs for the new retry setting",
        project,
        Mode::AcceptEdits,
    );
    docs.play(Some("reviewer")).ok();
    let doing = "the page about uploads".to_owned();
    docs.parts.pane_link.set_doing(Some(doing));
    let done = one("Draw the logo for the dark page", project, Mode::Plan);
    for live in [docs, done] {
        view.behind.push(Behind::posed(live, project.to_owned()));
    }
    view.sync_team(cx);
    let ids: Vec<(String, u8)> = view
        .each_live()
        .map(|live| (live.kept.id.clone(), live.seat.number))
        .collect();
    let [(shown, own), (docs, writer), (drawer, other)] = ids.as_slice() else {
        return;
    };
    match page {
        "team" => {
            let Some(live) = view.live_of(shown) else {
                return;
            };
            let mut turn = Turn { live, calls: 70 };
            turn.call(
                "tell",
                &format!(r#"{{"pane":"{writer}","text":"{ASKED}","answer":true}}"#),
                "sent",
                true,
            );
            live.ended(None, vec![Message::user("sample")]);
            let text = "Done: `docs/uploading.md` names the 200 ms, and that it doubles twice.";
            let answer = tell::wrapped_marked(*writer, text, tell::Mark::Answer(1));
            live.begin(&answer, Vec::new());
            live.ended(None, vec![Message::user("sample")]);
            let passed = tell::passed_on(*other, "The logo is in assets/dark.svg.");
            live.begin(&passed, Vec::new());
        }
        "team-card" => {
            if let Some(live) = view.live_of(shown) {
                live.ended(None, vec![Message::user("sample")]);
            }
            let (reply, _) = tokio::sync::oneshot::channel();
            let text = "The logo is ready. Shall I put it on the start page too, or do you change that file \
                        right now?";
            let report = Report::Tell {
                to: Some(own.to_string()),
                text: text.into(),
                notify: false,
                answer: false,
                reply,
            };
            view.heard(drawer, report, cx);
            view.sync_team(cx);
        }
        "team-agents" | "team-visit" => {
            for (id, cost) in [(shown, 0.4218), (docs, 0.1893), (drawer, 0.0312)] {
                if let Some(live) = view.live_of(id) {
                    live.kept.cost = Some(cost);
                }
            }
            if let Some(live) = view.live_of(docs) {
                overview::agents(live);
            }
            if let Some(live) = view.live_of(drawer) {
                let mut turn = Turn { live, calls: 90 };
                turn.ask("bash", "git push origin logo", &["git push *"]);
            }
            let overlap = tr!(overlap_file, file = "src/upload.rs", other = "Logo");
            for (from, to, kind, text) in [
                (*own, *writer, NoteKind::Request(1), ASKED),
                (
                    *writer,
                    *own,
                    NoteKind::Answer(1),
                    "Done: docs/uploading.md names the 200 ms, and that it doubles twice.",
                ),
                (
                    *own,
                    *other,
                    NoteKind::Message,
                    "The start page is mine until noon.",
                ),
                (0, *own, NoteKind::Overlap, &overlap),
            ] {
                let from = match from {
                    0 => "glut".to_owned(),
                    from => format!("pane {from}"),
                };
                let to = format!("pane {to}");
                let note = Note::now(&from, &to, kind, text);
                let names = |number: u8| {
                    let names = [(own, "Retry the upload"), (writer, "Docs"), (other, "Logo")];
                    let named = names.iter().find(|(of, _)| **of == number);
                    named.map(|(_, name)| (*name).to_owned())
                };
                view.said.keep(note, names);
            }
            view.overview.of(shown);
            view.show_overview(Tab::Agents, cx);
            view.overview.called = true;
            if page == "team-visit" {
                view.visit(drawer, cx);
            }
        }
        _ => view.close_or_ask(docs, false, cx),
    }
}

/// A guided team over the field of its lead: a builder at work, the others waiting; `team-guided-word`: it stands still
/// and waits for the owner. `team-choose`: the dialog it is started in.
fn guided(view: &mut GlutWindow, page: &str, project: &Path, cx: &mut Context<GlutWindow>) {
    if page == "team-choose" {
        let task = "Uploads go on after a lost connection";
        return view.team_command(task, cx).unwrap_or_default();
    }
    let members = [
        (Part::Builder(0), 0.1893),
        (Part::Builder(1), 0.),
        (Part::Reviewer, 0.0312),
        (Part::Critic, 0.0174),
    ];
    let mut seats = Vec::new();
    for (part, cost) in members {
        let mut live = one(
            &format!("{} · Retry the upload", part.shown()),
            project,
            Mode::AcceptEdits,
        );
        live.seat.name = Some(part.shown());
        live.kept.cost = Some(cost);
        if part == Part::Builder(0) && page == "team-guided" {
            let mut turn = Turn {
                live: &mut live,
                calls: 90,
            };
            turn.starts("bash", r#"{"command":"cargo test --lib upload"}"#);
        } else {
            live.ended(None, vec![Message::user("sample")]);
        }
        seats.push(live.seat.id);
        view.behind.push(Behind::posed(live, project.to_owned()));
    }
    let Some(live) = view.live() else { return };
    live.kept.cost = Some(0.4218);
    live.ended(None, vec![Message::user("sample")]);
    let lead = live.seat.id;
    let plan = TeamPlan {
        plan: "1. Keep how far an upload came. 2. Go on from there.".into(),
        ..TeamPlan::default()
    };
    let mut came = vec![
        Came::Plan(Box::new(plan)),
        Came::Approved,
        Came::Ready(Ok(())),
    ];
    if page == "team-guided-word" {
        let why = "the provider did not answer".to_owned();
        came.push(Came::Silent(Part::Builder(0), why));
    }
    let choice = Choice {
        builders: 2,
        ..Choice::default()
    };
    view.team.poses_squad(lead, choice, seats, came);
    view.sync_team(cx);
}
