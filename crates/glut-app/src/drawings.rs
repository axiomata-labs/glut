//! Code blocks a plugin draws (glut-notes/plans/glut-mermaid.md): a Mermaid diagram stands in an answer as a picture,
//! in the surface's own colours. Whoever shows an answer asks [`Drawings`] each time what stands for a block; the first
//! time, one thread of its own has the plugin draw it (`glut::plugins::draw`) and another process make pixels of what
//! it hands back ([`painter`]), and tells the surface once it is there. What a picture is, how large and in which
//! colours, is the surface's ([`Surface`]).

mod bounds;
pub mod painter;
mod svg;

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher as _, Hash, RandomState};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use glut::plugins::{Drawer, Look};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub use self::bounds::Bounded;
pub use self::painter::{Pixels, Room};
/// The drawing `svg` painted in this very process: for a picture of a page and for tests, whose drawings are their own.
#[cfg(any(test, feature = "testing"))]
pub use self::svg::pixels;
use crate::plugins::Plugins;
use crate::text;

/// The most bytes of pictures kept and the most blocks remembered, and how long one stays past them after it was last
/// looked at.
const MOST_KEPT: usize = 200 * 1024 * 1024;
const MOST_BLOCKS: usize = 1000;
const LOOKED_AT: Duration = Duration::from_secs(10);
/// The most bytes of pictures that are all looked at: one more is not kept, however many blocks an answer has.
const MOST_AT_ONCE: usize = 3 * MOST_KEPT;
/// How long a plugin's drawing may be painted: an ordinary one takes a hundredth of a second.
const PAINTED_WITHIN: Duration = Duration::from_secs(4);
/// The most of a reason that is said, in columns.
const REASON: usize = 160;
/// The most drawings the thread keeps as the plugin made them, for a picture in another size.
const MOST_SVGS: usize = 24;

/// How strongly a drawing's line shows, of the ink on its ground, and a part that stands out from its box.
const LINE: f32 = 0.45;
const RAISED: f32 = 0.08;
/// How strongly the accent's pale ground shows.
const SOFT: f32 = 0.16;
/// The colours for what is told apart by colour alone.
pub const SERIES: usize = 6;

/// The colours a drawing wears, each as `0xrrggbb` and as it looks on its ground: a plugin knows no see-through ones.
/// In others it is another drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Dress {
    /// Whether it stands on a dark ground.
    pub dark: bool,
    /// The ground it stands on, and the ground of a box.
    pub paper: u32,
    pub surface: u32,
    /// Words, and words that matter less.
    pub ink: u32,
    pub quiet: u32,
    /// The one colour that calls.
    pub accent: u32,
    pub series: [u32; SERIES],
}

impl Dress {
    /// What the plugin is told of the look: for a drawing beside words of `text_size`, in a column `width` wide, both
    /// in points.
    fn look(&self, width: u32, text_size: f32) -> Look {
        let word = |colour: u32| format!("#{colour:06x}");
        Look {
            dark: self.dark,
            paper: word(self.paper),
            surface: word(self.surface),
            raised: word(mixed(self.surface, self.ink, RAISED)),
            ink: word(self.ink),
            quiet: word(self.quiet),
            line: word(mixed(self.paper, self.ink, LINE)),
            accent: word(self.accent),
            soft: word(mixed(self.paper, self.accent, SOFT)),
            series: self.series.map(word).into(),
            width,
            text_size,
        }
    }
}

/// The colour `over` on `ground`, as strongly as `share` says, all as `0xrrggbb`.
fn mixed(ground: u32, over: u32, share: f32) -> u32 {
    let parts = |colour: u32| colour.to_be_bytes().map(f32::from);
    let (ground, over) = (parts(ground), parts(over));
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let part = |at: usize| (ground[at] + (over[at] - ground[at]) * share).round() as u8;
    u32::from_be_bytes(std::array::from_fn(part))
}

