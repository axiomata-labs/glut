//! The Plugins tab (plugins step 5, plans glut-plugins P3): the owner's plugins, each with its rights, whether it
//! updates itself, its step back, the allowances its cards were given ("always"), its page and its latest log lines.
//! `glut plugin` does the same from the shell, through the same functions (`glut::cli::plugin`).
//!
//! The tab works on plugins of its own, opened beside the sessions' (`glut::plugins::owners`): what it installs, a
//! session already running sees at its next start — a plugin never changes during a run (P4). A plugin's page runs
//! with no session (`glut::plugins::page`): it reaches neither a command nor a file through Glut, and the model never
//! sees it. Only the owner's keys act here; what may take long — a page, a look for an update, an install — runs
//! beside the screen and comes back as a [`Step`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use glut_app::plugins::{self, Offer, Plugins, Shown, one_line, ui};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use tokio::sync::mpsc;

use crate::session::Report;
pub use crate::session::Step;
use crate::theme;
use crate::transcript::{clean, cut, wrap};

/// How long what the tab read stays: the plugins are read again after it while the tab is drawn.
const FRESH: Duration = Duration::from_secs(2);
/// How many of a plugin's latest log lines its view shows.
const LOG_LINES: usize = 5;
/// How deep a page's blocks are indented, per level.
const INDENT: usize = 2;
/// How long a question stands before a key may answer it: a key pressed for something else as it appeared is not
/// its answer.
const ANSWERABLE_AFTER: Duration = Duration::from_millis(400);

/// A question the next key answers, about the plugin it names — never another one the list moved under it: `y` says
/// yes, any other key no.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asking {
    /// Remove the plugin and what it stored.
    Remove(String),
    /// Go back to the version before.
    Back(String),
    /// Install an update that asks for more than the installed version, its reasons shown.
    Update(String),
    /// Install what the owner named, what it is and asks for shown.
    Install(String),
}

/// The opened plugin's page and what the owner typed into its fields since.
struct PageShown {
    id: String,
    /// The number of the latest request for it.
    asked: u64,
    /// `None` while it is being asked for.
    page: Option<Result<ui::Page, String>>,
    fields: HashMap<String, String>,
    /// What it offers the model, a line each.
    tools: Vec<String>,
}

/// What the cursor of an opened plugin can rest on.
#[derive(Debug, Clone, PartialEq)]
enum Item {
    Right(String),
    Auto,
    Back,
    Allowed(String),
    /// A switch, a button, a field or a choice of its page, by its block's place.
    Control(usize),
}

/// The tab's plugins, and where its keys stand.
#[derive(Default)]
pub struct Shelf {
    /// Whether the tab's list takes the keys rather than the input.
    pub keys: bool,
    /// The chosen plugin, by its place in the list.
    pub chosen: usize,
    /// The chosen plugin opened, and the row under the cursor in it.
    pub opened: Option<usize>,
    /// A question the next key answers.
    pub asking: Option<Asking>,
    /// The field the typed keys go to, and its text as typed so far.
    pub editing: Option<(String, String)>,
    /// A look or a change runs beside the screen: what the tab says meanwhile.
    pub busy: Option<String>,
    /// Why the tab's plugins did not open.
    pub fault: Option<String>,
    plugins: Option<Arc<Plugins>>,
    /// `~/.glut/plugins`, where the allowances lie.
    root: Option<PathBuf>,
    opening: bool,
    /// Opening was tried: a failure is not tried again at every frame, only when the owner asks (`/plugins`).
    tried: bool,
    /// When the question in `asking` first stood.
    asked_at: Option<Instant>,
    /// Requests for pages so far.
    asks: u64,
    rows: Vec<Shown>,
    read: Option<Instant>,
    page: Option<PageShown>,
    /// An update that asks for more, or a plugin to install, waiting for the owner's `y`.
    offer: Option<Offer>,
}

impl Shelf {
    /// The plugins read again, unless they were a moment ago; the tab's own plugins opened, beside the screen, the
    /// first time — none where the owner has no plugins folder.
    pub fn refresh(&mut self, home: &Path, reports: &mpsc::UnboundedSender<Report>) {
        let root = plugins::root(home);
        self.root = Some(root.clone());
        let Some(plugins) = self.plugins.clone() else {
            if !self.tried && root.is_dir() {
                self.tried = true;
                self.opening = true;
                beside(reports, move || Step::Opened(plugins::open(root)));
            }
            return;
        };
        if self.read.is_some_and(|read| read.elapsed() < FRESH) {
            return;
        }
        self.read = Some(Instant::now());
        let before = self.chosen_id().map(str::to_owned);
        self.rows = plugins::list(&plugins, &root);
        // The chosen plugin stays chosen where another window or the shell changed the list; one gone closes.
        let at = |id: &str| {
            let mut rows = self.rows.iter();
            rows.position(|shown| shown.installed.manifest.id == id)
        };
        match before.map(|id| at(&id)) {
            Some(Some(at)) => self.chosen = at,
            Some(None) => {
                self.chosen = self.chosen.min(self.rows.len().saturating_sub(1));
                self.close();
            }
            // There was none before: a question about the first one stands.
            None => self.chosen = 0,
        }
        self.clamp();
    }

    /// Tries to open the plugins again after they failed (`/plugins`).
    pub fn retry(&mut self) {
        if self.plugins.is_none() && !self.opening {
            self.tried = false;
            self.fault = None;
        }
    }

