//! Several sessions in sight (`/split`, ⌘D, ⇧⌘D): beside and under the one in the window stand others that run, each in
//! a place of its own, and go on where the owner sees them. The keys, the field and the cards are the window's own
//! session's alone; a click into another, or ⌥⌘ and an arrow, make that one the window's — each stays where it stands,
//! only the field goes over. What was being written stays with the session it was written for.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;

use glut_app::session::Report;
use glut_app::{roles, text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{Key, Notice, NoticeTone, Split, SplitWay, Toast, grown, show_toast, words};
use schimmer::shell::{Palette, Slab, text_scale};
use tokio::sync::mpsc;

use super::attach::Coming;
use super::behind::{Made, state_of};
use super::overview::{OVERVIEW_WIDTH, Stands};
use super::providers::Unmade;
use super::{
    DETAILS_MIN, GAP, GAPS, GlutWindow, Next, PAD, PAGE_MIN, PageKind, RAIL, SIDES, Stage,
    page_slab,
};
use crate::live::{Inbox, Live, Wanted};
use crate::look;
use crate::panel::{self, State};
use crate::pictures::{Given, Picture};
use crate::steps::{BAR_ROOM, Outline, READING_WIDTH};
use crate::stood::{Seat, Stood};
use crate::texts::{fill, t};

/// The most sessions in sight, the window's own among them, as many as the terminal shows; how many columns they make,
/// and how many stand under one another in one.
const MOST: usize = 7;
const MOST_COLUMNS: usize = 4;
const MOST_ROWS: usize = 3;
/// The least height one takes, px in words of the look's own size: its head, a few lines, its field.
const ROW_MIN: f32 = 260.;
/// The room between the head's parts; that of the line that stands for the field, and its corner, the field's own, px.
const HEAD_GAP: f32 = 8.;
const LINE_PAD_X: f32 = 18.;
const LINE_PAD_Y: f32 = 10.;
const LINE_CORNER: f32 = 20.;
/// How far the pointer may move between press and release for a click that brings the session: more marks words.
const STILL: f32 = 4.;
/// How far the pill stands over the foot of the window's own session among others, px.
const PILL_EDGE: f32 = 12.;

/// A new session as `/split` asks for it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Begins<'a> {
    /// In a worktree of its own, its branch named so where a name is given.
    tree: Option<&'a str>,
    role: Option<&'a str>,
}

impl<'a> Begins<'a> {
    /// `[here|new|tree [branch]] [as <role>]`, as the terminal has it; `None` where other words stand there — a running
    /// session's name — or none.
    fn of(words: &'a str) -> Result<Option<Self>, String> {
        let mut words = words.split_whitespace().peekable();
        let mut begins = Self::default();
        if words.peek().is_none() {
            return Ok(None);
        }
        while let Some(word) = words.next() {
            match word {
                "here" | "new" => begins.tree = None,
                "tree" => {
                    let branch = words.next_if(|next| *next != "as");
                    begins.tree = Some(branch.unwrap_or_default());
                }
                "as" => {
                    let role = words.next().ok_or_else(|| tr!(split_as_usage).to_owned())?;
                    begins.role = Some(role);
                }
                "resume" => {
                    let (beside, below) = (t().session_beside, t().session_under);
                    let menu: [(&str, &dyn std::fmt::Display); 2] =
                        [("beside", &beside), ("below", &below)];
                    return Err(fill(t().split_resume, &menu));
                }
                _ => return Ok(None),
            }
        }
        Ok(Some(begins))
    }
}

/// Where another session comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Where {
    Beside,
    Under,
}

/// To a neighbour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum To {
    Left,
    Right,
    Up,
    Down,
}

/// What the owner was writing for a session as they went to another in sight.
#[derive(Default)]
struct Draft {
    words: String,
    pictures: Vec<Picture>,
    /// Pictures and documents for it that are still being read.
    reading: Vec<Coming>,
}

impl Draft {
    fn is_empty(&self) -> bool {
        self.words.is_empty() && self.pictures.is_empty() && self.reading.is_empty()
    }
}

/// A session that was starting in the window as the owner went to another in sight: it goes on starting, its place
/// kept.
struct Starts {
    /// Which start it is ([`GlutWindow::built`]).
    started: u64,
    /// What its place goes by until it runs.
    id: String,
    wanted: Wanted,
}

/// A place in the grid: the window's own session, or another by its id.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cell {
    Own,
    Other(String),
}

/// A column: its sessions from the top. The width the owner gives it, and the seams in it, go by its name, whoever
/// stands there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Column {
    name: u64,
    cells: Vec<Cell>,
}

/// How the window's own session stays in sight as the window leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Comes {
    /// The next one comes beside or under it.
    By(Where),
    /// The next one is `id`, whose place is kept for it.
    To(String),
}

/// Those that stood together when the window closed last, as they come back one after another, each to its old place.
struct Again {
    /// All of them.
    all: HashSet<String>,
    waits: VecDeque<Seat>,
    /// The one on its way.
    coming: Option<Seat>,
    /// The one that has the keys in the end.
    own: String,
}

impl Again {
    /// The one `id`, where it is still to come.
    fn awaits(&self, id: &str) -> Option<&Seat> {
        self.coming
            .iter()
            .chain(&self.waits)
            .find(|seat| seat.id == id)
    }
}

/// The sessions in sight, in columns from the left, each from the top.
pub(super) struct Sides {
    /// The window's own stands in it once, always; no column is empty.
    columns: Vec<Column>,
    /// How many columns were named.
    named: u64,
    /// The session the window leaves next stays in sight.
    next: Option<Comes>,
    /// How many columns there is room for, and how many under one another.
    room: (usize, usize),
    /// How many columns there would be room for once one more stands there: the panel folds by itself then.
    more: usize,
    drafts: HashMap<String, Draft>,
    starts: Vec<Starts>,
    /// What stood in sight together when the window closed last, until the owner took it or said no.
    stood: Option<Stood>,
    again: Option<Again>,
}

impl Default for Sides {
    fn default() -> Self {
        Self {
            columns: vec![Column {
                name: 0,
                cells: vec![Cell::Own],
            }],
            named: 0,
            next: None,
            room: (1, 1),
            more: 1,
            drafts: HashMap::new(),
            starts: Vec::new(),
            stood: None,
            again: None,
        }
    }
}

impl Sides {
    /// None but the window's own, and what stood there when it closed last, below `home`.
    pub(super) fn of(home: &Path) -> Self {
        Self {
            stood: Stood::read(home),
            ..Self::default()
        }
    }

    /// The owner goes elsewhere: nothing comes beside, neither what was to come next nor what stood there once.
    pub(super) fn goes_alone(&mut self) {
        self.next = None;
        self.again = None;
    }

    /// The one of those that stood together that was on its way comes once more: the owner overtook it by a click into
    /// another in sight.
    pub(super) fn comes_later(&mut self) {
        if let Some(again) = &mut self.again
            && let Some(coming) = again.coming.take()
        {
            again.waits.push_front(coming);
        }
    }

    /// How the session the window leaves was to stay in sight, told once: whatever the owner does instead calls it off.
    pub(super) fn goes_on(&mut self) -> Option<Comes> {
        self.next.take()
    }

    /// The owner went to the session `id` themselves: the keys stay there once the others are back.
    pub(super) fn keys_go_to(&mut self, id: &str) {
        if let Some(again) = &mut self.again {
            id.clone_into(&mut again.own);
        }
    }

