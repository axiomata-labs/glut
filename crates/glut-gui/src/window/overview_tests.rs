//! The overview in a real window of GPUI's: opened and folded away, beside the conversation and in its place, its
//! to-dos ticked and added, an agent looked into, an allowance taken back — and a card, which always goes before it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use glut::permissions::{Answer, AnswerFuture, AskRequest, Asker};
use glut::talks::{Talk, Talks};
use glut::{Access, Event, Gate, Message, Mode, RuleSet};
use glut_app::session::Report;
use glut_app::store;
use gpui_kit::{Focusable as _, KeyUpEvent, Keystroke, Modifiers, TestAppContext, px, size};
use tokio::sync::oneshot::Receiver;

use super::card_tests::{Opened, scratch, settle};
use super::commands::Question;
use super::overview::Stands;
use super::{PageKind, Stage};
use crate::live::tests::asked;
use crate::look;
use crate::overview::{Tab, Who};

const TOGGLE: &str = if cfg!(target_os = "macos") {
    "alt-cmd-b"
} else {
    "ctrl-alt-b"
};

/// A window with room for both, whose session works in a folder of its own with `todos` in its `TODO.md`.
pub(super) fn opened<'a>(
    name: &str,
    todos: Option<&str>,
    cx: &'a mut TestAppContext,
) -> (Opened<'a>, Work) {
    let folder = scratch(&format!("overview-{name}"));
    let project = folder.join("project");
    std::fs::create_dir_all(&project).expect("a project");
    if let Some(todos) = todos {
        std::fs::write(project.join("TODO.md"), todos).expect("written");
    }
    let mut opened = Opened::talking(cx);
    opened.visual.simulate_resize(size(px(1280.), px(860.)));
    let home = folder.clone();
    opened.visual.update(|window, cx| {
        look::start(home, cx);
        look::fit(window.viewport_size(), cx);
    });
    let cwd = project.clone();
    opened.live(|live| live.parts_alone().config.cwd = cwd);
    opened.visual.run_until_parked();
    (opened, Work { folder, project })
}

/// The folder of a test, gone with it.
pub(super) struct Work {
    folder: PathBuf,
    pub(super) project: PathBuf,
}

impl Work {
    pub(super) fn writes(&self, name: &str, text: &str) {
        let at = self.project.join(name);
        std::fs::create_dir_all(at.parent().expect("a folder")).expect("made");
        written(&at, text);
    }

    fn todos(&self) -> String {
        std::fs::read_to_string(self.project.join("TODO.md")).expect("a TODO.md")
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.folder).ok();
    }
}