    /// Fetches the plugin the owner named (`/plugins add`), to show what it is before anything is installed.
    pub fn add(&mut self, source: &str, home: &Path, reports: &mpsc::UnboundedSender<Report>) {
        self.asking = None;
        self.offer = None;
        self.busy = Some(tr!(plugins_fetching, source = clean(source)));
        let (root, source) = (plugins::root(home), source.to_owned());
        let mine = self.plugins.clone();
        self.opening |= mine.is_none();
        self.tried = true;
        let more = reports.clone();
        beside(reports, move || {
            let plugins = match mine {
                Some(plugins) => plugins,
                // The first plugin of all: the tab had none to open.
                None => match plugins::open(root) {
                    Ok(plugins) => {
                        let opened = Step::Opened(Ok(Arc::clone(&plugins)));
                        let _ = more.send(Report::Plugins(opened));
                        plugins
                    }
                    Err(reason) => return Step::Opened(Err(reason)),
                },
            };
            let offer = plugins.fetch(&source).map(Box::new);
            Step::Fetched(offer.map_err(glut::cli::plugin::in_words))
        });
    }

    /// The cursor of the opened plugin on a row that is there.
    fn clamp(&mut self) {
        if let Some(at) = self.opened {
            self.opened = Some(at.min(self.items().len().saturating_sub(1)));
        }
    }

    /// The opened plugin's page, only while it is the chosen plugin's.
    fn page_here(&self) -> Option<&PageShown> {
        self.page
            .as_ref()
            .filter(|shown| Some(shown.id.as_str()) == self.chosen_id())
    }

    /// Asks `asking`, from now.
    fn ask(&mut self, asking: Asking) {
        self.asking = Some(asking);
        self.asked_at = Some(Instant::now());
    }

    /// The open question in the owner's words.
    pub fn question(&self) -> Option<String> {
        Some(match self.asking.as_ref()? {
            Asking::Remove(id) => tr!(plugins_remove_ask, id = id),
            Asking::Back(id) => {
                let version = self
                    .rows
                    .iter()
                    .find(|shown| &shown.installed.manifest.id == id)
                    .and_then(|shown| shown.installed.state.previous.as_ref())
                    .map(ToString::to_string)
                    .unwrap_or_default();
                tr!(plugins_back_ask, version = version)
            }
            Asking::Update(_) => tr!(plugins_update_ask).to_owned(),
            Asking::Install(_) => tr!(plugins_install_ask).to_owned(),
        })
    }

    /// Read again at the next look: a change was made.
    pub fn stale(&mut self) {
        self.read = None;
    }

    /// Whether a key has something to act on here: a plugin, or a question.
    pub fn takes_keys(&self) -> bool {
        !self.rows.is_empty() || self.asking.is_some()
    }

    /// The chosen plugin's id.
    pub fn chosen_id(&self) -> Option<&str> {
        self.rows
            .get(self.chosen)
            .map(|shown| shown.installed.manifest.id.as_str())
    }

    /// The label of the field the typed keys go to.
    pub fn editing_label(&self) -> Option<String> {
        let (id, _) = self.editing.as_ref()?;
        let page = self.page_here()?.page.as_ref()?.as_ref().ok()?;
        page.nodes.iter().find_map(|node| match &node.block {
            ui::Block::Field(field) if &field.id == id => Some(clean(&field.label)),
            _ => None,
        })
    }

    /// The plugin `at` chosen (a click on its row).
    pub fn choose(&mut self, at: usize) {
        if at < self.rows.len() && at != self.chosen {
            self.chosen = at;
            self.close();
        }
    }

    /// Esc or ⌫: the typing, the question, then the opened plugin, closed first — `false` when nothing was open.
    pub fn back(&mut self) -> bool {
        if self.editing.take().is_some() {
            return true;
        }
        if self.asking.take().is_some() {
            self.offer = None;
            self.asked_at = None;
            return true;
        }
        if self.opened.is_some() {
            self.close();
            return true;
        }
        false
    }

    /// The opened plugin closed, with what hangs on it.
    fn close(&mut self) {
        self.opened = None;
        self.asking = None;
        self.asked_at = None;
        self.editing = None;
        self.offer = None;
        self.page = None;
    }

    /// What the work beside the screen came to: the tab takes it in, and returns what the stream says, if anything
    /// (`true`: as a fault).
    pub fn step(
        &mut self,
        step: Step,
        reports: &mpsc::UnboundedSender<Report>,
    ) -> Option<(String, bool)> {
        match step {
            Step::Opened(Ok(plugins)) => {
                self.plugins = Some(plugins);
                self.opening = false;
                self.fault = None;
                self.read = None;
                None
            }
            Step::Opened(Err(reason)) => {
                self.busy = None;
                self.opening = false;
                self.fault = Some(reason);
                None
            }
            Step::Fetched(Ok(offer)) => {
                self.busy = None;
                self.close();
                let id = offer.manifest.id.clone();
                self.offer = Some(*offer);
                self.ask(Asking::Install(id));
                None
            }
            Step::Fetched(Err(reason)) => {
                self.busy = None;
                Some((reason, true))
            }
            Step::Page {
                id,
                asked,
                page,
                tools,
            } => {
                if let Some(shown) = self
                    .page
                    .as_mut()
                    .filter(|shown| shown.id == id && shown.asked == asked)
                {
                    // The plugin's answer says what holds now: what was typed went with the event (a value kept
                    // or refused), so the fields show the page's own values again.
                    shown.page = Some(page);
                    shown.fields.clear();
                    shown.tools = tools.unwrap_or_else(|| std::mem::take(&mut shown.tools));
                }
                self.clamp();
                None
            }
            Step::Looked { id, offer } => {
                self.busy = None;
                match offer {
                    Ok(None) => {
                        let version = self
                            .rows
                            .iter()
                            .find(|shown| shown.installed.manifest.id == id)
                            .map(|shown| shown.installed.state.current.to_string())
                            .unwrap_or_default();
                        Some((glut::cli::plugin::up_to_date(&id, &version), false))
                    }
                    Ok(Some(offer)) if !glut::cli::plugin::needs_yes(&offer) => {
                        self.install(*offer, false, reports);
                        None
                    }
                    // A question already open is never swapped under the owner's finger: this one is said instead.
                    Ok(Some(offer)) if self.asking.is_some() => Some((
                        format!("{id}: {}", glut::cli::plugin::why_yes(&offer)),
                        false,
                    )),
                    Ok(Some(offer)) => {
                        // Its reasons stand where the owner reads them: the plugin opened.
                        let at = self
                            .rows
                            .iter()
                            .position(|shown| shown.installed.manifest.id == id)?;
                        if self.chosen != at || self.opened.is_none() {
                            self.chosen = at;
                            self.close();
                            self.open_chosen(reports);
                        }
                        self.offer = Some(*offer);
                        self.ask(Asking::Update(id));
                        None
                    }
                    Err(reason) => Some((reason, true)),
                }
            }
            Step::Done { id, said: done } => {
                self.busy = None;
                self.read = None;
                if self.plugins.is_none() {
                    // The opening itself broke off.
                    self.opening = false;
                }
                if self.page.as_ref().is_some_and(|shown| shown.id == id) {
                    self.reload_page(None, reports);
                }
                Some(said(done))
            }
        }
    }