    /// Whether what is being written belongs to the session it is written for, not to the window: others stand in
    /// sight, or have words waiting for them.
    pub(super) fn apart(&self) -> bool {
        !self.come_back() && (self.others().next().is_some() || !self.drafts.is_empty())
    }

    /// Whether those that stood together are on their way back: the window goes from one to the next by itself.
    pub(super) fn come_back(&self) -> bool {
        self.again.is_some()
    }

    /// The session the window goes on with where its own ends: the neighbour, if there is one that `runs`.
    pub(super) fn next_to(&self, runs: impl Fn(&str) -> bool) -> Option<String> {
        let near = [To::Right, To::Left, To::Down, To::Up];
        let mut near = near.into_iter().filter_map(|to| self.neighbour(to));
        near.find(|id| runs(id)).map(str::to_owned)
    }

    /// Whether the place of `id` is kept for a session that only starts.
    fn starts(&self, id: &str) -> bool {
        self.starts.iter().any(|starts| starts.id == id)
    }

    /// Columns apart by `|`, those under one another by a blank, the window's own as `_`.
    #[cfg(test)]
    pub(super) fn said(&self) -> String {
        said(&self.columns)
    }

    fn cells(&self) -> impl Iterator<Item = &Cell> {
        self.columns.iter().flat_map(|column| &column.cells)
    }

    fn others(&self) -> impl Iterator<Item = &String> {
        self.cells().filter_map(|cell| match cell {
            Cell::Other(id) => Some(id),
            Cell::Own => None,
        })
    }

    pub(super) fn holds(&self, id: &str) -> bool {
        self.others().any(|other| other == id)
    }

    /// Whether words or pictures of the owner's wait for the session `id`.
    pub(super) fn drafted(&self, id: &str) -> bool {
        self.drafts.contains_key(id)
    }

    /// What was `given` out for the session `id` came back from the owner's editor as `text`, while the window is
    /// elsewhere: it stands in the field once the window is there.
    pub(super) fn adds_draft(&mut self, id: &str, given: &str, text: String) {
        let draft = self.drafts.entry(id.to_owned()).or_default();
        if draft.words.trim_end() == given.trim_end() {
            draft.words = text;
        } else {
            let both = [text, std::mem::take(&mut draft.words)];
            let both: Vec<String> = both.into_iter().filter(|one| !one.is_empty()).collect();
            draft.words = both.join("\n");
        }
        if draft.is_empty() {
            self.drafts.remove(id);
        }
    }

    /// What was begun for the session `from` is begun for `to` now, before what is there.
    pub(super) fn hands_draft(&mut self, from: &str, to: &str) {
        let Some(draft) = self.drafts.remove(from) else {
            return;
        };
        self.adds_draft(to, "", draft.words);
        let theirs = self.drafts.entry(to.to_owned()).or_default();
        theirs.reading.extend(draft.reading);
        for picture in draft.pictures {
            self.picture_for(to, Some(picture));
        }
        // An empty one stands for nobody.
        self.picture_for(to, None);
    }

    /// The words begun for the session `id`.
    pub(super) fn draft_of(&self, id: &str) -> &str {
        self.drafts.get(id).map_or("", |draft| draft.words.as_str())
    }

    pub(super) fn holds_words(&self) -> bool {
        !self.drafts.is_empty()
    }

    /// The picture `number`, still being read for a session the window left, and whose it is.
    pub(super) fn read_for(&mut self, number: u64) -> Option<(String, Coming)> {
        self.drafts.iter_mut().find_map(|(id, draft)| {
            let at = draft.reading.iter().position(|one| one.id == number)?;
            Some((id.clone(), draft.reading.remove(at)))
        })
    }

    /// `picture` waits with the words begun for the session `id`; without one, whether anything still does is looked
    /// at.
    pub(super) fn picture_for(&mut self, id: &str, picture: Option<Picture>) {
        let draft = self.drafts.entry(id.to_owned()).or_default();
        if let Some(picture) = picture {
            let at = draft
                .pictures
                .partition_point(|before| before.id < picture.id);
            draft.pictures.insert(at, picture);
        }
        if draft.is_empty() {
            self.drafts.remove(id);
        }
    }

    /// `mention` goes into the words begun for the session `id`, at their end.
    pub(super) fn names_in(&mut self, id: &str, mention: &str) {
        let words = &mut self.drafts.entry(id.to_owned()).or_default().words;
        if !words.is_empty() && !words.ends_with(char::is_whitespace) {
            words.push(' ');
        }
        words.push_str(mention);
    }

    /// The pictures that wait with the words begun for others.
    pub(super) fn pictures(&self) -> impl Iterator<Item = &Picture> {
        self.drafts.values().flat_map(|draft| &draft.pictures)
    }

    /// Those still being read.
    pub(super) fn coming(&self) -> impl Iterator<Item = &Coming> {
        self.drafts.values().flat_map(|draft| &draft.reading)
    }

    /// `cells` as a new column.
    fn column(&mut self, cells: Vec<Cell>) -> Column {
        self.named += 1;
        Column {
            name: self.named,
            cells,
        }
    }

    /// Where `cell` stands: its column, and its row there.
    fn place(&self, cell: &Cell) -> Option<(usize, usize)> {
        self.columns.iter().enumerate().find_map(|(at, column)| {
            let row = column.cells.iter().position(|other| other == cell)?;
            Some((at, row))
        })
    }

    fn own(&self) -> (usize, usize) {
        self.place(&Cell::Own).unwrap_or_default()
    }

    /// Those there is room for: of the columns, and in each, the ones next to the window's own.
    fn shown(&self) -> Vec<Column> {
        let (own, row) = self.own();
        let columns = near(&self.columns, own, self.room.0);
        columns
            .iter()
            .map(|column| Column {
                name: column.name,
                cells: near(&column.cells, row, self.room.1).to_vec(),
            })
            .collect()
    }

    /// The session `left`, the window's own until now, stays in its place, and the window's own comes beside or under
    /// it.
    fn part(&mut self, left: String, way: Where) {
        let (at, row) = self.own();
        self.columns[at].cells[row] = Cell::Other(left);
        match way {
            Where::Beside => {
                let column = self.column(vec![Cell::Own]);
                self.columns.insert(at + 1, column);
            }
            Where::Under => self.columns[at].cells.insert(row + 1, Cell::Own),
        }
    }

    /// The window goes to `id`, one of these, and leaves `left` in its own place: both stay where they stand.
    fn trade(&mut self, id: &str, left: Option<String>) {
        let own = self.own();
        let Some(comes) = self.place(&Cell::Other(id.to_owned())) else {
            return;
        };
        self.columns[comes.0].cells[comes.1] = Cell::Own;
        match left {
            Some(left) => self.columns[own.0].cells[own.1] = Cell::Other(left),
            None => self.take(own),
        }
    }

    /// The window's own session and the one at `there` trade places.
    fn swap(&mut self, there: (usize, usize)) {
        let own = self.own();
        let other = std::mem::replace(&mut self.columns[there.0].cells[there.1], Cell::Own);
        self.columns[own.0].cells[own.1] = other;
    }

    /// The place `at` goes, and its column where that is empty then.
    fn take(&mut self, (column, row): (usize, usize)) {
        self.columns[column].cells.remove(row);
        if self.columns[column].cells.is_empty() {
            self.columns.remove(column);
        }
    }