impl Opened<'_> {
    /// The Agents tab beside the conversation, whatever stands in the field.
    fn opens_agents(&mut self) {
        self.view.update(self.visual, |view, cx| {
            look::set_overview(false, Tab::Agents, cx);
            view.sync_team(cx);
            cx.notify();
        });
        self.visual.run_until_parked();
        assert_eq!(self.stands(), (Stands::Beside, Tab::Agents));
    }

    /// The rows of the Agents tab: the names, and what stands under them of the sessions.
    fn names(&mut self) -> Vec<(String, String)> {
        self.view.read_with(self.visual, |view, cx| {
            let crew = view.crew(cx);
            let rows = glut_app::crew::rows(&crew.here).into_iter();
            let rows = rows.map(|(_, one)| match &one.at {
                Who::Mate(mate) => (mate.name.clone(), mate.about.clone()),
                Who::Agent(sent) => (sent.call.target.clone(), String::new()),
            });
            rows.collect()
        })
    }

    /// Whether the session in the window is shown for its question alone.
    fn visits(&mut self) -> bool {
        self.view
            .update(self.visual, |view, cx| view.visit_over(cx).is_some())
    }

    fn stands(&mut self) -> (Stands, Tab) {
        self.view.read_with(self.visual, |view, cx| {
            (view.overview_stands(cx), look::now(cx).overview_tab)
        })
    }

    /// One after the other, each let go again.
    pub(super) fn strikes_keys(&mut self, keys: &'static str) {
        for key in keys.split(' ') {
            self.visual.simulate_keystrokes(key);
            self.visual.simulate_event(KeyUpEvent {
                keystroke: Keystroke::parse(key).expect("a key"),
            });
        }
        self.visual.run_until_parked();
    }

    pub(super) fn clicks(&mut self, what: &'static str) {
        let there = self.visual.debug_bounds(what);
        let there = there.unwrap_or_else(|| panic!("no {what}"));
        self.visual
            .simulate_click(there.center(), Modifiers::default());
        self.visual.run_until_parked();
    }

    /// Clicks into the field for a new to-do and writes `words`.
    fn writes_todo_of(&mut self, words: &str) {
        self.view.update_in(self.visual, |view, window, cx| {
            view.overview.item.focus_handle(cx).focus(window, cx);
        });
        self.visual.simulate_input(words);
        self.visual.run_until_parked();
    }

    /// The window is wide enough for the overview beside the conversation, and keeps how it stands.
    pub(super) fn has_room(&mut self) {
        self.visual.simulate_resize(size(px(1500.), px(900.)));
        let home = self.home_of();
        self.visual.update(|_, cx| look::start(home, cx));
        self.visual.run_until_parked();
    }

    pub(super) fn turns_to(&mut self, tab: Tab) {
        self.view
            .update(self.visual, |view, cx| view.turn_tab(tab, cx));
        self.visual.run_until_parked();
    }

    /// The overview stands at the to-dos, and `words` of a new one are begun.
    pub(super) fn sends_todo_words(&mut self, words: &str) {
        self.view.update_in(self.visual, |view, window, cx| {
            view.show_overview(Tab::Todos, cx);
            view.overview.item.focus_handle(cx).focus(window, cx);
        });
        self.visual.run_until_parked();
        self.visual.simulate_input(words);
    }

    fn writes_message(&mut self) -> bool {
        self.view.update_in(self.visual, |view, window, cx| {
            view.input.focus_handle(cx).is_focused(window)
        })
    }

    fn fault(&mut self) -> Option<String> {
        self.view
            .read_with(self.visual, |view, _| view.overview.fault.clone())
    }

    /// A question whose details stand beside the conversation where there is room.
    fn asks_about_glut_file(&mut self) -> Receiver<Answer> {
        let (request, answer, reply) = asked(
            glut::tools::glut_files::NAME,
            "settings.json\n{\"mode\": 1}",
        );
        self.view.update(self.visual, |view, cx| {
            view.report(Report::Ask(request, reply), cx);
        });
        self.visual.run_until_parked();
        answer
    }

    /// An agent at work, sent by the turn under way.
    fn sends_an_agent(&mut self) {
        self.live(|live| {
            let task = r#"{"description":"Look at the tests","prompt":"Which are slow?"}"#;
            live.talk.event(&Event::tool_call(1, "a1", "task", task));
            live.talk.event(&Event::Sub {
                depth: 1,
                task: Some("a1".into()),
                event: Box::new(Event::AssistantText {
                    turn: 1,
                    text: "I look.".into(),
                }),
            });
        });
        self.view.update(self.visual, |_, cx| cx.notify());
        self.visual.run_until_parked();
    }
}

/// Says "always" to every question.
struct Always;

impl Asker for Always {
    fn ask<'a>(&'a self, _request: &'a AskRequest) -> AnswerFuture<'a> {
        Box::pin(async { Answer::AllowAlways })
    }
}

fn written(at: &Path, text: &str) {
    std::fs::write(at, text).expect("written");
}

#[gpui_kit::test]
fn its_key_opens_it_and_folds_it_away_and_a_command_opens_its_tab(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("keys", None, cx);
    assert_eq!(opened.stands().0, Stands::Not, "folded at first");
    opened.strikes_keys(TOGGLE);
    assert_eq!(opened.stands(), (Stands::Beside, Tab::Plan));
    assert!(opened.visual.debug_bounds("overview").is_some());
    opened.strikes_keys(TOGGLE);
    assert_eq!(opened.stands().0, Stands::Not);
    for (command, tab) in [
        ("/gate", Tab::Gate),
        ("/meter", Tab::Usage),
        ("/agents", Tab::Agents),
        ("/todo", Tab::Todos),
        ("/plan", Tab::Plan),
    ] {
        opened.sends(command);
        assert_eq!(opened.stands(), (Stands::Beside, tab), "{command}");
    }
    // What has the keys in it gives them back as the window grows too narrow for it.
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.overview.focus.focus(window, cx);
    });
    opened.visual.run_until_parked();
    opened.visual.simulate_resize(size(px(700.), px(620.)));
    opened.visual.run_until_parked();
    assert!(opened.writes_message());
    opened.visual.simulate_resize(size(px(1280.), px(860.)));
    opened.visual.run_until_parked();
    // From another page it is gone to.
    let turned = |view: &mut super::GlutWindow, cx: &mut gpui_kit::Context<_>| {
        view.turn_to(PageKind::Settings, cx);
    };
    opened.view.update(opened.visual, turned);
    opened.visual.run_until_parked();
    assert_eq!(opened.stands().0, Stands::Not);
    opened.strikes_keys(TOGGLE);
    assert_eq!(opened.stands(), (Stands::Beside, Tab::Plan));
}