    /// A key on the tab: `None` when the tab does not use it, else what the stream says, if anything (`true`: as a
    /// fault).
    pub fn key(
        &mut self,
        code: KeyCode,
        reports: &mpsc::UnboundedSender<Report>,
    ) -> Option<Option<(String, bool)>> {
        if let Some((id, mut text)) = self.editing.take() {
            match code {
                KeyCode::Char(c) => text.push(c),
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Enter => {
                    if let Some(shown) = &mut self.page {
                        shown.fields.insert(id, text);
                    }
                    return Some(None);
                }
                KeyCode::Esc => return Some(None),
                _ => {}
            }
            self.editing = Some((id, text));
            return Some(None);
        }
        if self.asking.is_some() {
            if self
                .asked_at
                .is_some_and(|at| at.elapsed() < ANSWERABLE_AFTER)
            {
                return Some(None);
            }
            let asking = self.asking.take()?;
            let offer = self.offer.take();
            self.asked_at = None;
            if code != KeyCode::Char('y') {
                return Some(None);
            }
            let plugins = self.plugins.clone()?;
            let root = self.root.clone()?;
            match (asking, offer) {
                (Asking::Remove(id), _) => {
                    self.busy = Some(tr!(plugins_working, id = id));
                    beside(reports, move || {
                        let said = glut::cli::plugin::remove_now(&plugins, &id);
                        if said.is_ok() {
                            crate::version::plugin_updated(&id);
                        }
                        Step::Done { id, said }
                    });
                    self.close();
                }
                (Asking::Back(id), _) => {
                    self.busy = Some(tr!(plugins_working, id = id));
                    beside(reports, move || {
                        let said = glut::cli::plugin::back(&plugins, &root, &id);
                        if said.is_ok() {
                            crate::version::plugin_updated(&id);
                        }
                        Step::Done { id, said }
                    });
                }
                (Asking::Update(id), Some(offer)) if offer.manifest.id == id => {
                    self.install(offer, true, reports);
                }
                (Asking::Install(id), Some(offer)) if offer.manifest.id == id => {
                    self.busy = Some(tr!(
                        plugins_updating,
                        id = id,
                        version = offer.manifest.version
                    ));
                    beside(reports, move || {
                        let said = glut::cli::plugin::install_now(&plugins, &root, offer);
                        if said.is_ok() {
                            crate::version::plugin_updated(&id);
                        }
                        Step::Done { id, said }
                    });
                }
                (Asking::Update(_) | Asking::Install(_), _) => {}
            }
            return Some(None);
        }
        let shown = self.rows.get(self.chosen)?;
        let id = shown.installed.manifest.id.clone();
        match code {
            KeyCode::Up | KeyCode::Char('k') | KeyCode::Down | KeyCode::Char('j') => {
                let down = matches!(code, KeyCode::Down | KeyCode::Char('j'));
                let step = |at: usize, len: usize| {
                    if down {
                        (at + 1).min(len.saturating_sub(1))
                    } else {
                        at.saturating_sub(1)
                    }
                };
                match self.opened {
                    Some(at) => self.opened = Some(step(at, self.items().len())),
                    None => self.chosen = step(self.chosen, self.rows.len()),
                }
            }
            KeyCode::Char(' ') if self.opened.is_none() => return None,
            KeyCode::Enter if self.opened.is_none() => self.open_chosen(reports),
            KeyCode::Enter | KeyCode::Char(' ') => return Some(self.act(reports)),
            KeyCode::Backspace => {
                self.back();
            }
            KeyCode::Char('o') => {
                let plugins = self.plugins.clone()?;
                let on = !shown.installed.state.enabled;
                self.read = None;
                return Some(Some(said(glut::cli::plugin::switch(&plugins, &id, on))));
            }
            KeyCode::Char('u') => {
                let plugins = self.plugins.clone()?;
                self.busy = Some(tr!(plugins_looking, id = id));
                beside(reports, move || {
                    let offer = plugins
                        .check(&id)
                        .map(|offer| offer.map(Box::new))
                        .map_err(glut::cli::plugin::in_words);
                    Step::Looked { id, offer }
                });
            }
            KeyCode::Char('d') => self.ask(Asking::Remove(id)),
            _ => return None,
        }
        Some(None)
    }

    /// The chosen plugin opened, its page asked for.
    fn open_chosen(&mut self, reports: &mpsc::UnboundedSender<Report>) {
        let Some(id) = self.chosen_id().map(str::to_owned) else {
            return;
        };
        self.opened = Some(0);
        self.page = Some(PageShown {
            id,
            asked: 0,
            page: None,
            fields: HashMap::new(),
            tools: Vec::new(),
        });
        self.reload_page(None, reports);
    }