/// Where drawings stand: how large one is there, and what is kept of it.
pub trait Surface: Sized + 'static {
    /// The column drawings stand in and the words round them, in points.
    const WIDTH: u32;
    const WORDS: f32;
    /// How large one is wanted: the same drawing, painted anew.
    type Wanted: Copy + Eq + Hash + Send;
    /// What is kept of a painted one.
    type Picture: Clone + Send;

    /// The room the painter has.
    fn room(wanted: &Self::Wanted) -> Room;
    /// The picture made of what was painted, on the thread that draws.
    ///
    /// # Errors
    ///
    /// In a few words why there is none.
    fn picture(
        pixels: Pixels,
        dress: &Dress,
        wanted: &Self::Wanted,
    ) -> Result<Self::Picture, String>;
    /// How much memory `picture` holds.
    fn bytes(picture: &Self::Picture) -> usize;
    /// Whether `picture` still stands somewhere, though nobody asks for it again: a surface that asks each time it
    /// shows one needs no other answer.
    fn stands(_picture: &Self::Picture) -> bool {
        false
    }
}

/// What stands for a code block that is drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage<P> {
    /// It is being drawn.
    Waits,
    Drawn(P),
    /// Why it is not: its source stands there.
    Not(Arc<str>),
}

/// The drawings of a whole surface, and who draws them.
pub struct Drawings<S: Surface> {
    drawers: Vec<Drawer>,
    /// Counts the changes of the plugins: what was asked for before the last one is no answer now.
    era: u64,
    kept: HashMap<u64, Kept<S>>,
    /// The most bytes of pictures at once.
    room: usize,
    hasher: RandomState,
    /// To the thread that draws; none where it did not start.
    asks: Option<Sender<Ask<S>>>,
}

struct Kept<S: Surface> {
    stage: Stage<S::Picture>,
    looked: Instant,
    /// It was drawn, and there was no room for it ([`Drawings::room`]): it is drawn anew once it is looked at again.
    without_room: bool,
}

/// What the thread that draws is asked for.
enum Ask<S: Surface> {
    /// The owner's plugins may have changed: who draws what is asked anew.
    Plugins,
    Draw(Block<S>),
}

/// A code block to draw.
struct Block<S: Surface> {
    era: u64,
    /// Its own among all pictures.
    id: u64,
    /// The same for every size of it.
    drawing: u64,
    drawer: Drawer,
    source: String,
    dress: Dress,
    wanted: S::Wanted,
}

/// What the thread that draws tells the surface, for [`Drawings::told`].
pub struct News<S: Surface>(Told<S>);

impl<S: Surface> News<S> {
    /// Whether other languages are drawn now, or by others: any block may stand otherwise.
    pub fn is_who_draws(&self) -> bool {
        matches!(self.0, Told::Drawers(_))
    }
}

enum Told<S: Surface> {
    /// The plugins are others now, and draw these.
    Drawers(Vec<Drawer>),
    /// What came of the block of that era and id.
    Drawn(u64, u64, Result<S::Picture, String>),
}

impl<S: Surface> Drawings<S> {
    /// The drawings of a surface by the owner's plugins, and where it hears of them. Who draws what is asked on another
    /// thread, and nothing is started for an owner without plugins.
    pub fn of_the_owner() -> (Self, UnboundedReceiver<News<S>>) {
        let mut painter = painter::Painter::new(this_program, PAINTED_WITHIN);
        let paints = move |svg: &str, room| painter.paint(svg, room);
        Self::begun(glut::plugins::owners, paints)
    }

    /// The same by what `plugins` opens, painted by `paints`.
    pub fn begun(
        plugins: impl Fn() -> Option<Arc<Plugins>> + Send + 'static,
        paints: impl FnMut(&str, Room) -> Result<Pixels, String> + Send + 'static,
    ) -> (Self, UnboundedReceiver<News<S>>) {
        let (asks, asked) = channel();
        let (tells, news) = unbounded_channel();
        let thread = std::thread::Builder::new().name("glut-diagrams".into());
        let started = thread.spawn(move || Hand::new(plugins, paints, tells).work(&asked));
        let drawings = Self {
            drawers: Vec::new(),
            era: 0,
            kept: HashMap::new(),
            room: MOST_AT_ONCE,
            hasher: RandomState::new(),
            // Without the thread every block stands as its source.
            asks: started.is_ok().then_some(asks),
        };
        drawings.plugins_changed();
        (drawings, news)
    }