#[gpui_kit::test]
fn todos_are_ticked_and_added_in_the_projects_own_file(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("todos", Some("# Mine\n\n- [ ] one\n- [x] two\n"), cx);
    opened.sends("/todo");
    opened.clicks("todo");
    assert_eq!(work.todos(), "# Mine\n\n- [x] one\n- [x] two\n");
    opened.writes_todo_of("three");
    opened.enter();
    assert!(work.todos().contains("- [ ] three"), "{}", work.todos());
    let field = |opened: &mut Opened| {
        opened.view.read_with(opened.visual, |view, cx| {
            view.overview.item.read(cx).value().to_string()
        })
    };
    assert_eq!(field(&mut opened), "", "ready for the next");
    // Escape empties the field, then gives the keys back to the message; the overview stays.
    opened.writes_todo_of("four");
    opened.strikes_keys("escape");
    assert_eq!(field(&mut opened), "");
    opened.strikes_keys("escape");
    assert!(opened.writes_message());
    assert_eq!(opened.stands().0, Stands::Beside);
    assert_eq!(opened.fault(), None);
}

#[gpui_kit::test]
fn a_file_changed_meanwhile_is_not_written_over(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("changed", Some("- [ ] one\n- [ ] two\n"), cx);
    opened.sends("/todo");
    let file = work.project.join("TODO.md");
    written(&file, "- [ ] none of them\n- [ ] other\n");
    opened
        .view
        .update(opened.visual, |view, cx| view.tick(1, cx));
    assert_eq!(work.todos(), "- [ ] none of them\n- [ ] other\n");
    assert!(opened.fault().is_some(), "it says so");
    // An editor's change shows by itself.
    written(&file, "- [ ] by an editor\n");
    opened
        .visual
        .executor()
        .advance_clock(Duration::from_secs(3));
    opened.visual.run_until_parked();
    let open = opened
        .view
        .read_with(opened.visual, |view, _| view.overview.todos.open());
    assert_eq!(open, 1);
}

#[gpui_kit::test]
fn ticked_ones_go_only_with_the_owners_word(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("clean", Some("- [ ] one\n- [x] two\n"), cx);
    let asks = |opened: &mut Opened| {
        opened.view.read_with(opened.visual, |view, _| {
            matches!(view.asking, Some(Question::DropTodos))
        })
    };
    opened.sends("/todo clean");
    assert!(asks(&mut opened));
    settle();
    opened.strikes_keys("escape");
    assert!(!asks(&mut opened));
    assert!(work.todos().contains("two"));
    opened.sends("/todo clean");
    settle();
    opened.strikes("enter");
    assert!(!asks(&mut opened));
    assert_eq!(work.todos(), "- [ ] one\n");
    opened.sends("/todo clean");
    assert!(!asks(&mut opened), "nothing is ticked");
    opened.sends("/todo buy straw");
    assert!(work.todos().contains("- [ ] buy straw"));
}