    /// The opened page asked for again, after `event` if one: what was typed into it goes with the event, and the
    /// new page's values replace it once the answer comes.
    fn reload_page(&mut self, event: Option<ui::Event>, reports: &mpsc::UnboundedSender<Report>) {
        self.asks += 1;
        let asked = self.asks;
        let Some(shown) = self.page.as_mut() else {
            return;
        };
        shown.asked = asked;
        if event.is_none() {
            shown.page = None;
            shown.fields.clear();
        }
        page_of(
            self.plugins.clone(),
            shown.id.clone(),
            asked,
            event,
            reports,
        );
    }

    /// ⏎ on the row under the cursor of the opened plugin.
    fn act(&mut self, reports: &mpsc::UnboundedSender<Report>) -> Option<(String, bool)> {
        let item = self.items().get(self.opened.unwrap_or(0)).cloned()?;
        let plugins = self.plugins.clone()?;
        let root = self.root.clone()?;
        let shown = self.rows.get(self.chosen)?;
        let id = shown.installed.manifest.id.clone();
        self.read = None;
        match item {
            Item::Right(right) => {
                let held = shown.installed.state.granted.contains(&right);
                Some(said(glut::cli::plugin::set_right(
                    &plugins, &id, &right, !held,
                )))
            }
            Item::Auto => {
                let on = !shown.installed.state.auto_update;
                Some(said(glut::cli::plugin::auto(&plugins, &id, on)))
            }
            Item::Back => {
                self.ask(Asking::Back(id));
                None
            }
            Item::Allowed(rule) => Some(said(glut::cli::plugin::take_back_allowance(
                &root, &id, &rule,
            ))),
            Item::Control(at) => {
                let shown_page = self.page_here()?;
                let page = shown_page.page.as_ref()?.as_ref().ok()?;
                let action = match &page.nodes.get(at)?.block {
                    ui::Block::Switch(switch) => {
                        ui::Action::Switched((switch.id.clone(), !switch.on))
                    }
                    ui::Block::Button(button) => ui::Action::Clicked(button.id.clone()),
                    ui::Block::Choice(choice) if !choice.options.is_empty() => {
                        let next = choice.chosen.map_or(0, |at| at + 1)
                            % u32::try_from(choice.options.len()).unwrap_or(u32::MAX);
                        ui::Action::Chosen((choice.id.clone(), next))
                    }
                    ui::Block::Field(field) => {
                        let text = shown_page
                            .fields
                            .get(&field.id)
                            .cloned()
                            .unwrap_or_else(|| field.value.clone());
                        self.editing = Some((field.id.clone(), text));
                        return None;
                    }
                    _ => return None,
                };
                let event = ui::Event {
                    action,
                    fields: plugins::fields_of(page, |id| shown_page.fields.get(id).cloned()),
                };
                self.reload_page(Some(event), reports);
                None
            }
        }
    }

    /// An update installed beside the screen; `yes`: the owner said yes to what it asks for more.
    fn install(&mut self, offer: Offer, yes: bool, reports: &mpsc::UnboundedSender<Report>) {
        let (Some(plugins), Some(root)) = (self.plugins.clone(), self.root.clone()) else {
            return;
        };
        self.busy = Some(tr!(
            plugins_updating,
            id = offer.manifest.id,
            version = offer.manifest.version
        ));
        let id = offer.manifest.id.clone();
        beside(reports, move || {
            let said = glut::cli::plugin::update_now(&plugins, &root, offer, yes);
            if said.is_ok() {
                crate::version::plugin_updated(&id);
            }
            Step::Done { id, said }
        });
    }