    /// The owner did something to a plugin, or another Glut may have.
    pub fn plugins_changed(&self) {
        self.ask(Ask::Plugins);
    }

    /// Whether anybody draws anything.
    pub fn any(&self) -> bool {
        !self.drawers.is_empty()
    }

    /// Whether somebody draws code blocks in `language`.
    pub fn draws(&self, language: &str) -> bool {
        self.drawer(language).is_some()
    }

    fn drawer(&self, language: &str) -> Option<&Drawer> {
        let mut drawers = self.drawers.iter();
        drawers.find(|drawer| drawer.language.eq_ignore_ascii_case(language))
    }

    /// What stands for the code block `source` in `language`, to be drawn in `dress`: `None` where nobody draws that
    /// language. The first who asks has it drawn.
    pub fn stage(
        &mut self,
        language: &str,
        source: &str,
        dress: Dress,
        wanted: S::Wanted,
    ) -> Option<Stage<S::Picture>> {
        let drawer = self.drawer(language)?.clone();
        let id = self
            .hasher
            .hash_one((&drawer.language, source, dress, wanted));
        if let Some(kept) = self.kept.get_mut(&id) {
            let looked = std::mem::replace(&mut kept.looked, Instant::now());
            if !kept.without_room || looked.elapsed() <= LOOKED_AT {
                return Some(kept.stage.clone());
            }
        }
        self.ask(Ask::Draw(Block {
            era: self.era,
            id,
            drawing: self.hasher.hash_one((&drawer.language, source, dress)),
            drawer,
            source: source.to_owned(),
            dress,
            wanted,
        }));
        self.keep(id, Stage::Waits);
        Some(Stage::Waits)
    }

    /// Takes in what the thread told; the pictures that stand nowhere any more.
    pub fn told(&mut self, news: News<S>) -> Vec<S::Picture> {
        let gone = match news.0 {
            Told::Drawers(drawers) => {
                self.drawers = drawers;
                self.era += 1;
                // Another plugin, or another version of one, draws otherwise, and what one could not draw it may.
                std::mem::take(&mut self.kept).into_values().collect()
            }
            Told::Drawn(era, ..) if era != self.era => return Vec::new(),
            Told::Drawn(_, id, drawn) => {
                let stage = drawn.map_or_else(|why| Stage::Not(why.into()), Stage::Drawn);
                let before = self.keep(id, stage);
                let mut gone = self.tidy();
                gone.extend(before);
                gone.extend(self.leave_out(id));
                gone
            }
        };
        let pictures = gone.into_iter().filter_map(|kept| match kept.stage {
            Stage::Drawn(picture) => Some(picture),
            Stage::Waits | Stage::Not(_) => None,
        });
        pictures.collect()
    }

    fn ask(&self, ask: Ask<S>) {
        if let Some(asks) = &self.asks {
            // It ends with the program alone.
            asks.send(ask).ok();
        }
    }

    /// Keeps `stage` for the block `id` and hands back what stood for it.
    fn keep(&mut self, id: u64, stage: Stage<S::Picture>) -> Option<Kept<S>> {
        let looked = Instant::now();
        let without_room = false;
        self.kept.insert(
            id,
            Kept {
                stage,
                looked,
                without_room,
            },
        )
    }

    fn bytes(&self) -> usize {
        self.kept.values().map(Kept::bytes).sum()
    }

    /// Takes the picture of the block `id` out again where all there are together are too many.
    fn leave_out(&mut self, id: u64) -> Option<Kept<S>> {
        if self.bytes() <= self.room {
            return None;
        }
        let left_out = self.keep(
            id,
            Stage::Not("too many drawings stand here at once".into()),
        );
        if let Some(kept) = self.kept.get_mut(&id) {
            kept.without_room = true;
        }
        left_out
    }

    /// Takes out what nobody looked at for longest, until the rest is within bounds.
    fn tidy(&mut self) -> Vec<Kept<S>> {
        let mut held = self.bytes();
        let mut idle: Vec<(Instant, u64, usize)> = self
            .kept
            .iter()
            .filter(|(_, kept)| kept.looked.elapsed() > LOOKED_AT && !kept.stands())
            .map(|(id, kept)| (kept.looked, *id, kept.bytes()))
            .collect();
        idle.sort_unstable();
        let mut gone = Vec::new();
        for (_, id, bytes) in idle {
            if held <= MOST_KEPT && self.kept.len() <= MOST_BLOCKS {
                break;
            }
            held -= bytes;
            gone.extend(self.kept.remove(&id));
        }
        gone
    }
}