#[gpui_kit::test]
fn in_a_narrow_window_it_stands_in_the_conversations_place(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("narrow", Some("- [ ] one\n"), cx);
    opened.visual.simulate_resize(size(px(700.), px(620.)));
    opened.visual.run_until_parked();
    assert_eq!(opened.stands().0, Stands::Not);
    opened.strikes_keys(TOGGLE);
    assert_eq!(opened.stands().0, Stands::Over);
    assert!(opened.visual.debug_bounds("field").is_none());
    opened.strikes_keys("escape");
    assert_eq!(opened.stands().0, Stands::Not);
    assert!(opened.writes_message());
    // The key of its tab leads there, and back again.
    opened.turns_to(Tab::Todos);
    assert_eq!(opened.stands(), (Stands::Over, Tab::Todos));
    opened.strikes_keys("x");
    assert_eq!(opened.typed(), "", "what stands there has no use for it");
    opened.turns_to(Tab::Todos);
    assert_eq!(opened.stands().0, Stands::Not);
    // Wherever the keys are: it stands before everything they could be in.
    opened.turns_to(Tab::Todos);
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.focus.focus(window, cx);
    });
    opened.turns_to(Tab::Todos);
    assert_eq!(opened.stands().0, Stands::Not);
    // The search is the conversation's: it comes back for it.
    opened.strikes_keys(TOGGLE);
    opened.strikes_keys(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    });
    assert_eq!(opened.stands().0, Stands::Not);
    assert!(opened.visual.debug_bounds("find").is_some());
    opened.strikes_keys("escape");
    // And so does a question.
    opened.strikes_keys(TOGGLE);
    let mut answer = opened.ask("cargo test");
    assert_eq!(opened.stands().0, Stands::Not);
    settle();
    opened.strikes_keys("y");
    assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
}

#[gpui_kit::test]
fn what_is_written_in_a_todo_answers_no_card(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("card", Some("- [ ] one\n"), cx);
    opened.sends("/todo");
    opened.writes_todo_of("b");
    let mut answer = opened.ask("cargo test");
    settle();
    opened.visual.simulate_input("uy");
    opened.visual.run_until_parked();
    assert!(answer.try_recv().is_err(), "the letters are the field's");
    opened.enter();
    assert!(work.todos().contains("- [ ] buy"));
    assert!(answer.try_recv().is_err());
    // A press on the card counts at once: it stood in sight all along.
    opened.click_once();
    opened.visual.run_until_parked();
    assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
}

#[gpui_kit::test]
fn an_agent_is_looked_into_and_left_again(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("agent", None, cx);
    opened.sends_an_agent();
    opened.sends("/agents");
    let looks = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.overview.agent.is_some())
    };
    opened.clicks("agent-0");
    assert!(looks(&mut opened));
    opened.strikes_keys("escape");
    assert!(!looks(&mut opened), "back to all of them");
    opened.clicks("agent-0");
    opened
        .view
        .update(opened.visual, |view, cx| view.pick_tab(Tab::Agents, cx));
    assert!(!looks(&mut opened), "its tab again");
    // Another session's agents are others.
    opened.clicks("agent-0");
    opened.live(|live| live.kept.id = "another".into());
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    assert!(!looks(&mut opened));
}

/// An agent that is done goes on as a session of its own, with what the one that sent it may do.
#[gpui_kit::test]
fn an_agent_that_is_done_goes_on_as_a_session(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("goes-on", None, cx);
    let gate = Gate::new(RuleSet::default(), Mode::AcceptEdits, Arc::new(Always));
    let talks = Talks::default();
    let known = talks.clone();
    opened.live(|live| {
        let parts = live.parts_alone();
        parts.tools.set_gate(Arc::new(gate));
        parts.config.talks = Some(known);
        live.kept.cwd.clone_from(&work.project);
    });
    opened.sends_an_agent();
    opened.sends("/agents");
    opened.clicks("agent-0");
    let offered = |opened: &mut Opened| {
        opened.view.update(opened.visual, |_, cx| cx.notify());
        opened.visual.run_until_parked();
        opened.visual.debug_bounds("agent-go-on").is_some()
    };
    let talk = Talk {
        id: "a1".into(),
        number: None,
        label: "Look at the tests".into(),
        prompt: "Which are slow?".into(),
        agent: None,
        in_copy: false,
        messages: vec![Message::user("Which are slow?")],
    };
    talks.keep(talk.clone());
    assert!(!offered(&mut opened), "it still works");
    opened.live(|live| {
        let ended = Event::tool_result(1, "a1", "task", true, "The first.");
        live.talk.event(&ended);
    });
    talks.forget();
    assert!(!offered(&mut opened), "nobody knows what it said");
    talks.keep(talk.clone());
    assert!(offered(&mut opened));
    // Gone back, a call that stays may have the id of one cut off.
    opened.live(|live| {
        let conversation = live.kept.conversation.clone();
        live.kept.marks = vec![store::Mark {
            at: Some(conversation.len()),
            prompt: "more".into(),
            run: None,
        }];
        live.kept.conversation.push(Message::user("more"));
        let shown = std::mem::take(&mut live.talk);
        live.rewind(0, true, false).expect("back");
        live.talk = shown;
    });
    assert!(!talks.has("a1", None) && !offered(&mut opened));
    talks.keep(talk);
    assert!(offered(&mut opened));
    let of = opened.live(|live| live.kept.id.clone());
    opened.clicks("agent-go-on");
    opened.view.read_with(opened.visual, |view, _| {
        let Stage::Starting(wanted) = &view.stage else {
            panic!("its session begins");
        };
        let kept = wanted.kept.as_ref().expect("with what it said");
        assert_eq!(kept.parent.as_deref(), Some(of.as_str()));
        assert_eq!(kept.title, "Look at the tests");
        assert!(wanted.held.is_some() && wanted.on.is_none());
        let rights = view.stood.get(&kept.id).expect("what it may do");
        assert_eq!(rights.mode, Some(Mode::AcceptEdits));
    });
}