    /// `id` is in sight no more.
    fn remove(&mut self, id: &str) {
        if let Some(at) = self.place(&Cell::Other(id.to_owned())) {
            self.take(at);
        }
    }

    /// The neighbour of the window's own on that side: in the column there the one that stands as high, or the last.
    fn neighbour(&self, to: To) -> Option<&str> {
        let (column, row) = self.own();
        let cell = match to {
            To::Up => self.columns[column].cells.get(row.checked_sub(1)?)?,
            To::Down => self.columns[column].cells.get(row + 1)?,
            To::Left | To::Right => {
                let column = if to == To::Left {
                    column.checked_sub(1)?
                } else {
                    column + 1
                };
                let cells = &self.columns.get(column)?.cells;
                cells.get(row).or_else(|| cells.last())?
            }
        };
        match cell {
            Cell::Other(id) => Some(id),
            Cell::Own => None,
        }
    }
}

/// The `most` of `all` that stand next to the one at `at`, itself among them: those after it go first.
fn near<T>(all: &[T], at: usize, most: usize) -> &[T] {
    let most = most.clamp(1, all.len().max(1));
    let end = (at + most).min(all.len());
    &all[end.saturating_sub(most)..end]
}

/// A change of the field under way.
pub(super) enum Due {
    Empties,
    /// Words that come before what stands there.
    Gives(String),
}

impl GlutWindow {
    /// The id of the session that runs in the window.
    pub(super) fn own_id(&self) -> Option<String> {
        match &self.stage {
            Stage::Talking(live) => Some(live.kept.id.clone()),
            _ => None,
        }
    }

    /// The places in sight now: the window's own alone wherever the conversation is not.
    fn places(&self) -> Vec<Column> {
        if self.page == PageKind::Conversation {
            self.sides.shown()
        } else {
            Sides::default().columns
        }
    }

    /// Whether the session `id` is seen beside or under the window's own.
    pub(super) fn in_sight(&self, id: &str) -> bool {
        self.all_in_sight().iter().any(|other| other == id)
    }

    /// `columns` stand in sight, for a picture: the window's own where no id is.
    #[cfg(feature = "shots")]
    pub(super) fn pose_sides(&mut self, columns: Vec<Vec<Option<String>>>) {
        let cell = |id: Option<String>| id.map_or(Cell::Own, Cell::Other);
        let column = |ids: Vec<Option<String>>| ids.into_iter().map(cell).collect();
        let columns = columns.into_iter().map(column).collect::<Vec<_>>();
        self.sides.columns = columns
            .into_iter()
            .map(|cells| self.sides.column(cells))
            .collect();
    }

    /// `stood` is offered as after a start.
    #[cfg(any(test, feature = "shots"))]
    pub(super) fn offers_again(&mut self, stood: Stood) {
        self.sides.stood = Some(stood);
    }

    /// Whether another session is in sight: each says then which it is.
    pub(super) fn is_split(&self) -> bool {
        !self.all_in_sight().is_empty()
    }

    /// Whether another one stands under the window's own.
    pub(super) fn stands_over_another(&self) -> bool {
        let places = self.places();
        let mut columns = places.iter().map(|column| &column.cells);
        columns.any(|cells| cells.contains(&Cell::Own) && cells.last() != Some(&Cell::Own))
    }

    /// The others in sight.
    pub(super) fn all_in_sight(&self) -> Vec<String> {
        let places = self.places().into_iter().flat_map(|column| column.cells);
        let id = |cell| match cell {
            Cell::Other(id) => Some(id),
            Cell::Own => None,
        };
        places.filter_map(id).collect()
    }

    /// Whether something moves in another one in sight.
    pub(super) fn works_beside(&self) -> bool {
        let mut behind = self.behind.iter().map(|one| &one.live);
        behind.any(|live| {
            let moves = live.busy() || live.runs_own() || live.subagents() > 0;
            moves && self.in_sight(&live.kept.id)
        })
    }

    /// How many sessions the window has room for, with what else stands beside the conversation; `narrow` says whether
    /// the panel folds by itself beside so many columns.
    pub(super) fn measure_sides(
        &mut self,
        window: &Window,
        narrow: impl Fn(usize) -> bool,
        cx: &App,
    ) {
        let (reading, interface) = (look::reading_scale(cx), text_scale(cx));
        let size = window.viewport_size();
        let width = f32::from(size.width);
        let also = if self.detailed() && self.details_fit() {
            DETAILS_MIN * reading
        } else if self.overview_stands(cx) == Stands::Beside {
            OVERVIEW_WIDTH * reading
        } else {
            0.
        };
        let panel = |folded: bool| {
            if folded {
                RAIL * interface + GAPS
            } else {
                SIDES * interface
            }
        };
        let folded = self.panel_folded(cx);
        self.sides.room = (
            columns_in(width - panel(folded) - also, cx),
            fit(f32::from(size.height), ROW_MIN * reading, MOST_ROWS),
        );
        // What stands beside the conversation by itself makes room for one the owner asks for.
        let folds = folded || narrow(self.sides.columns.len() + 1);
        self.sides.more = columns_in(width - panel(folds), cx);
    }

    /// Whether the columns there are still stand beside each other with the overview or Details at their side: in a
    /// window as wide as `width` px, the panel folded. What an open question is about stands on its card else.
    pub(super) fn leaves_room_beside(&self, width: f32, cx: &App) -> bool {
        if self.page != PageKind::Conversation {
            return true;
        }
        let (reading, interface) = (look::reading_scale(cx), text_scale(cx));
        let room = width - RAIL * interface - GAPS;
        let stand = columns_in(room, cx).min(self.sides.columns.len());
        stand < 2 || columns_in(room - OVERVIEW_WIDTH * reading, cx) >= stand
    }

    /// The width `columns` beside each other want but for the window's own, px in words of the look's own size.
    pub(super) fn sides_want(columns: usize) -> f32 {
        #[expect(clippy::cast_precision_loss)]
        let many = columns.saturating_sub(1) as f32;
        many * PAGE_MIN
    }

    /// How many columns there are, in sight or not.
    pub(super) fn sides_wide(&self) -> usize {
        self.sides.columns.len()
    }