impl<S: Surface> Kept<S> {
    fn stands(&self) -> bool {
        matches!(&self.stage, Stage::Drawn(picture) if S::stands(picture))
    }

    fn bytes(&self) -> usize {
        match &self.stage {
            Stage::Drawn(picture) => S::bytes(picture),
            Stage::Waits | Stage::Not(_) => 0,
        }
    }
}

/// The one who draws, on a thread of its own: one block after the other, the one asked for last first, since that is
/// where the owner is now.
struct Hand<F, P, S: Surface> {
    opens: F,
    paints: P,
    plugins: Option<Arc<Plugins>>,
    tells: UnboundedSender<News<S>>,
    /// The latest drawings as the plugins made them.
    svgs: VecDeque<(u64, Arc<str>)>,
}

impl<F, P, S> Hand<F, P, S>
where
    F: Fn() -> Option<Arc<Plugins>>,
    P: FnMut(&str, Room) -> Result<Pixels, String>,
    S: Surface,
{
    fn new(opens: F, paints: P, tells: UnboundedSender<News<S>>) -> Self {
        Self {
            opens,
            paints,
            plugins: None,
            tells,
            svgs: VecDeque::new(),
        }
    }

    /// Draws until the surface is gone.
    fn work(mut self, asked: &Receiver<Ask<S>>) {
        let mut blocks = Vec::new();
        loop {
            let next = if blocks.is_empty() {
                asked.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                asked.try_recv()
            };
            let news = match next {
                Ok(Ask::Draw(block)) => {
                    blocks.push(block);
                    continue;
                }
                Ok(Ask::Plugins) => {
                    let Some(drawers) = self.other_drawers() else {
                        continue;
                    };
                    // They were asked for by the drawers before: the surface asks again.
                    blocks.clear();
                    Told::Drawers(drawers)
                }
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => match blocks.pop() {
                    Some(block) => {
                        // The words may be the plugin's, or out of its drawing.
                        let drawn = self.drawn(&block).map_err(|why| in_one_line(&why));
                        Told::Drawn(block.era, block.id, drawn)
                    }
                    None => continue,
                },
            };
            if self.tells.send(News(news)).is_err() {
                return;
            }
        }
    }

    /// Who draws what now; `None` where the plugins are those of before, since each is asked for it.
    fn other_drawers(&mut self) -> Option<Vec<Drawer>> {
        let plugins = (self.opens)();
        let same = match (&plugins, &self.plugins) {
            (Some(now), Some(had)) => Arc::ptr_eq(now, had),
            (None, None) => true,
            _ => false,
        };
        if same {
            return None;
        }
        self.plugins = plugins;
        self.svgs.clear();
        let Some(plugins) = &self.plugins else {
            return Some(Vec::new());
        };
        let (drawers, left_out) = glut::plugins::drawers(plugins);
        for line in left_out {
            glut::plugins::note(&format!("left out: {line}"));
        }
        Some(drawers)
    }

    fn drawn(&mut self, block: &Block<S>) -> Result<S::Picture, String> {
        let svg = self.svg(block)?;
        let pixels = (self.paints)(&svg, S::room(&block.wanted))?;
        S::picture(pixels, &block.dress, &block.wanted)
    }

    /// The drawing as its plugin makes it, once for every size of it.
    fn svg(&mut self, block: &Block<S>) -> Result<Arc<str>, String> {
        if let Some((_, svg)) = self.svgs.iter().find(|(id, _)| *id == block.drawing) {
            return Ok(Arc::clone(svg));
        }
        let plugins = self.plugins.as_ref().ok_or("no plugin draws it")?;
        let look = block.dress.look(S::WIDTH, S::WORDS);
        let svg: Arc<str> =
            glut::plugins::draw(plugins, &block.drawer, &block.source, &look)?.into();
        self.svgs.push_back((block.drawing, Arc::clone(&svg)));
        if self.svgs.len() > MOST_SVGS {
            self.svgs.pop_front();
        }
        Ok(svg)
    }
}