#[gpui_kit::test]
fn an_allowance_is_taken_back(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("allowance", None, cx);
    let gate = Arc::new(Gate::new(
        RuleSet::default(),
        Mode::AcceptEdits,
        Arc::new(Always),
    ));
    let access = Access::Bash {
        command: "make fixtures".into(),
        folder: "/tmp".into(),
        unsandboxed: false,
        sandboxed: false,
    };
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime")
        .block_on(gate.judge("bash", &access))
        .expect("allowed");
    let behind = gate.clone();
    opened.live(|live| {
        let parts = live.parts_alone();
        parts.tools.set_gate(behind);
    });
    assert_eq!(gate.granted().len(), 1);
    opened.sends("/gate");
    opened.clicks("take-back-0");
    assert!(gate.granted().is_empty());
    assert!(opened.told().contains("make fixtures"));
}

/// The words of the to-dos shown, in their order, and whether each is ticked.
fn shown(opened: &mut Opened) -> Vec<(String, bool)> {
    use glut_app::todos::{Kind, Row};
    opened.view.read_with(opened.visual, |view, _| {
        let todos = &view.overview.todos;
        let rows = todos.rows().into_iter();
        rows.filter_map(|row| match row {
            Row::Item(line) => match todos.line(line) {
                Some(Kind::Item { text, done, .. }) => Some((text.clone(), *done)),
                _ => None,
            },
            _ => None,
        })
        .collect()
    })
}

fn ticks(shown: &[(&str, bool)]) -> Vec<(String, bool)> {
    let shown = shown.iter();
    shown
        .map(|(text, done)| ((*text).to_owned(), *done))
        .collect()
}

#[gpui_kit::test]
fn a_todo_ticked_stays_where_it_is_and_the_message_goes_on(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("stays", Some("- [ ] one\n- [ ] two\n"), cx);
    opened.sends("/todo");
    opened.writes("abc");
    let first = opened.visual.debug_bounds("todo").expect("a to-do");
    // Its last one drawn is the one found by the name.
    opened.clicks("todo");
    opened.visual.simulate_input("def");
    assert_eq!(opened.typed(), "abcdef", "the message goes on");
    assert_eq!(
        shown(&mut opened),
        ticks(&[("one", false), ("two", true)]),
        "in its place"
    );
    assert_eq!(opened.visual.debug_bounds("todo"), Some(first));
    // The same place again takes it back; it ticks no other.
    opened.clicks("todo");
    assert_eq!(work.todos(), "- [ ] one\n- [ ] two\n");
    opened.clicks("todo");
    opened
        .view
        .update(opened.visual, |view, cx| view.pick_tab(Tab::Plan, cx));
    opened.sends("/todo");
    assert_eq!(shown(&mut opened), ticks(&[("one", false)]), "gone since");
}