    /// The rows the cursor of the opened plugin goes over, top to bottom.
    fn items(&self) -> Vec<Item> {
        let Some(shown) = self.rows.get(self.chosen) else {
            return Vec::new();
        };
        let state = &shown.installed.state;
        let mut items: Vec<Item> = shown
            .installed
            .manifest
            .rights
            .iter()
            .map(|right| Item::Right(right.clone()))
            .collect();
        items.push(Item::Auto);
        if state.previous.is_some() {
            items.push(Item::Back);
        }
        items.extend(shown.allowed.iter().cloned().map(Item::Allowed));
        if let Some(Ok(page)) = self.page_here().and_then(|shown| shown.page.as_ref()) {
            items.extend(
                page.nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, node)| plugins::is_control(&node.block))
                    .map(|(at, _)| Item::Control(at)),
            );
        }
        items
    }

    /// The tab's rows at `width` in at most `room` rows, each with the plugin a click on it chooses.
    pub fn lines(&self, width: usize, room: usize) -> Vec<(Option<usize>, Line<'static>)> {
        let quiet = |text: &str| -> Vec<(Option<usize>, Line<'static>)> {
            wrap(text, width.saturating_sub(1))
                .into_iter()
                .map(|row| {
                    (
                        None,
                        Line::from(Span::styled(format!(" {row}"), theme::quiet())),
                    )
                })
                .collect()
        };
        let mut lines = Vec::new();
        if let Some(fault) = &self.fault {
            for row in wrap(fault, width.saturating_sub(1)) {
                lines.push((
                    None,
                    Line::from(Span::styled(format!(" {row}"), theme::fault())),
                ));
            }
            return lines;
        }
        if let (Some(Asking::Install(_)), Some(offer)) = (&self.asking, &self.offer) {
            for line in glut::cli::plugin::offer_lines(offer) {
                lines.extend(quiet(&line));
            }
            return lines;
        }
        if let (true, Some(busy)) = (self.rows.is_empty(), &self.busy) {
            return quiet(busy);
        }
        if self.rows.is_empty() {
            return if self.opening {
                quiet(tr!(plugins_reading))
            } else {
                quiet(tr!(plugins_none))
            };
        }
        if let Some(cursor) = self.opened {
            let (body, at) = self.opened_lines(width, cursor);
            lines.extend(window(body, at, room));
            return lines;
        }
        let mut rows = Vec::new();
        for (at, shown) in self.rows.iter().enumerate() {
            let manifest = &shown.installed.manifest;
            let state = &shown.installed.state;
            let mark = if at == self.chosen { "›" } else { " " };
            let mut text = format!(
                "{mark} {} {} · {}",
                clean(&manifest.name),
                state.current,
                if state.enabled {
                    tr!(plugins_on)
                } else {
                    tr!(plugins_off)
                }
            );
            if let Some(version) = &state.available {
                text.push_str(&format!(" · ↑ {version}"));
            }
            let style = if at == self.chosen {
                Style::default().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            rows.push((Some(at), Line::from(Span::styled(cut(&text, width), style))));
        }
        let busy = self.busy.as_deref().map(quiet).unwrap_or_default();
        let room = room.saturating_sub(if busy.is_empty() { 0 } else { busy.len() + 1 });
        lines.extend(window(rows, self.chosen, room));
        if !busy.is_empty() {
            lines.push((None, Line::default()));
            lines.extend(busy);
        }
        lines
    }

    /// The opened plugin's rows, and the one the cursor stands on.
    fn opened_lines(
        &self,
        width: usize,
        cursor: usize,
    ) -> (Vec<(Option<usize>, Line<'static>)>, usize) {
        let mut lines: Vec<(Option<usize>, Line<'static>)> = Vec::new();
        let Some(shown) = self.rows.get(self.chosen) else {
            return (lines, 0);
        };
        let manifest = &shown.installed.manifest;
        let state = &shown.installed.state;
        let wide = width.saturating_sub(1);
        let plain = |lines: &mut Vec<(Option<usize>, Line<'static>)>, text: &str, style: Style| {
            for row in wrap(text, wide) {
                lines.push((None, Line::from(Span::styled(format!(" {row}"), style))));
            }
        };
        let heading = |lines: &mut Vec<(Option<usize>, Line<'static>)>, text: &str| {
            lines.push((None, Line::default()));
            lines.push((
                None,
                Line::from(Span::styled(
                    format!(" {}", cut(text, wide)),
                    theme::glow().add_modifier(Modifier::BOLD),
                )),
            ));
        };
        let bold = Style::default().add_modifier(Modifier::BOLD);
        plain(
            &mut lines,
            &format!(
                "{} ({}) {} · {}",
                manifest.name,
                manifest.id,
                state.current,
                if state.enabled {
                    tr!(plugins_on)
                } else {
                    tr!(plugins_off)
                }
            ),
            bold,
        );
        plain(
            &mut lines,
            &tr!(
                plugins_from,
                publisher = glut::cli::plugin::shown_publisher(&state.source)
            ),
            theme::quiet(),
        );
        let description = manifest.description_in(glut::lang::current().code());
        if !description.trim().is_empty() {
            plain(&mut lines, description, theme::quiet());
        }
        if let Some(busy) = &self.busy {
            plain(&mut lines, busy, theme::glow());
        }
        if let (Some(Asking::Update(_)), Some(offer)) = (&self.asking, &self.offer) {
            lines.push((None, Line::default()));
            for line in glut::cli::plugin::offer_lines(offer) {
                plain(&mut lines, &line, Style::default());
            }
            plain(&mut lines, glut::cli::plugin::why_yes(offer), theme::glow());
        }
        // Counted as `items` lists them, so the cursor's number and its row agree.
        let mut item = 0;
        let mut cursor_line = 0;
        let mut row = |lines: &mut Vec<(Option<usize>, Line<'static>)>,
                       spans: Vec<Span<'static>>| {
            let here = item == cursor;
            if here {
                cursor_line = lines.len();
            }
            let mut all = vec![Span::styled(
                if here { "›" } else { " " },
                theme::glow().add_modifier(Modifier::BOLD),
            )];
            all.extend(spans);
            lines.push((None, Line::from(all)));
            item += 1;
        };
        heading(&mut lines, tr!(plugins_rights));
        if manifest.rights.is_empty() {
            plain(&mut lines, tr!(plugins_no_rights), theme::quiet());
        }
        for right in &manifest.rights {
            let held = state.granted.contains(right);
            let text = format!("{} {}", tick(held), glut::cli::plugin::right_line(right));
            row(&mut lines, vec![Span::raw(cut(&text, wide))]);
        }
        row(
            &mut lines,
            vec![Span::raw(cut(
                &format!("{} {}", tick(state.auto_update), tr!(plugins_auto)),
                wide,
            ))],
        );
        if let Some(previous) = &state.previous {
            row(
                &mut lines,
                vec![Span::raw(cut(
                    &format!("↶ {}", tr!(plugins_back, version = previous)),
                    wide,
                ))],
            );
        }
        if let Some(version) = &state.available {
            plain(
                &mut lines,
                &tr!(plugins_update_waits, version = version),
                theme::glow(),
            );
        }
        heading(&mut lines, tr!(plugins_allowed));
        if shown.allowed.is_empty() {
            plain(&mut lines, tr!(plugins_allowed_none), theme::quiet());
        }
        for rule in &shown.allowed {
            row(
                &mut lines,
                vec![Span::raw(cut(&format!("✕ {}", clean(rule)), wide))],
            );
        }
        let tools = self.page_here().map(|shown| &shown.tools[..]);
        if let Some(tools) = tools.filter(|tools| !tools.is_empty()) {
            heading(&mut lines, tr!(plugins_tools));
            for line in tools {
                plain(&mut lines, line.trim_start(), theme::quiet());
            }
        }
        heading(&mut lines, tr!(plugins_page));
        match self.page_here().and_then(|shown| shown.page.as_ref()) {
            None => plain(&mut lines, tr!(plugins_page_loading), theme::quiet()),
            Some(Err(reason)) => plain(
                &mut lines,
                &tr!(plugins_page_fault, reason = reason),
                theme::fault(),
            ),
            Some(Ok(page)) => {
                let fields = self
                    .page_here()
                    .map(|shown| shown.fields.clone())
                    .unwrap_or_default();
                let chosen = self.items().get(cursor).and_then(|item| match item {
                    Item::Control(at) => Some(*at),
                    _ => None,
                });
                for (control, line) in
                    page_lines(page, &fields, self.editing.as_ref(), chosen, wide)
                {
                    if control.is_some() && control == chosen {
                        cursor_line = lines.len();
                    }
                    lines.push((None, line));
                }
            }
        }
        let log = plugins::log_of(&manifest.id, LOG_LINES);
        if !log.is_empty() {
            heading(&mut lines, tr!(plugins_log));
            for line in &log {
                plain(&mut lines, line, theme::quiet());
            }
        }
        (lines, cursor_line)
    }
}

/// A held right or a switch that is on, as a box ticked — the same mark a plugin's page uses.
fn tick(on: bool) -> &'static str {
    if on { "[x]" } else { "[ ]" }
}

/// A change's words for the stream.
fn said(done: Result<String, String>) -> (String, bool) {
    match done {
        Ok(said) => (said, false),
        Err(reason) => (reason, true),
    }
}

/// At most `room` of `lines`, the row `at` among them.
fn window<T>(lines: Vec<T>, at: usize, room: usize) -> Vec<T> {
    let room = room.max(1);
    let skip = (at + 1)
        .saturating_sub(room)
        .min(lines.len().saturating_sub(room));
    lines.into_iter().skip(skip).take(room).collect()
}

/// A plugin's page drawn in Glut's look: a card's title bold and its blocks indented, a row's blocks side by side, a
/// list's as its rows, a picture by what it shows. Each line comes with the control it holds, if any; `chosen` is
/// shown reversed, the field being typed into with its text as typed.
pub fn page_lines(
    page: &ui::Page,
    typed: &HashMap<String, String>,
    editing: Option<&(String, String)>,
    chosen: Option<usize>,
    width: usize,
) -> Vec<(Option<usize>, Line<'static>)> {
    let (roots, children) = plugins::tree_of(page);
    let drawing = Drawing {
        page,
        children: &children,
        typed,
        editing,
        chosen,
        width,
    };
    let mut lines = Vec::new();
    for root in roots {
        drawing.block(root, 0, &mut lines);
    }
    lines
}

/// What drawing a page needs at every block.
struct Drawing<'a> {
    page: &'a ui::Page,
    children: &'a [Vec<usize>],
    typed: &'a HashMap<String, String>,
    editing: Option<&'a (String, String)>,
    chosen: Option<usize>,
    width: usize,
}