    /// Forgets those that ended; each draws anew where it was left.
    pub(super) fn tidy_sides(&mut self, cx: &mut Context<Self>) {
        let runs = |id: &str| self.behind.iter().any(|one| one.live.kept.id == id);
        let again = self.sides.again.as_ref();
        let comes = |id: &str| {
            again.is_some_and(|again| again.awaits(id).is_some()) || self.sides.starts(id)
        };
        let others = self.sides.others().filter(|id| !comes(id));
        let (stand, ended): (Vec<String>, Vec<String>) = others.cloned().partition(|id| runs(id));
        for id in ended {
            self.sides.remove(&id);
        }
        for id in stand {
            self.history.keeps(&id);
        }
        if self.clock.is_none() && self.works_beside() {
            self.run_clock(cx);
        }
        if self.may_come() {
            // What leads there draws the page anew: once this frame is through.
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                this.update(cx, Self::next_comes).ok();
            });
        }
    }

    /// Whether the next of those that stood together may come: the one before is there, or could not come.
    fn may_come(&self) -> bool {
        self.sides.come_back() && self.loading.is_none() && self.settled()
    }

    /// Whether nothing is on its way into the window: what it shows stays until somebody goes elsewhere.
    pub(super) fn settled(&self) -> bool {
        matches!(
            self.stage,
            Stage::Talking(_) | Stage::Reading(_) | Stage::Failed { .. } | Stage::Empty { .. }
        )
    }

    /// The next of those that stood together comes to its place; after the last one the keys go where they were.
    pub(super) fn next_comes(&mut self, cx: &mut Context<Self>) {
        if !self.may_come() {
            return;
        }
        let Some(again) = &mut self.sides.again else {
            return;
        };
        // One that did not come leaves no place behind.
        again.coming = None;
        if let Some(seat) = again.waits.pop_front() {
            again.coming = Some(seat.clone());
            self.goes_to_its_place(seat, cx);
            return cx.notify();
        }
        let (all, own) = (again.all.clone(), again.own.clone());
        if self.own_id().as_ref() != Some(&own) {
            // Whoever looks something up in the settings meanwhile stays there.
            let page = self.page;
            self.bring(&own, cx);
            self.page = page;
        }
        // Until now, for what was being written goes along with the window while they come.
        self.sides.again = None;
        let shown = self.shown_session().map(|kept| kept.id.clone());
        let there = |id: &String| {
            shown.as_ref() == Some(id) || self.each_live().any(|live| live.kept.id == *id)
        };
        let missing = all.iter().filter(|id| !there(id)).count();
        if missing > 0 {
            let says = if missing == 1 {
                t().stood_missing_one.to_owned()
            } else {
                fill(t().stood_missing, &[("n", &missing)])
            };
            show_toast(Toast::new(says, t().dismiss), cx);
        }
        cx.notify();
    }

    /// The window goes to `seat`, whose place is kept for it.
    fn goes_to_its_place(&mut self, seat: Seat, cx: &mut Context<Self>) {
        let Seat { id, project } = seat;
        self.sides.next = Some(Comes::To(id.clone()));
        let (find, page) = (None, self.page);
        self.go_to_next(Next::Session { id, project, find }, cx);
        self.page = page;
    }

    /// The sessions that stood in sight together when the window closed last come back, one after another, each to its
    /// old place.
    pub(super) fn stand_again(&mut self, cx: &mut Context<Self>) {
        let Some(Stood { columns, own }) = self.sides.stood.take() else {
            return;
        };
        let mut waits: VecDeque<Seat> = columns.iter().flatten().cloned().collect();
        let all = waits.iter().map(|seat| seat.id.clone()).collect();
        let Some(first) = waits.pop_front() else {
            return;
        };
        let cell = |seat: Seat| Cell::Other(seat.id);
        self.sides.columns = columns
            .into_iter()
            .map(|seats| self.sides.column(seats.into_iter().map(cell).collect()))
            .collect();
        self.sides.columns[0].cells[0] = Cell::Own;
        self.sides.again = Some(Again {
            all,
            waits,
            coming: Some(first.clone()),
            own,
        });
        self.goes_to_its_place(first, cx);
        cx.notify();
    }

    /// The window leaves its own session, `left` where it still runs: the next one `comes` to its place in sight, the
    /// one left staying in its own.
    pub(super) fn sides_go_on(&mut self, comes: Option<Comes>, left: Option<String>) {
        match (comes, left) {
            (Some(Comes::By(way)), Some(left)) => self.sides.part(left, way),
            (Some(Comes::To(id)), left) => {
                // Those that stood together come back alone: what the window showed before them does not stay.
                let again = self.sides.again.as_ref();
                let stays = |left: &String| again.is_none_or(|again| again.all.contains(left));
                let left = left.filter(stays);
                self.sides.trade(&id, left);
            }
            _ => {}
        }
    }

    /// Over the field of a new session, right after the start: what stood in sight together when the window closed.
    pub(super) fn stood_over(&self, live: &Live, cx: &mut Context<Self>) -> Option<AnyElement> {
        let stood = self.sides.stood.as_ref()?;
        if holds_talk(live) || self.is_split() {
            return None;
        }
        let texts = t();
        let n = stood.count();
        let close = cx.listener(|view, _, _, cx| {
            view.sides.stood = None;
            cx.notify();
        });
        let open = cx.listener(|view, _, _, cx| view.stand_again(cx));
        let shown = div().debug_selector(|| "stood-together".into());
        // Where there is little room, the key says it all.
        if self.tight || self.low {
            let open = Key::new("stood-open", fill(texts.stood_open_n, &[("n", &n)]))
                .small()
                .on_click(open);
            let close = Key::icon_only("stood-close", IconName::Close, texts.close)
                .small()
                .quiet()
                .on_click(close);
            let row = h_flex()
                .justify_center()
                .items_center()
                .gap(grown(HEAD_GAP));
            return Some(shown.child(row.child(open).child(close)).into_any_element());
        }
        let says = fill(texts.stood_together, &[("n", &n)]);
        let notice = Notice::new("stood-together", NoticeTone::Info, says)
            .action(texts.stood_open, open)
            .closable(texts.close, close);
        Some(shown.child(notice).into_any_element())
    }

    /// The window closes: what stands in sight together is offered at its next start.
    pub(super) fn keep_sides(&self) {
        // Neither taken nor refused: it is offered once more.
        if self.sides.stood.is_some() && self.sides.others().next().is_none() {
            return;
        }
        let again = self.sides.again.as_ref();
        let seat = |cell: &Cell| {
            let (live, project) = match (cell, &self.stage) {
                (Cell::Own, Stage::Talking(live)) => (&**live, self.project.clone()?),
                (Cell::Own, Stage::Reading(reading)) => {
                    let (id, project) = (reading.kept.id.clone(), self.project.clone()?);
                    return Some(Seat { id, project });
                }
                // Still on its way back.
                (Cell::Own, _) => return again.and_then(|again| again.coming.clone()),
                (Cell::Other(id), _) => {
                    if let Some(seat) = again.and_then(|again| again.awaits(id)) {
                        return Some(seat.clone());
                    }
                    let one = self.behind.iter().find(|one| one.live.kept.id == *id)?;
                    (&*one.live, one.project().to_owned())
                }
            };
            // One nobody wrote in is kept nowhere, and a helper's copy goes with it.
            let id = live.kept.id.clone();
            (holds_talk(live) && !self.team.in_copy(live.seat.id)).then_some(Seat { id, project })
        };
        let columns = self.sides.columns.iter();
        let mut columns: Vec<Vec<Seat>> = columns
            .map(|column| column.cells.iter().filter_map(seat).collect())
            .collect();
        columns.retain(|column| !column.is_empty());
        let first = columns.first().and_then(|column| column.first());
        let own = again.map(|again| again.own.clone());
        let own = own.or_else(|| self.own_id()).filter(|own| {
            let mut seats = columns.iter().flatten();
            seats.any(|seat| seat.id == *own)
        });
        let stood = own
            .or_else(|| first.map(|seat| seat.id.clone()))
            .map(|own| Stood { columns, own })
            .filter(|stood| stood.count() > 1);
        if let Err(reason) = Stood::save(stood.as_ref(), &self.home) {
            eprintln!("glut-gui: {reason}");
        }
    }

    /// The window goes to `id`, which may stand in sight, and leaves its own: each keeps its place.
    pub(super) fn trade_sides(&mut self, id: &str) {
        // One that only starts comes once more, to the same place.
        let coming = self.sides.again.as_ref();
        let coming = coming.and_then(|again| again.coming.as_ref());
        let coming = coming.filter(|_| !self.settled());
        let coming = coming.map(|seat| seat.id.clone());
        let left = self
            .own_id()
            .or(coming)
            .or_else(|| self.goes_on_starting(id));
        self.sides_go_on(Some(Comes::To(id.to_owned())), left);
    }

    /// The session that starts in the window beside others goes on starting as the owner goes to `to`, one of them;
    /// what its place goes by then.
    fn goes_on_starting(&mut self, to: &str) -> Option<String> {
        if !matches!(self.stage, Stage::Starting(_)) || !self.sides.holds(to) {
            return None;
        }
        let Stage::Starting(wanted) = std::mem::replace(&mut self.stage, Stage::Closed) else {
            return None;
        };
        let started = self.started;
        let id = match &wanted.kept {
            Some(kept) => kept.id.clone(),
            None => format!("starting-{started}"),
        };
        self.sides.starts.push(Starts {
            started,
            id: id.clone(),
            wanted,
        });
        Some(id)
    }

    /// Start `started` ended with `built`, the window being elsewhere: where its place was kept, the session goes
    /// there.
    pub(super) fn built_beside(
        &mut self,
        started: u64,
        built: Result<Made, Unmade>,
        reports: mpsc::UnboundedSender<Report>,
        inbox: mpsc::UnboundedReceiver<Report>,
        cx: &mut Context<Self>,
    ) {
        let mut starts = self.sides.starts.iter();
        let Some(at) = starts.position(|starts| starts.started == started) else {
            return self.hand_back(built);
        };
        let Starts { id, wanted, .. } = self.sides.starts.remove(at);
        cx.notify();
        // Put out of sight meanwhile, a new one is wanted no more; a kept one the owner may look for.
        if !self.sides.holds(&id) && wanted.kept.is_none() {
            self.hand_back(built);
            return self.drops(wanted.tree, cx);
        }
        let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let made = match built {
            Ok(made) => self.live_from(wanted, made, reports, Arc::clone(&inbox), cx),
            Err(unmade) => {
                self.drops(wanted.tree, cx);
                Err(match unmade {
                    Unmade::Lacks(_) => t().side_lacks.to_owned(),
                    Unmade::Why(reason) => reason,
                })
            }
        };
        match made {
            Ok(live) => {
                let now = live.kept.id.clone();
                if let Some((column, row)) = self.sides.place(&Cell::Other(id)) {
                    self.sides.columns[column].cells[row] = Cell::Other(now.clone());
                }
                let carry = Self::carries(now, inbox, cx);
                self.put_behind(Box::new(live), Some(carry), None);
                self.sync_team(cx);
                self.meet_others(cx);
            }
            Err(reason) => {
                self.sides.remove(&id);
                let reason = text::clean(&reason);
                panel::grave(fill(t().session_not_opened, &[("reason", &reason)]), cx);
            }
        }
    }

    /// Whether words or pictures in the field are the window's own session's alone, and go where it goes.
    pub(super) fn begun_here(&self, cx: &App) -> bool {
        self.sides.apart()
            && !(self.pictures.is_empty()
                && self.being_read.is_empty()
                && self.field_words(cx).trim().is_empty())
    }

    /// What stands in the field, and `asked` with it, stays with the session `id`, whose it is.
    pub(super) fn hold_draft(&mut self, id: &str, asked: Option<String>, cx: &mut Context<Self>) {
        let words = asked.into_iter().chain([self.field_words(cx)]);
        let words = words.filter(|words| !words.trim().is_empty());
        let words = words.collect::<Vec<_>>().join("\n");
        let draft = Draft {
            words,
            pictures: std::mem::take(&mut self.pictures),
            reading: std::mem::take(&mut self.being_read),
        };
        if draft.is_empty() {
            return self.vim_anew();
        }
        self.sides.drafts.insert(id.to_owned(), draft);
        self.empty_field(cx);
    }

    /// What stands in the field once all that is due in it is done: whoever goes on from one session to the next in one
    /// go takes along what is each one's.
    pub(super) fn field_words(&self, cx: &App) -> String {
        let stands = self.input.read(cx).value().to_string();
        self.due.iter().fold(stands, |stands, due| match due {
            Due::Empties => String::new(),
            Due::Gives(words) if stands.trim().is_empty() => words.clone(),
            Due::Gives(words) => format!("{words}\n{stands}"),
        })
    }

    /// Nothing stands in the field any more.
    pub(super) fn empty_field(&mut self, cx: &mut Context<Self>) {
        self.vim_anew();
        self.changes_field(Due::Empties, cx);
    }

    /// `due` is done with the window at hand, after what was due before it.
    pub(super) fn changes_field(&mut self, due: Due, cx: &mut Context<Self>) {
        self.due.push_back(due);
        self.in_window(cx, |view, window, cx| match view.due.pop_front() {
            Some(Due::Empties) => view
                .input
                .update(cx, |field, cx| field.set_value("", window, cx)),
            Some(Due::Gives(words)) => view.put(&words, "\n", window, cx),
            None => {}
        });
    }

    /// What was begun for the session `id` stands in the field again.
    pub(super) fn draft_back(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(draft) = self.sides.drafts.remove(id) {
            let Draft {
                words,
                pictures,
                reading,
            } = draft;
            self.take_in(pictures);
            self.being_read.extend(reading);
            if !words.is_empty() {
                self.give_back(words, cx);
            }
        }
    }

    /// The session `id` ends: what was begun for it goes with it, the owner said so.
    pub(super) fn gone_from_sight(&mut self, id: &str) {
        self.sides.drafts.remove(id);
        self.sides.remove(id);
    }

    /// Goes to `next`, the window's own session staying in sight.
    fn go_beside(&mut self, next: Next, way: Where, cx: &mut Context<Self>) {
        self.beside_own(way, cx, |view, cx| view.go_to_next(next, cx));
    }

    /// Has the window go elsewhere, its own session staying in sight.
    fn beside_own(
        &mut self,
        way: Where,
        cx: &mut Context<Self>,
        goes: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        // What the owner began to open before is overtaken.
        self.drop_load();
        self.sides.next = self.own_id().map(|_| Comes::By(way));
        goes(self, cx);
        // Only one still being read is on its way: nothing else may divide the window later.
        if self.loading.is_none() {
            self.sides.goes_on();
        }
    }

    /// Why no other session comes there now.
    fn no_room(&self, way: Where) -> Option<&'static str> {
        let column = &self.sides.columns[self.sides.own().0];
        let narrow = self.sides.columns.len() >= self.sides.more;
        let low = column.cells.len() >= self.sides.room.1;
        if self.sides.cells().count() >= MOST {
            return Some(t().split_most);
        }
        match way {
            Where::Beside if !narrow => None,
            Where::Under if !low => None,
            _ if narrow && low => Some(t().split_full),
            Where::Beside => Some(t().split_narrow),
            Where::Under => Some(t().split_low),
        }
    }

    /// ⌘D and ⇧⌘D: another session beside or under the one in the window — the running one left last, else a new one.
    pub(crate) fn split_key(&mut self, way: Where, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) || !matches!(self.stage, Stage::Talking(_)) {
            return;
        }
        if self.page != PageKind::Conversation {
            return self.go_page(PageKind::Conversation, cx);
        }
        if let Err(reason) = self.split_off("", way, cx) {
            panel::grave(reason, cx);
        }
    }

    /// `/split`: another session beside the one in the window, or — `/split below` — under it: the running one left
    /// last, else a new one; with `here` or `new` a new one, with `tree [branch]` one in a worktree of its own, playing
    /// a role with `as <role>`; with a name the running one called so. `/split off`: the window's own alone again.
    ///
    /// # Errors
    ///
    /// Why none comes.
    pub(super) fn split(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let (first, others) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        match first {
            "below" => self.split_off(others.trim(), Where::Under, cx),
            "off" if others.trim().is_empty() => {
                self.stand_alone(cx);
                Ok(())
            }
            _ => self.split_off(rest, Where::Beside, cx),
        }
    }

    fn split_off(
        &mut self,
        wanted: &str,
        way: Where,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        // The one called so goes before the words of the command, but for these alone: they stand for nothing else.
        let whole = !matches!(wanted, "here" | "new" | "tree")
            && self
                .running_named(wanted, cx)
                .is_some_and(|named| named.is_whole());
        let begins = if whole { None } else { Begins::of(wanted)? };
        if let Some(role) = begins.as_ref().and_then(|begins| begins.role)
            && let Stage::Talking(live) = &self.stage
        {
            // Said before anything is made: without it the new one would be free to do more than the owner meant.
            roles::known(&live.parts, role)?;
        }
        let mut named = None;
        if begins.is_none() && !wanted.is_empty() {
            let own = self.own_id();
            let id = self.running_named(wanted, cx).map(|named| named.id);
            let Some(id) = id.filter(|id| Some(id) != own.as_ref()) else {
                return Err(fill(t().send_unknown, &[("name", &wanted)]));
            };
            if self.sides.holds(&id) {
                self.bring(&id, cx);
                return Ok(());
            }
            named = Some(id);
        }
        if let Some(reason) = self.no_room(way) {
            return Err(reason.to_owned());
        }
        if wanted.is_empty() {
            let mut behind = self.behind.iter().rev().map(|one| &one.live.kept.id);
            named = behind.find(|id| !self.sides.holds(id)).cloned();
        }
        if let Some(id) = named {
            self.beside_own(way, cx, |view, cx| {
                view.bring(&id, cx);
            });
            return Ok(());
        }
        let begins = begins.unwrap_or_default();
        let role = begins.role.map(str::to_owned);
        if let Some(branch) = begins.tree {
            self.new_in_tree(None, branch.to_owned(), role, cx);
            // Said after: whatever the owner begins calls off what was on its way.
            self.sides.next = self.tree_comes().then_some(Comes::By(way));
        } else {
            self.beside_own(way, cx, |view, cx| view.open_new(role, cx));
        }
        Ok(())
    }

    /// `/swap`: the window's own session trades places with its neighbour, or with the `n`th in sight, counted down
    /// each column from the left.
    ///
    /// # Errors
    ///
    /// Where none stands there.
    pub(super) fn swap_sides(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let sides = &self.sides;
        let mut seen = self.places().into_iter().flat_map(|column| column.cells);
        let there = match rest.trim() {
            "" => [To::Right, To::Left, To::Down, To::Up]
                .into_iter()
                .filter_map(|to| sides.neighbour(to))
                .find(|id| self.in_sight(id))
                .map(|id| Cell::Other(id.to_owned())),
            place => place
                .parse::<usize>()
                .ok()
                .and_then(|n| seen.nth(n.checked_sub(1)?)),
        };
        let there = there.and_then(|cell| sides.place(&cell));
        let Some(there) = there.filter(|there| *there != sides.own()) else {
            return Err(t().swap_none.to_owned());
        };
        self.sides.swap(there);
        cx.notify();
        Ok(())
    }

    /// The panel's word on the session `id`: opened beside or under the window's own.
    pub(super) fn open_there(
        &mut self,
        id: String,
        project: std::path::PathBuf,
        way: Where,
        cx: &mut Context<Self>,
    ) {
        self.panel_done(cx);
        self.turn_to(PageKind::Conversation, cx);
        if self.sides.holds(&id) {
            self.bring(&id, cx);
            return;
        }
        if let Some(reason) = self.no_room(way).filter(|_| self.own_id().is_some()) {
            return panel::grave(reason, cx);
        }
        let find = None;
        self.go_beside(Next::Session { id, project, find }, way, cx);
    }

    /// The session `id` is in sight no more: it goes on behind the window.
    pub(super) fn put_away(&mut self, id: &str, cx: &mut Context<Self>) {
        self.sides.remove(id);
        self.end_rested(cx);
        cx.notify();
    }

    /// ⌘W: another page goes, back to the conversation; there, with several in sight, the session with the keys goes on
    /// out of sight, and they go to its neighbour. Whether there was something to close so — else the window goes.
    pub(crate) fn close_side(&mut self, cx: &mut Context<Self>) -> bool {
        // What stands under a dialog waits for it.
        if self.behind_dialog(cx) {
            return true;
        }
        if self.page != PageKind::Conversation {
            self.go_page(PageKind::Conversation, cx);
            return true;
        }
        if !self.is_split() {
            return false;
        }
        // While one of them only starts there is nowhere to go: the window stays open all the same.
        let next = self.neighbour_running();
        let Some(next) = next.filter(|_| !matches!(self.stage, Stage::Starting(_))) else {
            return true;
        };
        // What stands there without running — one only read, one that could not be made — is left as the window goes.
        let own = self.own_id();
        self.go_there(&next, cx);
        if self.own_id().is_some_and(|now| now == next)
            && let Some(own) = own
        {
            self.put_away(&own, cx);
        }
        true
    }

    /// The window's own session stands alone again; the others go on behind it.
    pub(crate) fn stand_alone(&mut self, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) || self.sides.others().next().is_none() {
            return;
        }
        // Nor does one come that is still on its way.
        self.sides.goes_alone();
        self.sides.columns = Sides::default().columns;
        self.end_rested(cx);
        cx.notify();
    }

    /// The neighbour the window goes on with where its own session ends.
    pub(super) fn neighbour_running(&self) -> Option<String> {
        let runs = |id: &str| self.behind.iter().any(|one| one.live.kept.id == id);
        self.sides.next_to(runs)
    }

    /// ⌥⌘ and an arrow: to the neighbour there.
    pub(crate) fn go_to_side(&mut self, to: To, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) || self.page != PageKind::Conversation {
            return;
        }
        // One there is no room for comes into sight with it.
        if let Some(id) = self.sides.neighbour(to).map(str::to_owned) {
            self.go_there(&id, cx);
        }
    }

    /// To the session `id`, in sight, the keys with it: whatever of the page was pressed or marked had them.
    pub(super) fn go_there(&mut self, id: &str, cx: &mut Context<Self>) {
        self.go_to(id, cx);
        // From the window they go on to its field, or to the card that waits there.
        self.in_window(cx, |view, window, cx| {
            if !view.behind_dialog(cx) {
                view.focus.focus(window, cx);
                cx.notify();
            }
        });
    }

    /// The slab the window's own session stands in: the page's while it is alone, else its column's.
    pub(super) fn own_slab(&self) -> SharedString {
        let places = self.places();
        let own = places
            .iter()
            .find(|column| column.cells.contains(&Cell::Own));
        match own {
            Some(own) if places.len() > 1 => slab_of(own.name),
            _ => page_slab(self.page),
        }
    }

    /// The columns left and right of the one the window's own session stands in, and that one with `own` in its place.
    pub(super) fn grid(
        &self,
        own: AnyElement,
        cx: &mut Context<Self>,
    ) -> (Vec<Slab>, AnyElement, Vec<Slab>) {
        let least = PAGE_MIN * look::reading_scale(cx).max(text_scale(cx));
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let (mut own, mut page) = (Some(own), None);
        for Column { name, cells } in self.places() {
            let here = cells.contains(&Cell::Own);
            let drawn: Vec<AnyElement> = cells
                .iter()
                .filter_map(|cell| match cell {
                    Cell::Own => own.take(),
                    Cell::Other(id) => Some(self.side_page(id, cx)),
                })
                .collect();
            let column = stacked(name, drawn);
            if here {
                page = Some(column);
                continue;
            }
            let slab = Slab::new(slab_of(name), column).min(least).grow(1.);
            if page.is_none() {
                left.push(slab);
            } else {
                right.push(slab);
            }
        }
        let page = page.unwrap_or_else(|| Empty.into_any_element());
        (left, page, right)
    }

    /// `page`, the window's own session, among others: under a head that names it, and with the `pill` over its foot
    /// where another stands under it — else that floats over the slab, as it does over one alone.
    pub(super) fn own_page(
        &self,
        page: AnyElement,
        pill: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = Palette::of(cx);
        let pill = pill.map(|pill| {
            div()
                .absolute()
                .bottom(px(PILL_EDGE))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .bg(palette.card)
                        .border_1()
                        .border_color(palette.slab_edge)
                        .rounded_full()
                        .shadow(palette.float_shadow())
                        .text_color(palette.card_ink)
                        .child(pill),
                )
        });
        v_flex()
            .size_full()
            .child(
                div()
                    .flex_none()
                    .px(px(PAD))
                    .pt(px(PAD))
                    .child(look::reading(self.own_head(cx), cx)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(page)
                    .children(pill),
            )
            .into_any_element()
    }

    /// The head over the window's own session.
    fn own_head(&self, cx: &App) -> AnyElement {
        let (name, state) = match &self.stage {
            Stage::Talking(live) => (self.name_of(live, cx), state_of(live)),
            _ => {
                let name = self.shown_session().map_or_else(
                    || t().session_new.to_owned(),
                    |kept| self.panel.read(cx).named(&kept.id, &kept.title),
                );
                (name, State::Resting)
            }
        };
        Self::side_head("own", name, state, true, None, cx)
    }

    /// What a session beside others is called, how it stands, and the key that puts it away.
    fn side_head(
        id: &str,
        name: String,
        state: State,
        own: bool,
        away: Option<Key>,
        cx: &App,
    ) -> AnyElement {
        let p = &Palette::of(cx);
        h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap(grown(HEAD_GAP))
            .children(state.sign(p))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if own { p.ink } else { p.quiet })
                    .child(words(SharedString::from(format!("side-name-{id}")), name)),
            )
            .children(
                state
                    .says()
                    .map(|says| div().flex_none().text_xs().text_color(p.quiet).child(says)),
            )
            .child(div().flex_1())
            .children(away)
            .into_any_element()
    }

    /// The session `id` in sight beside the window's own: what it says and does, and a line where its field comes.
    fn side_page(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let Some(at) = self.behind.iter().position(|one| one.live.kept.id == id) else {
            return self.side_awaited(id, cx);
        };
        let (live, state) = (&*self.behind[at].live, self.state_at(at));
        let id = id.to_owned();
        let name = self.name_of(live, cx);
        let away = {
            let id = id.clone();
            Key::icon_only(
                SharedString::from(format!("side-away-{id}")),
                IconName::Close,
                texts.split_away,
            )
            .small()
            .quiet()
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.put_away(&id, cx);
            }))
        };
        let head = Self::side_head(&id, name.clone(), state, false, Some(away), cx);
        let drawing = self.drawing_model(live, cx.entity().downgrade(), cx);
        let line = drawing.live_line(&live.talk);
        let waits = (state == State::Waiting).then(|| {
            let id = id.clone();
            Notice::new(
                SharedString::from(format!("side-waits-{id}")),
                NoticeTone::Info,
                texts.side_waits,
            )
            .action(
                texts.behind_look,
                cx.listener(move |view, _, _, cx| view.go_there(&id, cx)),
            )
        });
        let page = v_flex()
            .size_full()
            .p(px(PAD))
            .gap(px(GAP))
            .child(head)
            .child(div().flex_1().min_h_0().child(self.side_talk(live, cx)))
            .child(
                // As wide as the conversation over it, whose scrollbar stands beside it.
                h_flex()
                    .flex_none()
                    .w_full()
                    .justify_center()
                    .pr(grown(BAR_ROOM))
                    .child(
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .max_w(grown(READING_WIDTH))
                            .gap(px(GAP))
                            .children(line)
                            .children(waits)
                            .child(self.side_field(&id, &name, cx)),
                    ),
            );
        let (goes, takes) = (id.clone(), id.clone());
        let page = div()
            .id(SharedString::from(format!("side-page-{id}")))
            .debug_selector(move || format!("side-{id}"))
            .size_full()
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                // Words marked with the pointer are to be copied: the session stays where it is.
                let still = match event {
                    ClickEvent::Mouse(click) => {
                        let moved = click.up.position - click.down.position;
                        moved.x.abs() < px(STILL) && moved.y.abs() < px(STILL)
                    }
                    ClickEvent::Touch(_) => true,
                    ClickEvent::Keyboard(_) => false,
                };
                if still {
                    view.go_there(&goes, cx);
                }
            }))
            // A file let go over it is meant for it.
            .on_drop(cx.listener(move |view, paths: &ExternalPaths, _, cx| {
                view.go_there(&takes, cx);
                if view.own_id().as_ref() == Some(&takes) {
                    // After its own words are back in the field.
                    let given = Given::of(paths.paths());
                    view.in_window(cx, |view, window, cx| view.given(given, window, cx));
                }
            }))
            .child(page);
        look::reading(page, cx).into_any_element()
    }

    /// The place of the session `id` that stood here when the window closed and is on its way back.
    fn side_awaited(&self, id: &str, cx: &App) -> AnyElement {
        let name = self.panel.read(cx).named(id, t().session_new);
        let page = v_flex()
            .size_full()
            .p(px(PAD))
            .child(Self::side_head(id, name, State::Resting, false, None, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_color(Palette::of(cx).quiet)
                    .child(t().starting),
            );
        look::reading(page, cx).into_any_element()
    }

    /// The conversation of `live`, to read: nobody goes back in it or searches it from here.
    fn side_talk(&self, live: &Live, cx: &mut Context<Self>) -> AnyElement {
        let outline = Outline::of(&live.talk, self.thinking);
        let keys = outline.keys().collect();
        let id = live.kept.id.clone();
        let Some(place) = self.history.place_of(&id) else {
            return Empty.into_any_element();
        };
        let of = id.clone();
        let log = self.chat_log(
            format!("chat-{id}"),
            keys,
            // The window's own session is the one that speaks.
            None,
            place,
            move |shown, entry, view, cx| {
                let behind = shown.behind.iter().find(|one| one.live.kept.id == of)?;
                let drawing = shown.drawing_model(&behind.live, view, cx);
                Some(drawing.entry(&behind.live.talk, &outline, entry))
            },
            cx,
        );
        div().size_full().child(log).into_any_element()
    }

    /// The line where the field of the session `id`, called `name`, comes once it is the window's: with what was begun
    /// for it.
    fn side_field(&self, id: &str, name: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::of(cx);
        let draft = self.sides.drafts.get(id);
        let begun =
            draft.and_then(|draft| draft.words.lines().find(|line| !line.trim().is_empty()));
        let asks = fill(t().side_message, &[("name", &name)]);
        let (says, ink) = match begun {
            Some(begun) => (begun.to_owned(), p.ink),
            None => (asks.clone(), p.quiet),
        };
        // As a press anywhere on the page, but a key for a screen reader too.
        let goes = id.to_owned();
        div()
            .id(SharedString::from(format!("side-field-{id}")))
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.go_there(&goes, cx);
            }))
            .role(Role::Button)
            .aria_label(asks)
            .flex_none()
            .w_full()
            .px(grown(LINE_PAD_X))
            .py(grown(LINE_PAD_Y))
            .rounded(grown(LINE_CORNER))
            .bg(p.well)
            .cursor_text()
            .text_color(ink)
            .truncate()
            .when(begun.is_some(), |line| line.italic())
            .child(SharedString::from(says))
    }
}