#[gpui_kit::test]
fn with_the_keys_a_todo_is_ticked_and_the_next_one_reached(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("arrows", Some("- [ ] one\n- [ ] two\n"), cx);
    opened.sends("/todo");
    // On the last one, as ⇥ would bring the owner there.
    opened.clicks("todo");
    opened.clicks("todo");
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.overview.item.focus_handle(cx).focus(window, cx);
        window.focus_prev(cx);
    });
    opened.visual.run_until_parked();
    opened.strikes("space");
    assert_eq!(work.todos(), "- [ ] one\n- [x] two\n");
    opened.strikes_keys("up");
    opened.strikes("space");
    assert_eq!(work.todos(), "- [x] one\n- [x] two\n");
    // A letter is the message's.
    opened.strikes_keys("h");
    assert_eq!(opened.typed(), "h");
    assert!(opened.writes_message());
}

#[gpui_kit::test]
fn what_had_the_keys_and_went_leaves_them_in_the_overview(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("lost", None, cx);
    opened.sends_an_agent();
    opened.sends("/agents");
    opened.clicks("agent-0");
    let has_keys = |opened: &mut Opened| {
        opened.view.update_in(opened.visual, |view, window, _| {
            view.overview.focus.is_focused(window)
        })
    };
    assert!(has_keys(&mut opened), "its row is gone");
    opened.visual.simulate_input("ok");
    assert_eq!(opened.typed(), "ok", "a message begun there");
}

#[gpui_kit::test]
fn a_question_with_details_takes_no_todo_from_under_the_hands(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("held", Some("- [ ] one\n"), cx);
    opened.sends("/todo");
    opened.writes_todo_of("bu");
    let mut answer = opened.asks_about_glut_file();
    settle();
    opened.visual.simulate_input("y straw");
    opened.enter();
    assert!(answer.try_recv().is_err());
    assert!(work.todos().contains("- [ ] buy straw"));
    assert_eq!(opened.stands().0, Stands::Beside);
    let beside = opened
        .view
        .update(opened.visual, |view, cx| view.details(cx).is_some());
    assert!(!beside, "on its card");
    // Out of the field the card has the keys, a moment later.
    opened.strikes_keys("escape");
    opened.strikes_keys("n");
    assert!(answer.try_recv().is_err());
    settle();
    opened.strikes_keys("n");
    assert_eq!(answer.try_recv().ok(), Some(Answer::Deny));
}

#[gpui_kit::test]
fn before_the_conversation_a_question_waits_until_the_todo_is_written(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("behind", Some("- [ ] one\n"), cx);
    opened.visual.simulate_resize(size(px(700.), px(620.)));
    opened.visual.run_until_parked();
    opened.sends("/todo");
    assert_eq!(opened.stands(), (Stands::Over, Tab::Todos));
    opened.writes_todo_of("bu");
    let mut answer = opened.ask("cargo test");
    settle();
    opened.visual.simulate_input("y");
    opened.enter();
    assert!(work.todos().contains("- [ ] buy"));
    assert_eq!(opened.stands().0, Stands::Over);
    assert!(answer.try_recv().is_err());
    opened.strikes_keys("escape");
    assert_eq!(opened.stands().0, Stands::Not, "the card is before them");
    opened.strikes_keys("y");
    assert!(answer.try_recv().is_err(), "seen only now");
    settle();
    opened.strikes_keys("y");
    assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
}

#[gpui_kit::test]
fn who_goes_to_the_conversation_sees_it(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("called", None, cx);
    opened.visual.simulate_resize(size(px(700.), px(620.)));
    opened.visual.run_until_parked();
    let turn = |opened: &mut Opened, page: PageKind| {
        opened
            .view
            .update(opened.visual, |view, cx| view.turn_to(page, cx));
        opened.visual.run_until_parked();
    };
    opened.strikes_keys(TOGGLE);
    turn(&mut opened, PageKind::Settings);
    turn(&mut opened, PageKind::Conversation);
    assert_eq!(opened.stands().0, Stands::Not);
    opened.strikes_keys(TOGGLE);
    turn(&mut opened, PageKind::Settings);
    opened.strikes_keys(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    });
    assert!(opened.visual.debug_bounds("find").is_some());
    opened.strikes_keys("escape");
    // Another session's conversation is what one goes there for.
    opened.strikes_keys(TOGGLE);
    opened.live(|live| live.kept.id = "another".into());
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    assert_eq!(opened.stands().0, Stands::Not);
}