impl Drawing<'_> {
    fn block(&self, at: usize, depth: usize, lines: &mut Vec<(Option<usize>, Line<'static>)>) {
        let indent = " ".repeat(1 + depth * INDENT);
        let room = self.width.saturating_sub(indent.len()).max(8);
        match &self.page.nodes[at].block {
            ui::Block::Card(title) => {
                lines.push((
                    None,
                    Line::from(Span::styled(
                        format!("{indent}{}", cut(&one_line(title), room)),
                        Style::default().add_modifier(Modifier::BOLD),
                    )),
                ));
                for &child in &self.children[at] {
                    self.block(child, depth + 1, lines);
                }
            }
            ui::Block::List => {
                for &child in &self.children[at] {
                    let mut item = Vec::new();
                    self.block(child, depth + 1, &mut item);
                    if let Some((_, first)) = item.first_mut() {
                        // The list's mark where the indentation of its row begins.
                        let mut spans = vec![Span::raw(format!("{indent}• "))];
                        spans.extend(first.spans.iter().map(|span| Span {
                            content: span.content.trim_start().to_owned().into(),
                            style: span.style,
                        }));
                        *first = Line::from(spans);
                    }
                    lines.extend(item);
                }
            }
            ui::Block::Row => {
                let mut spans = vec![Span::raw(indent.clone())];
                let mut control = None;
                // A container in a row stands on lines of its own, below the row's line.
                let mut below = Vec::new();
                for &child in &self.children[at] {
                    if !self.children[child].is_empty() {
                        self.block(child, depth + 1, &mut below);
                        continue;
                    }
                    if spans.len() > 1 {
                        spans.push(Span::raw("  "));
                    }
                    spans.push(self.inline(child));
                    if plugins::is_control(&self.page.nodes[child].block)
                        && (control.is_none() || self.chosen == Some(child))
                    {
                        control = Some(child);
                    }
                }
                if spans.len() > 1 {
                    lines.push((control, Line::from(spans)));
                }
                lines.extend(below);
            }
            ui::Block::Text(text) | ui::Block::Note(text) => {
                let style = if matches!(self.page.nodes[at].block, ui::Block::Note(_)) {
                    theme::quiet()
                } else {
                    Style::default()
                };
                for row in wrap(text, room) {
                    lines.push((
                        None,
                        Line::from(Span::styled(format!("{indent}{row}"), style)),
                    ));
                }
            }
            _ => {
                let control = plugins::is_control(&self.page.nodes[at].block).then_some(at);
                lines.push((
                    control,
                    Line::from(vec![Span::raw(indent), self.inline(at)]),
                ));
            }
        }
    }

    /// One block in a line: a control as the owner works it.
    fn inline(&self, at: usize) -> Span<'static> {
        let room = self.width.saturating_sub(4).max(8);
        let (text, style) = match &self.page.nodes[at].block {
            ui::Block::Text(text) => (one_line(text), Style::default()),
            ui::Block::Note(text) => (one_line(text), theme::quiet()),
            ui::Block::Card(title) => (
                one_line(title),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            ui::Block::Picture(picture) => (
                format!("▣ {}", one_line(&picture.description)),
                theme::quiet(),
            ),
            ui::Block::Button(button) => (
                format!("[ {} ]", one_line(&button.label)),
                if button.primary {
                    theme::glow().add_modifier(Modifier::BOLD)
                } else {
                    Style::default().add_modifier(Modifier::BOLD)
                },
            ),
            ui::Block::Switch(switch) => (
                format!("{} {}", tick(switch.on), one_line(&switch.label)),
                Style::default(),
            ),
            ui::Block::Field(field) => {
                let typing = self.editing.filter(|(id, _)| *id == field.id);
                let value = match typing {
                    Some((_, text)) => format!("{}▏", one_line(text)),
                    None => one_line(self.typed.get(&field.id).unwrap_or(&field.value)),
                };
                let value = if value.is_empty() {
                    one_line(&field.placeholder)
                } else {
                    value
                };
                (
                    format!("{}: {value}", one_line(&field.label)),
                    Style::default(),
                )
            }
            ui::Block::Choice(choice) => {
                let option = choice
                    .chosen
                    .and_then(|at| choice.options.get(at as usize))
                    .map_or_else(String::new, |option| one_line(option));
                (
                    format!("{}: ‹ {option} ›", one_line(&choice.label)),
                    Style::default(),
                )
            }
            ui::Block::Row | ui::Block::List => (String::new(), Style::default()),
        };
        let style = if self.chosen == Some(at) {
            style.add_modifier(Modifier::REVERSED)
        } else {
            style
        };
        Span::styled(cut(&text, room), style)
    }
}

