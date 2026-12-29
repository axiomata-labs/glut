use glut_app::squad::Critic;

use super::*;

/// A window whose first session leads.
struct Window {
    panes: Panes,
    _inlets: Inlets,
    home: std::path::PathBuf,
    host: Arc<dyn Host>,
}

fn made() -> (session::Parts, session::Engine) {
    let (mut parts, engine) = session::for_tests();
    let rules = glut::RuleSet::default();
    let mode = glut::permissions::Mode::AcceptEdits;
    let gate = glut::Gate::new(rules, mode, Arc::new(glut::permissions::Nobody));
    parts.tools.set_gate(Arc::new(gate));
    parts.config.agents = Arc::new(glut::agents::Catalog::default().with_glut_own());
    (parts, engine)
}

impl Window {
    fn new() -> Self {
        let (parts, engine) = made();
        let home = parts.home.clone();
        let (send, reports) = mpsc::unbounded_channel();
        let first = App::new(Arc::new(parts), engine, send);
        let (panes, inlets) = Panes::new(first, reports, true, Servers::Owner);
        Window {
            panes,
            _inlets: inlets,
            home,
            host: Arc::new(crate::Standalone),
        }
    }

    fn asks(&mut self, asked: TeamAsk) {
        self.panes.active().picker = None;
        self.panes.active().pane_request = Some(Request::Team(asked));
        // No member is built by itself here.
        let queue = std::mem::take(&mut self.panes.team.queue);
        self.panes.settle(&self.host);
        self.panes.team.queue.extend(queue);
    }

    fn types(&mut self, words: &str) {
        self.asks(TeamAsk::Typed(Asks::read(words)));
    }

    /// The lines of the list that is open.
    fn lines(&mut self) -> Vec<(String, String)> {
        let picker = self.panes.active().picker.as_ref();
        let items = picker.expect("a list").all().iter();
        items
            .map(|item| (item.label.clone(), item.detail.clone()))
            .collect()
    }

    /// Every member asked for stands, on no model a test could reach.
    fn seats(&mut self) {
        loop {
            let making = {
                let agents = agents(&mut self.panes.list);
                self.panes.team.next_helper(&agents, &Servers::Owner)
            };
            let Some(making) = making else { break };
            let (_, helper) = making.make().map_err(|(_, reason)| reason).unwrap();
            let id = self.panes.next_id;
            self.panes.next_id += 1;
            self.panes.building = Some(Building {
                goes_on: None,
                budget: None,
                looping: None,
                id,
                number: id as u8,
                resume: false,
                tree: None,
                role: None,
                background: Some(helper.queued.asked.name.clone()),
                restore: None,
                reports: mpsc::unbounded_channel().0,
                arena: None,
                task: None,
            });
            self.panes.helper_building = Some(HelperBuilding { id, helper });
            self.panes.on_built(Ok(made()));
        }
    }

    fn names(&self) -> Vec<&str> {
        let named = self.panes.list.iter();
        named.filter_map(|pane| pane.name.as_deref()).collect()
    }

    fn told(&mut self) -> String {
        let blocks = &self.panes.active().transcript.blocks;
        let last = blocks.last().map(|block| &block.kind);
        match last {
            Some(crate::transcript::Kind::Note { text, .. }) => text.clone(),
            other => panic!("no word of Glut's: {other:?}"),
        }
    }
}

#[tokio::test]
async fn the_choice_turns_line_by_line_is_kept_and_starts_a_free_team_on_its_task() {
    let mut window = Window::new();
    window.types("tidy the docs");
    let title = window.panes.active().picker.as_ref().unwrap().title.clone();
    assert!(title.contains("tidy the docs"), "{title}");
    let lines = window.lines();
    assert_eq!(lines[0].0, tr!(squad_row_start));
    assert_eq!(lines[1].1, tr!(squad_way_guided));
    window.asks(TeamAsk::Row(Row::Way));
    assert_eq!(window.lines()[1].1, tr!(squad_way_free));
    window.asks(TeamAsk::Row(Row::Critic));
    let on = Some(Runs {
        provider: "p".into(),
        model: "big".into(),
    });
    window.asks(TeamAsk::Runs(Part::Reviewer, on.clone()));
    assert!(window.lines().iter().any(|line| line.1 == "p · big"));
    let kept = crate::prefs::Prefs::load(&window.home).team.unwrap();
    assert_eq!(
        (kept.way, kept.critic, kept.reviewer_on),
        (Way::Free, Critic::Never, on)
    );
    // No member of this test's runs on a model there is.
    window.asks(TeamAsk::Runs(Part::Reviewer, None));
    window.asks(TeamAsk::Row(Row::Start));
    assert!(window.told().contains(tr!(squad_task_waits)));
    assert!(window.panes.active().queue.is_empty() && !window.panes.active().working());
    window.seats();
    assert_eq!(window.names(), ["builder", "reviewer"]);
    window.panes.settle(&window.host);
    window.panes.sync();
    let lead = window.panes.active();
    assert!(lead.working(), "the task began once everybody was here");
    // Its members stand over the lead's input, and a click on one opens it.
    let backend = ratatui::backend::TestBackend::new(120, 40);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let panes = &mut window.panes;
    let draw = |frame: &mut ratatui::Frame| crate::view::draw_panes(frame, panes);
    terminal.draw(draw).unwrap();
    let spots = window.panes.active().squad_spots.clone();
    assert_eq!(spots.len(), 2);
    let (area, id) = spots[1];
    let press = |kind| {
        crossterm::event::Event::Mouse(crossterm::event::MouseEvent {
            kind,
            column: area.x + 6,
            row: area.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        })
    };
    window
        .panes
        .active()
        .on_terminal(press(MouseEventKind::Down(MouseButton::Left)));
    window.panes.settle(&window.host);
    let front = window.panes.at(id);
    assert!(!window.panes.list[front].background);
    assert_eq!(window.panes.list[front].name.as_deref(), Some("reviewer"));
}