#[gpui_kit::test]
fn a_todo_begun_for_one_project_waits_there(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("drafts", Some("- [ ] one\n"), cx);
    opened.sends("/todo");
    opened.writes_todo_of("for the first");
    let other = work.folder.join("other");
    std::fs::create_dir_all(&other).expect("another project");
    let goes_to = |opened: &mut Opened, folder: &Path| {
        let folder = folder.to_path_buf();
        opened.live(|live| live.parts_alone().config.cwd = folder);
        opened.view.update(opened.visual, |_, cx| cx.notify());
        opened.visual.run_until_parked();
        opened.view.read_with(opened.visual, |view, cx| {
            view.overview.item.read(cx).value().to_string()
        })
    };
    assert_eq!(goes_to(&mut opened, &other), "");
    assert_eq!(goes_to(&mut opened, &work.project), "for the first");
}

#[gpui_kit::test]
fn what_failed_is_told_until_it_is_closed_or_left(cx: &mut TestAppContext) {
    let (mut opened, work) = opened("fault", Some("- [ ] one\n"), cx);
    opened.sends("/todo");
    let file = work.project.join("TODO.md");
    let mut rights = file.metadata().expect("the list").permissions();
    rights.set_readonly(true);
    std::fs::set_permissions(&file, rights).expect("read-only");
    opened.clicks("todo");
    assert_eq!(work.todos(), "- [ ] one\n", "the owner's own word");
    assert!(opened.fault().is_some());
    opened
        .view
        .update(opened.visual, |view, cx| view.pick_tab(Tab::Plan, cx));
    assert_eq!(opened.fault(), None);
}

/// A press on a session of the list that asks shows it for its answer alone: its own card stands before the owner, by
/// its own rules, and the answer leads back.
#[gpui_kit::test]
fn a_hidden_sessions_question_is_answered_from_the_list_and_leads_back(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("visit", None, cx);
    opened.sends("fix the test");
    let asks = opened.shown();
    let mine = opened.shows_another();
    let mut answer = opened.asks_of(&asks, "cargo test");
    opened.writes("half a thought");
    opened.opens_agents();
    let named = opened.names();
    assert_eq!(named.len(), 2, "{named:?}");
    assert!(named[0].0.contains("fix the test") && named[0].1.contains("cargo test"));
    opened.clicks("crew-here-0");
    assert_eq!(opened.shown(), asks);
    assert!(opened.visits());
    opened.strikes_keys("y");
    assert!(answer.try_recv().is_err(), "seen only now");
    settle();
    opened.strikes_keys("y");
    assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
    assert_eq!(opened.shown(), mine, "back where the owner was");
    assert!(!opened.visits());
    assert_eq!(opened.typed(), "half a thought");
}

#[gpui_kit::test]
fn a_visit_ends_unanswered_or_becomes_a_stay(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("stay", None, cx);
    opened.sends("fix the test");
    let asks = opened.shown();
    let mine = opened.shows_another();
    let mut answer = opened.asks_of(&asks, "cargo test");
    opened.opens_agents();
    opened.clicks("crew-here-0");
    opened
        .view
        .update(opened.visual, |view, cx| view.end_visit(cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), mine);
    assert!(answer.try_recv().is_err(), "the question stays open");
    // Whoever goes elsewhere meanwhile, or came another way, is led nowhere by an answer.
    opened.clicks("crew-here-0");
    opened.brings(&mine);
    opened.brings(&asks);
    assert!(!opened.visits());
    settle();
    opened.strikes_keys("y");
    assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
    assert_eq!(opened.shown(), asks);
}

/// Another session's subagent is looked into in its own session.
#[gpui_kit::test]
fn another_sessions_agent_is_listed_under_it_and_opened_there(cx: &mut TestAppContext) {
    let (mut opened, _work) = opened("theirs", None, cx);
    opened.sends("fix the test");
    opened.sends_an_agent();
    let first = opened.shown();
    opened.shows_another();
    opened.opens_agents();
    let named = opened.names();
    assert_eq!(named.len(), 3, "both sessions and the agent: {named:?}");
    opened.clicks("agent-0");
    assert_eq!(opened.shown(), first);
    let looks = opened.view.read_with(opened.visual, |view, _| {
        view.overview.agent.is_some() && view.visit.is_none()
    });
    assert!(looks);
}