/// Whether the owner wrote in `live`, now or before: it is kept on the disk.
fn holds_talk(live: &Live) -> bool {
    live.wrote || !live.kept.conversation.is_empty()
}

#[cfg(test)]
fn said(columns: &[Column]) -> String {
    let cell = |cell: &Cell| match cell {
        Cell::Own => "_".to_owned(),
        Cell::Other(id) => id.clone(),
    };
    let column = |column: &Column| column.cells.iter().map(cell).collect::<Vec<_>>().join(" ");
    columns.iter().map(column).collect::<Vec<_>>().join("|")
}

/// The slab of the column `name`: the width the owner gave it goes by this.
fn slab_of(name: u64) -> SharedString {
    SharedString::from(format!("side-column-{name}"))
}

/// How many of at least `least` px go into `room`: one at any rate, `most` at most.
fn fit(room: f32, least: f32, most: usize) -> usize {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fit = (room / least).max(0.).floor() as usize;
    fit.clamp(1, most)
}

/// How many columns stand beside each other in `room` px.
fn columns_in(room: f32, cx: &App) -> usize {
    let least = PAGE_MIN * look::reading_scale(cx).max(text_scale(cx)) + GAP;
    fit(room, least, MOST_COLUMNS)
}

/// The `cells` of the column `name` under one another, each as high as the others until the owner moves a seam.
fn stacked(name: u64, cells: Vec<AnyElement>) -> AnyElement {
    let many = cells.len();
    let mut cells = cells.into_iter().rev();
    let Some(last) = cells.next() else {
        return Empty.into_any_element();
    };
    cells.enumerate().fold(last, |under, (below, cell)| {
        #[expect(clippy::cast_precision_loss)]
        let share = 1. / (below + 2) as f32;
        let id = SharedString::from(format!("side-seam-{name}-{many}-{below}"));
        Split::new(id, t().split_seam, cell, under)
            .way(SplitWay::Down)
            .share(share)
            .into_any_element()
    })
}