/// This program, to be started as the painter: outside every sandbox and by itself, so only from where no command could
/// have put another one in its place.
fn this_program() -> Result<PathBuf, String> {
    // Another one, Glut shown in it, would be started once more as itself.
    if !has_a_painter() {
        return Err("this program paints nothing".into());
    }
    let program = std::env::current_exe().map_err(|err| err.to_string())?;
    if glut::programs::is_out_of_reach(&program) {
        Ok(program)
    } else {
        Err("this Glut lies where commands write: started from there it paints nothing".into())
    }
}

/// `why` as it stands under a block.
fn in_one_line(why: &str) -> String {
    let words: Vec<&str> = why.split_whitespace().collect();
    text::cut(&text::clean(&words.join(" ")), REASON)
}

/// Whether this program is a painter when it is started as one: it called [`serve_painter`].
static PAINTS: AtomicBool = AtomicBool::new(false);

/// Whether this program can paint what a plugin draws: one that shows Glut in itself may be no painter.
pub fn has_a_painter() -> bool {
    PAINTS.load(Ordering::Relaxed)
}

/// Paints for another Glut where this process was started for that, and says with what it ends ([`painter`]). A program
/// with drawings calls it right after `glut::sandbox::serve_helper`, and takes [`Bounded`] for its allocator.
pub fn serve_painter() -> Option<i32> {
    PAINTS.store(true, Ordering::Relaxed);
    painter::serve(svg::ready, svg::pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A surface of the tests': its pictures are the pixels as they were painted.
    struct Page;

    impl Surface for Page {
        const WIDTH: u32 = 640;
        const WORDS: f32 = 14.;
        type Wanted = u16;
        type Picture = Arc<Pixels>;

        fn room(widest: &u16) -> Room {
            Room {
                scale: 1.,
                widest: f32::from(*widest),
                highest: 1000.,
            }
        }

        fn picture(pixels: Pixels, _: &Dress, _: &u16) -> Result<Arc<Pixels>, String> {
            Ok(Arc::new(pixels))
        }

        fn bytes(picture: &Arc<Pixels>) -> usize {
            picture.rgba.len()
        }
    }

    const DARK: Dress = Dress {
        dark: true,
        paper: 0x10_20_30,
        surface: 0x20_20_20,
        ink: 0xf0_f0_f0,
        quiet: 0xa0_a0_a0,
        accent: 0xe8_74_3b,
        series: [0x11_11_11; SERIES],
    };

    /// Drawings by the plugin of the tests, once it is known who draws what.
    struct Drawn {
        drawings: Drawings<Page>,
        news: UnboundedReceiver<News<Page>>,
        plugins: Arc<Plugins>,
    }

    impl Drawn {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glut-drawn-{tag}-{}", std::process::id()));
            glut::own::goes_with_the_test(&dir);
            let plugins = crate::plugins::open(dir.join("plugins")).expect("the plugins");
            let release = crate::plugins::testing::drawer(&dir);
            let offer = plugins.fetch(&release.display().to_string());
            plugins
                .install(offer.expect("an offer"))
                .expect("installed");
            let theirs = Arc::clone(&plugins);
            let (drawings, news) = Drawings::begun(move || Some(Arc::clone(&theirs)), pixels);
            let mut drawn = Self {
                drawings,
                news,
                plugins,
            };
            assert!(!drawn.drawings.any());
            drawn.hear();
            assert!(drawn.drawings.any());
            drawn
        }

        /// Takes in the next news.
        fn hear(&mut self) {
            let news = self.news.blocking_recv().expect("the thread draws");
            self.drawings.told(news);
        }

        fn stage(&mut self, source: &str) -> Stage<Arc<Pixels>> {
            let stage = self.drawings.stage("Boxes", source, DARK, 100);
            stage.expect("somebody draws it")
        }

        /// What stands for `source` once it no longer waits.
        fn ended(&mut self, source: &str) -> Stage<Arc<Pixels>> {
            while matches!(self.stage(source), Stage::Waits) {
                self.hear();
            }
            self.stage(source)
        }
    }

    #[test]
    fn what_lies_between_two_colours_is_mixed() {
        let look = DARK.look(720, 14.);
        assert_eq!(look.paper, "#102030");
        // 45 of 100 from the paper to the ink, 8 from a box to the ink, 16 from the paper to the accent.
        assert_eq!(look.line, "#757e86");
        assert_eq!(look.raised, "#313131");
        assert_eq!(look.soft, "#332d32");
        assert_eq!(look.series, vec!["#111111"; SERIES]);
    }

    #[test]
    fn a_block_is_drawn_once_for_each_colour_and_size() {
        let mut drawn = Drawn::new("once");
        let nobody = drawn.drawings.stage("rust", "fn main() {}", DARK, 100);
        assert!(nobody.is_none(), "nobody draws Rust");
        assert!(matches!(drawn.stage("a box"), Stage::Waits));
        let Stage::Drawn(first) = drawn.ended("a box") else {
            panic!("it is drawn");
        };
        assert_eq!((first.width, first.height), (40, 20));
        assert_eq!(first.rgba[..4], [0x10, 0x20, 0x30, 0xff]);
        let Stage::Drawn(again) = drawn.stage("a box") else {
            panic!("it is drawn");
        };
        assert!(Arc::ptr_eq(&first, &again), "not drawn anew");
        let light = Dress {
            dark: false,
            paper: 0xff_ff_ff,
            ..DARK
        };
        for (dress, widest) in [(light, 100), (DARK, 20)] {
            let other = drawn.drawings.stage("boxes", "a box", dress, widest);
            assert!(matches!(other, Some(Stage::Waits)), "another picture");
        }
    }

    #[test]
    fn after_a_plugin_changed_a_block_is_drawn_anew_and_a_late_answer_is_none() {
        let mut drawn = Drawn::new("era");
        assert!(matches!(drawn.ended("a box"), Stage::Drawn(_)));
        let id = *drawn.drawings.kept.keys().next().expect("the block");
        let (era, drawers) = (drawn.drawings.era, drawn.drawings.drawers.clone());
        // Another version of it draws the same language: what the old one drew is gone.
        let gone = drawn.drawings.told(News(Told::Drawers(drawers)));
        assert_eq!(gone.len(), 1);
        assert!(matches!(drawn.stage("a box"), Stage::Waits));
        let late = Told::Drawn(era, id, Err("the plugin draws nothing now".into()));
        assert!(drawn.drawings.told(News(late)).is_empty());
        assert!(matches!(drawn.stage("a box"), Stage::Waits));
        assert!(matches!(drawn.ended("a box"), Stage::Drawn(_)));
    }

    #[test]
    fn a_picture_too_many_is_none_until_it_is_looked_at_again() {
        let mut drawn = Drawn::new("room");
        assert!(matches!(drawn.ended("a box"), Stage::Drawn(_)));
        let held = drawn.drawings.bytes();
        drawn.drawings.room = held;
        assert!(matches!(drawn.ended("another box"), Stage::Not(_)));
        assert!(matches!(drawn.stage("a box"), Stage::Drawn(_)), "it stays");
        assert_eq!(drawn.drawings.bytes(), held);
        drawn.drawings.room = 2 * held;
        assert!(matches!(drawn.stage("another box"), Stage::Not(_)));
        for kept in drawn.drawings.kept.values_mut() {
            kept.looked -= 2 * LOOKED_AT;
        }
        assert!(matches!(drawn.ended("another box"), Stage::Drawn(_)));
    }

    #[test]
    fn a_block_that_cannot_be_drawn_says_why_and_a_plugin_that_is_gone_draws_none() {
        let mut drawn = Drawn::new("not");
        assert_eq!(drawn.ended("fail"), Stage::Not("no box in line 1".into()));
        drawn.plugins.set_enabled("drawer", false).unwrap();
        assert_eq!(
            drawn.ended("a later box"),
            Stage::Not("the plugin drawer draws nothing now".into())
        );
        drawn.drawings.told(News(Told::Drawers(Vec::new())));
        assert!(drawn.drawings.stage("boxes", "a box", DARK, 100).is_none());
    }
}