#[tokio::test]
async fn a_team_that_has_something_to_lose_ends_on_a_yes_and_what_was_written_there_is_kept() {
    let mut window = Window::new();
    window.types("stop");
    assert!(window.told().to_lowercase().contains("/team"));
    window.types("");
    window.asks(TeamAsk::Row(Row::Way));
    window.asks(TeamAsk::Row(Row::Start));
    window.seats();
    let at = window.panes.list.iter().position(|pane| pane.background);
    let member = &mut window.panes.list[at.unwrap()].app;
    member.input.insert_text("look at a.rs, too");
    window.panes.active().input.insert_text("later");
    window.types("stop");
    let picker = window.panes.active().picker.as_ref().unwrap();
    assert!(picker.guarded && picker.title == tr!(squad_ends_title));
    assert_eq!(window.panes.list.len(), 4);
    window.asks(TeamAsk::EndSure);
    assert_eq!(window.told(), tr!(squad_ended));
    window.panes.settle(&window.host);
    assert_eq!(window.panes.list.len(), 1);
    assert_eq!(
        window.panes.active().input.text(),
        "later\nlook at a.rs, too"
    );
    assert!(window.panes.team.squad_of(1).is_none());
    // A word for no team there is says so.
    window.types("take");
    assert!(window.told().contains("/team"));
}

#[tokio::test]
async fn the_keys_go_to_the_lead_where_a_member_goes_under_them() {
    let mut window = Window::new();
    window.types("");
    window.asks(TeamAsk::Row(Row::Way));
    window.asks(TeamAsk::Row(Row::Start));
    window.seats();
    let at = window.panes.list.iter().position(|pane| pane.background);
    let at = at.unwrap();
    let id = window.panes.list[at].id;
    window.panes.list[at].background = false;
    window.panes.grid.others.push(id);
    window.panes.reorder();
    let at = window.panes.at(id);
    window.panes.focus(at);
    assert_eq!(window.panes.list[window.panes.active].id, id);
    // No team starts in an agent's session.
    window.types("");
    window.asks(TeamAsk::Row(Row::Start));
    assert!(window.told().contains(tr!(squad_not_here)));
    // But its team ends there, which its lead tells.
    window.types("stop");
    window.asks(TeamAsk::EndSure);
    window.panes.settle(&window.host);
    assert_eq!(window.panes.list.len(), 1);
    assert_eq!(window.panes.list[window.panes.active].id, 1);
    assert_eq!(window.told(), tr!(squad_ended));
    assert_eq!(window.panes.grid.main, 1);
}

#[tokio::test]
async fn a_choice_that_could_not_start_stands_again_with_its_task() {
    let mut window = Window::new();
    window.types("tidy the docs");
    // No sandbox holds the sessions of these tests, and a guided team needs one.
    window.asks(TeamAsk::Row(Row::Start));
    let fault = tr!(squad_not_started, reason = tr!(squad_no_sandbox));
    assert_eq!(window.told(), fault);
    let title = window.panes.active().picker.as_ref().unwrap().title.clone();
    assert!(title.contains("tidy the docs"), "{title}");
    window.asks(TeamAsk::Row(Row::Way));
    window.asks(TeamAsk::Row(Row::Start));
    window.seats();
    window.panes.settle(&window.host);
    assert!(window.panes.active().working(), "it began with the task");
}

#[tokio::test]
async fn glut_says_once_that_a_team_goes_before_it_closes_or_quits() {
    let mut window = Window::new();
    window.types("");
    window.asks(TeamAsk::Row(Row::Way));
    window.asks(TeamAsk::Row(Row::Start));
    window.seats();
    assert!(!window.panes.active().would_lose(), "it works at nothing");
    window.panes.active().quit = true;
    assert!(!window.panes.quitting());
    let said = window.told();
    assert!(
        said.contains(tr!(squad_title)) && said.contains("/quit"),
        "{said}"
    );
    window.panes.active().quit = true;
    assert!(window.panes.quitting(), "said once");
    // Its pane is no longer the first: closing it ends the team too.
    let at = window.panes.list.iter().position(|pane| pane.background);
    let at = at.unwrap();
    let member = window.panes.list[at].id;
    window.panes.list[at].background = false;
    window.panes.grid.main = member;
    window.panes.grid.others.push(1);
    window.panes.reorder();
    let lead = window.panes.at(1);
    window.panes.focus(lead);
    window.panes.close();
    let said = window.told();
    assert!(
        said.contains(tr!(squad_title)) && said.contains("/close"),
        "{said}"
    );
    assert!(window.panes.close_armed.is_some());
}