/// Plugin `id`'s page, or the page after `event`, asked for beside the screen as request `asked`; one that breaks
/// off is the page's fault.
fn page_of(
    plugins: Option<Arc<Plugins>>,
    id: String,
    asked: u64,
    event: Option<ui::Event>,
    reports: &mpsc::UnboundedSender<Report>,
) {
    let Some(plugins) = plugins else { return };
    beside(reports, move || Step::Page {
        page: plugins::page(&plugins, &id, event.as_ref()),
        // What it offers does not change with what is done on its page.
        tools: event.is_none().then(|| plugins::tools(&plugins, &id)),
        id,
        asked,
    });
}

/// `work` on a thread of its own, what it came to sent to the screen; work that breaks off comes back as a failed
/// change of no plugin's, so the tab never waits for it.
fn beside(reports: &mpsc::UnboundedSender<Report>, work: impl FnOnce() -> Step + Send + 'static) {
    let reports = reports.clone();
    plugins::beside(work, move |step| {
        let step = step.unwrap_or_else(|why| Step::Done {
            id: String::new(),
            said: Err(why),
        });
        let _ = reports.send(Report::Plugins(step));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(parent: Option<u32>, block: ui::Block) -> ui::Node {
        ui::Node { parent, block }
    }

    fn text_of(lines: &[(Option<usize>, Line<'static>)]) -> Vec<String> {
        lines
            .iter()
            .map(|(_, line)| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect()
    }

    fn page() -> ui::Page {
        ui::Page {
            nodes: vec![
                node(None, ui::Block::Card("Settings".into())),
                node(Some(0), ui::Block::Text("Runs the tests".into())),
                node(
                    Some(0),
                    ui::Block::Switch(ui::Switch {
                        id: "fast".into(),
                        label: "Fast".into(),
                        on: true,
                    }),
                ),
                node(
                    Some(0),
                    ui::Block::Field(ui::Field {
                        id: "cmd".into(),
                        label: "Command".into(),
                        value: "cargo test".into(),
                        placeholder: "make test".into(),
                    }),
                ),
                node(None, ui::Block::Row),
                node(
                    Some(4),
                    ui::Block::Button(ui::Button {
                        id: "save".into(),
                        label: "Save".into(),
                        primary: true,
                    }),
                ),
                node(
                    Some(4),
                    ui::Block::Choice(ui::Choice {
                        id: "when".into(),
                        label: "When".into(),
                        options: vec!["always".into(), "never".into()],
                        chosen: Some(1),
                    }),
                ),
                node(None, ui::Block::List),
                node(Some(7), ui::Block::Note("one\u{1b}[2J".into())),
                node(
                    None,
                    ui::Block::Picture(ui::Picture {
                        bytes: Vec::new(),
                        description: "a chart".into(),
                    }),
                ),
            ],
        }
    }

    #[test]
    fn a_page_is_drawn_in_glut_s_look_and_its_controls_are_found() {
        let lines = page_lines(&page(), &HashMap::new(), None, Some(5), 60);
        let text = text_of(&lines);
        assert_eq!(
            text,
            [
                " Settings",
                "   Runs the tests",
                "   [x] Fast",
                "   Command: cargo test",
                " [ Save ]  When: ‹ never ›",
                " • one [2J",
                " ▣ a chart",
            ],
            "a stranger's control characters are spaces"
        );
        let controls: Vec<Option<usize>> = lines.iter().map(|(control, _)| *control).collect();
        assert_eq!(
            controls,
            [None, None, Some(2), Some(3), Some(5), None, None]
        );
        let reversed = lines[4]
            .1
            .spans
            .iter()
            .find(|span| span.content.contains("Save"))
            .unwrap();
        assert!(reversed.style.add_modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn a_field_shows_what_was_typed_and_every_field_travels_with_an_event() {
        let typed = HashMap::from([("cmd".to_owned(), "nextest".to_owned())]);
        let editing = ("cmd".to_owned(), "nex".to_owned());
        let text = text_of(&page_lines(&page(), &typed, Some(&editing), None, 60));
        assert!(text.contains(&"   Command: nex▏".to_owned()), "{text:?}");
        let text = text_of(&page_lines(&page(), &typed, None, None, 60));
        assert!(text.contains(&"   Command: nextest".to_owned()), "{text:?}");
    }

    #[test]
    fn a_row_s_own_line_comes_before_what_it_holds_and_a_label_stays_on_one_line() {
        let page = ui::Page {
            nodes: vec![
                node(None, ui::Block::Row),
                node(Some(0), ui::Block::Card("Inside".into())),
                node(Some(1), ui::Block::Text("held".into())),
                node(
                    Some(0),
                    ui::Block::Button(ui::Button {
                        id: "go".into(),
                        label: "Go\nnow".into(),
                        primary: false,
                    }),
                ),
            ],
        };
        let text = text_of(&page_lines(&page, &HashMap::new(), None, None, 60));
        assert_eq!(text, [" [ Go now ]", "   Inside", "     held"]);
    }

    #[test]
    fn a_late_page_answer_never_replaces_a_newer_one() {
        let (reports, _) = mpsc::unbounded_channel();
        let mut shelf = Shelf {
            page: Some(PageShown {
                id: "test".into(),
                asked: 2,
                page: None,
                fields: HashMap::new(),
                tools: vec!["echo: says it again".into()],
            }),
            ..Shelf::default()
        };
        let older = Step::Page {
            id: "test".into(),
            asked: 1,
            page: Ok(page()),
            tools: Some(Vec::new()),
        };
        shelf.step(older, &reports);
        assert!(shelf.page.as_ref().unwrap().page.is_none());
        let newer = Step::Page {
            id: "test".into(),
            asked: 2,
            page: Err("gone".into()),
            tools: None,
        };
        shelf.step(newer, &reports);
        let shown = shelf.page.as_ref().unwrap();
        assert!(matches!(shown.page, Some(Err(_))));
        assert_eq!(
            shown.tools.len(),
            1,
            "what was done on the page leaves its tools"
        );
    }

    #[test]
    fn the_plugins_answer_replaces_what_was_typed() {
        // The owner typed 0, then "Back to the defaults": the plugin kept 600 and its page says so, not the 0.
        let (reports, _) = mpsc::unbounded_channel();
        let mut shelf = Shelf {
            page: Some(PageShown {
                id: "test".into(),
                asked: 3,
                page: Some(Ok(page())),
                fields: HashMap::from([("cmd".to_owned(), "0".to_owned())]),
                tools: Vec::new(),
            }),
            ..Shelf::default()
        };
        let answer = Step::Page {
            id: "test".into(),
            asked: 3,
            page: Ok(page()),
            tools: None,
        };
        shelf.step(answer, &reports);
        let shown = shelf.page.as_ref().unwrap();
        assert!(shown.fields.is_empty());
    }

    #[test]
    fn a_failed_opening_is_not_tried_again_until_the_owner_asks() {
        let (reports, _) = mpsc::unbounded_channel();
        let home = std::env::temp_dir().join(format!("glut-tab-open-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(glut::plugins::root(&home)).unwrap();
        let mut shelf = Shelf {
            tried: true,
            ..Shelf::default()
        };
        shelf.step(Step::Opened(Err("broken".into())), &reports);
        shelf.refresh(&home, &reports);
        assert!(
            !shelf.opening && shelf.fault.is_some(),
            "no second try at the next frame"
        );
        shelf.retry();
        assert!(shelf.fault.is_none());
        shelf.refresh(&home, &reports);
        assert!(shelf.opening && shelf.tried, "/plugins tries again");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_window_keeps_the_cursor_s_row_in_sight() {
        let rows: Vec<usize> = (0..10).collect();
        assert_eq!(window(rows.clone(), 0, 4), [0, 1, 2, 3]);
        assert_eq!(window(rows.clone(), 6, 4), [3, 4, 5, 6]);
        assert_eq!(window(rows.clone(), 9, 4), [6, 7, 8, 9]);
        assert_eq!(window(rows, 9, 40).len(), 10);
    }

    #[test]
    fn esc_closes_the_typing_then_the_question_then_the_plugin() {
        let mut shelf = Shelf {
            opened: Some(0),
            asking: Some(Asking::Remove("test".into())),
            editing: Some(("cmd".into(), "x".into())),
            ..Shelf::default()
        };
        assert!(shelf.back());
        assert!(shelf.editing.is_none() && shelf.asking.is_some());
        assert!(shelf.back());
        assert!(shelf.asking.is_none() && shelf.opened.is_some());
        assert!(shelf.back());
        assert!(shelf.opened.is_none());
        assert!(!shelf.back());
    }

    #[test]
    fn typing_goes_into_the_field_and_enter_keeps_it_esc_drops_it() {
        let (reports, _) = mpsc::unbounded_channel();
        let mut shelf = Shelf {
            opened: Some(0),
            editing: Some(("cmd".into(), String::new())),
            page: Some(PageShown {
                id: "test".into(),
                asked: 0,
                page: Some(Ok(page())),
                fields: HashMap::new(),
                tools: Vec::new(),
            }),
            ..Shelf::default()
        };
        for c in "ab".chars() {
            assert_eq!(shelf.key(KeyCode::Char(c), &reports), Some(None));
        }
        shelf.key(KeyCode::Backspace, &reports);
        assert_eq!(shelf.editing, Some(("cmd".into(), "a".into())));
        shelf.key(KeyCode::Enter, &reports);
        assert!(shelf.editing.is_none());
        assert_eq!(shelf.page.as_ref().unwrap().fields["cmd"], "a");
        shelf.editing = Some(("cmd".into(), "zzz".into()));
        shelf.key(KeyCode::Esc, &reports);
        assert_eq!(
            shelf.page.as_ref().unwrap().fields["cmd"],
            "a",
            "Esc drops it"
        );
    }
}