#[cfg(test)]
mod tests {
    use super::{Begins, Cell, MOST_COLUMNS, MOST_ROWS, Sides, To, Where, said};

    /// Columns apart by `|`, those under one another by a blank, the window's own as `_`.
    fn sides(columns: &str) -> Sides {
        let cell = |cell: &str| match cell {
            "_" => Cell::Own,
            id => Cell::Other(id.to_owned()),
        };
        let mut grid = Sides::default();
        let columns = columns.split('|');
        let columns = columns.map(|column| column.split(' ').map(cell).collect());
        grid.columns = columns
            .collect::<Vec<Vec<Cell>>>()
            .into_iter()
            .map(|cells| grid.column(cells))
            .collect();
        grid.room = (MOST_COLUMNS, MOST_ROWS);
        grid
    }

    fn names(grid: &Sides) -> Vec<u64> {
        grid.columns.iter().map(|column| column.name).collect()
    }

    #[test]
    fn each_keeps_its_place_as_the_window_goes_from_one_to_another() {
        let mut grid = sides("a|_ b|c");
        let named = names(&grid);
        grid.trade("b", Some("own".into()));
        assert_eq!(grid.said(), "a|own _|c");
        grid.trade("a", Some("b".into()));
        assert_eq!(grid.said(), "_|own b|c");
        // The widths and seams the owner set go by the place, whoever stands there.
        assert_eq!(names(&grid), named);
        // Nothing is left behind where the window's own ended, not even its column.
        grid.trade("c", None);
        assert_eq!(grid.said(), "own b|_");
        grid.trade("own", None);
        assert_eq!(grid.said(), "_ b");
        grid.trade("never", None);
        assert_eq!(grid.said(), "_ b");
    }

    #[test]
    fn the_next_one_comes_beside_or_under_the_one_the_window_leaves() {
        let mut grid = sides("_|z");
        grid.part("a".into(), Where::Beside);
        assert_eq!(grid.said(), "a|_|z");
        grid.part("b".into(), Where::Under);
        assert_eq!(grid.said(), "a|b _|z");
        grid.remove("z");
        grid.remove("b");
        assert_eq!(grid.said(), "a|_");
        grid.swap((0, 0));
        assert_eq!(grid.said(), "_|a");
    }

    #[test]
    fn split_reads_what_begins_as_the_terminal_does() {
        let begins = |tree, role| Ok(Some(Begins { tree, role }));
        assert_eq!(Begins::of("here"), begins(None, None));
        assert_eq!(Begins::of("tree"), begins(Some(""), None));
        assert_eq!(Begins::of("tree feature"), begins(Some("feature"), None));
        let both = begins(Some("feature"), Some("reviewer"));
        assert_eq!(Begins::of("tree feature as reviewer"), both);
        assert_eq!(Begins::of("as reviewer tree feature"), both);
        assert_eq!(
            Begins::of("tree as reviewer"),
            begins(Some(""), Some("reviewer"))
        );
        assert_eq!(Begins::of("as reviewer"), begins(None, Some("reviewer")));
        // Anything else may be what a running session is called.
        for name in ["", "tree house repairs", "the parser", "here we go"] {
            assert_eq!(Begins::of(name), Ok(None), "{name}");
        }
        assert!(Begins::of("as").is_err() && Begins::of("resume").is_err());
    }

    #[test]
    fn an_arrow_goes_to_the_one_that_stands_there() {
        let grid = sides("a b c|d _|e");
        assert_eq!(grid.neighbour(To::Left), Some("b"));
        assert_eq!(grid.neighbour(To::Right), Some("e"));
        assert_eq!(grid.neighbour(To::Up), Some("d"));
        assert_eq!(grid.neighbour(To::Down), None);
        assert_eq!(sides("_|a").neighbour(To::Left), None);
    }

    #[test]
    fn where_there_is_no_room_for_all_the_ones_next_to_it_show() {
        let mut grid = sides("a b|_ c|d");
        assert_eq!(said(&grid.shown()), "a b|_ c|d");
        grid.room = (2, 2);
        assert_eq!(said(&grid.shown()), "_ c|d");
        grid.room = (2, 1);
        assert_eq!(said(&grid.shown()), "_|d");
        grid.room = (1, 1);
        assert_eq!(said(&grid.shown()), "_");
        let mut last = sides("a|b|c _");
        last.room = (2, 1);
        assert_eq!(said(&last.shown()), "b|_");
    }
}
