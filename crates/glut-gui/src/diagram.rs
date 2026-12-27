//! Code blocks a plugin draws (glut-notes/plans/glut-mermaid.md): a Mermaid diagram stands in an answer as a picture,
//! in the window's own colours. Whoever shows an answer asks [`Diagrams`] at every frame what stands for a block; the
//! first time, one thread of its own has the plugin draw it (`glut::plugins::draw`) and another process make pixels of
//! what it hands back ([`painter`]), and the windows are drawn anew once it is there.

mod bounds;
mod painter;
mod svg;

pub use bounds::Bounded;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher as _, RandomState};
use std::io::Cursor;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use glut::plugins::{Drawer, Look};
use glut_app::plugins::Plugins;
use glut_app::text;
use gpui_kit::*;
use image::{Frame, RgbaImage};
use schimmer::parts::CodePicture;
use schimmer::shell::Palette;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use self::painter::{Painter, Pixels, Room};
use crate::steps::READING_WIDTH;
use crate::texts::{fill, t};

/// The pixels a point has on the screens of today: a picture is as sharp as the words beside it.
const SHARP: f32 = 2.;
/// The highest a drawing stands in an answer, in points; a higher one is made smaller, its large picture is a click
/// away.
const HIGHEST: f32 = 900.;
/// The paper left round a drawing that stands large, in points: it lies on the window's dark room there.
const PAPER: u32 = 24;
/// The size of the words around it, in points at 100 %.
const WORDS: f32 = 14.;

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
const SERIES: usize = 6;

/// The colours a drawing wears, each as `0xrrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Dress {
    dark: bool,
    paper: u32,
    surface: u32,
    raised: u32,
    ink: u32,
    quiet: u32,
    line: u32,
    accent: u32,
    soft: u32,
    series: [u32; SERIES],
}

impl Dress {
    /// The colours an answer stands in now. A plugin knows no see-through ones: each is what it looks like on its
    /// ground.
    pub fn of(palette: &Palette) -> Self {
        let paper = palette.slab.alpha(1.);
        let surface = paper.blend(palette.card);
        let on = |ground: Hsla, colour: Hsla| solid(ground.blend(colour));
        Self {
            dark: palette.dark,
            paper: solid(paper),
            surface: solid(surface),
            raised: on(surface, palette.ink.opacity(RAISED)),
            ink: on(paper, palette.ink),
            quiet: on(paper, palette.quiet),
            line: on(paper, palette.ink.opacity(LINE)),
            accent: on(paper, palette.accent),
            soft: on(paper, palette.accent.opacity(SOFT)),
            series: std::array::from_fn(|at| on(paper, palette.series(at))),
        }
    }

    fn look(&self) -> Look {
        let word = |colour: u32| format!("#{colour:06x}");
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Look {
            dark: self.dark,
            paper: word(self.paper),
            surface: word(self.surface),
            raised: word(self.raised),
            ink: word(self.ink),
            quiet: word(self.quiet),
            line: word(self.line),
            accent: word(self.accent),
            soft: word(self.soft),
            series: self.series.map(word).into(),
            width: READING_WIDTH as u32,
            text_size: WORDS,
        }
    }
}

/// `colour` as `0xrrggbb`, whatever shows through it.
fn solid(colour: Hsla) -> u32 {
    let colour = colour.to_rgb();
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let part = |part: f32| (part.clamp(0., 1.) * 255.).round() as u32;
    part(colour.r) << 16 | part(colour.g) << 8 | part(colour.b)
}

/// How large a drawing is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wanted {
    /// As it stands in an answer.
    Beside,
    /// Over the whole window, to go into it.
    Large,
}

/// What stands for a code block that is drawn.
#[derive(Clone)]
pub enum Stage {
    /// It is being drawn.
    Waits,
    Drawn(Drawn),
    /// Why it is not: its source stands there.
    Not(SharedString),
}

/// A drawing as a picture.
#[derive(Clone)]
pub struct Drawn {
    pub image: Arc<RenderImage>,
    /// How large it stands at 100 %, in points.
    pub size: Size<f32>,
}

/// What stands in an answer for the code block `source` in `language`: `None` where nobody draws that language.
pub fn in_answer(language: &str, source: &str, cx: &mut App) -> Option<CodePicture> {
    let dress = Dress::of(&Palette::of(cx));
    let stage = Diagrams::of(cx)?.stage(language, source, dress, Wanted::Beside)?;
    Some(match stage {
        Stage::Waits => CodePicture::Drawing,
        Stage::Drawn(Drawn { image, size }) => {
            let name = fill(t().drawing, &[("language", &text::clean(language))]);
            CodePicture::drawn(image, size.width, size.height, name)
        }
        Stage::Not(why) => CodePicture::Failed(why),
    })
}

/// The drawings of every window, and who draws them.
#[derive(Clone)]
pub struct Diagrams(Rc<RefCell<Book>>);

impl Global for Diagrams {}

struct Book {
    drawers: Vec<Drawer>,
    /// Counts the changes of the plugins: what was asked for before the last one is no answer now.
    era: u64,
    kept: HashMap<u64, Kept>,
    /// The most bytes of pictures at once.
    room: usize,
    hasher: RandomState,
    /// To the thread that draws; none where it did not start.
    asks: Option<Sender<Ask>>,
}

struct Kept {
    stage: Stage,
    looked: Instant,
    /// It was drawn, and there was no room for it ([`Book::room`]): it is drawn anew once it is looked at again.
    without_room: bool,
}

/// What the thread that draws is asked for.
enum Ask {
    /// The owner's plugins may have changed: who draws what is asked anew.
    Plugins,
    Draw(Block),
}

/// A code block to draw.
struct Block {
    era: u64,
    /// Its own among all pictures.
    id: u64,
    /// The same for every size of it.
    drawing: u64,
    drawer: Drawer,
    source: String,
    dress: Dress,
    wanted: Wanted,
}

/// What the thread that draws tells the windows.
enum News {
    /// The plugins are others now, and draw these.
    Drawers(Vec<Drawer>),
    /// What came of the block of that era and id.
    Drawn(u64, u64, Result<Drawn, String>),
}

impl Diagrams {
    /// Begins to draw for every window of the app: who draws what is asked on another thread, and nothing is started
    /// for an owner without plugins.
    pub fn start(cx: &mut App) {
        let mut painter = Painter::new(this_program, PAINTED_WITHIN);
        let paints = move |svg: &str, room| painter.paint(svg, room);
        Self::start_with(glut::plugins::owners, paints, cx);
    }

    fn start_with(
        plugins: impl Fn() -> Option<Arc<Plugins>> + Send + 'static,
        paints: impl FnMut(&str, Room) -> Result<Pixels, String> + Send + 'static,
        cx: &mut App,
    ) {
        let (diagrams, mut news) = Self::begun(plugins, paints);
        cx.set_global(diagrams.clone());
        cx.spawn(async move |cx| {
            while let Some(news) = news.recv().await {
                cx.update(|cx| diagrams.told(news, cx));
            }
        })
        .detach();
    }

    /// The drawings and what the thread that draws tells of them; it was asked for the plugins.
    fn begun(
        plugins: impl Fn() -> Option<Arc<Plugins>> + Send + 'static,
        paints: impl FnMut(&str, Room) -> Result<Pixels, String> + Send + 'static,
    ) -> (Self, UnboundedReceiver<News>) {
        let (asks, asked) = channel();
        let (tells, news) = unbounded_channel();
        let thread = std::thread::Builder::new().name("glut-diagrams".into());
        let started = thread.spawn(move || Hand::new(plugins, paints, tells).work(&asked));
        let diagrams = Self(Rc::new(RefCell::new(Book {
            drawers: Vec::new(),
            era: 0,
            kept: HashMap::new(),
            room: MOST_AT_ONCE,
            hasher: RandomState::new(),
            // Without the thread every block stands as its source.
            asks: started.is_ok().then_some(asks),
        })));
        diagrams.plugins_changed();
        (diagrams, news)
    }

    /// For a picture of a page: `plugins` draw `source` in `language`, in the window's colours now, before the first
    /// frame. A picture is taken by a clock of its own, which waits for no other thread, and by a program out of a
    /// build folder, which starts no painter: it paints here.
    #[cfg(feature = "shots")]
    pub fn pose(plugins: Arc<Plugins>, language: &str, source: &str, cx: &mut App) {
        let (diagrams, mut news) = Self::begun(move || Some(Arc::clone(&plugins)), svg::pixels);
        let dress = Dress::of(&Palette::of(cx));
        for wanted in [Wanted::Beside, Wanted::Large] {
            let mut stage = diagrams.stage(language, source, dress, wanted);
            // The first news is who draws what; then nobody does, or there is a picture to wait for.
            while !matches!(stage, Some(Stage::Drawn(_) | Stage::Not(_))) {
                let Some(news) = news.blocking_recv() else {
                    return;
                };
                diagrams.told(news, cx);
                stage = diagrams.stage(language, source, dress, wanted);
                if stage.is_none() {
                    return;
                }
            }
        }
        cx.set_global(diagrams);
    }

    /// The app's drawings; none before [`Self::start`].
    pub fn of(cx: &App) -> Option<Self> {
        cx.try_global::<Self>().cloned()
    }

    /// The owner did something to a plugin, or another Glut may have.
    pub fn plugins_changed(&self) {
        self.0.borrow().ask(Ask::Plugins);
    }

    /// What stands for the code block `source` in `language`, to be drawn in `dress`: `None` where nobody draws that
    /// language. The first who asks has it drawn.
    pub fn stage(
        &self,
        language: &str,
        source: &str,
        dress: Dress,
        wanted: Wanted,
    ) -> Option<Stage> {
        let mut book = self.0.borrow_mut();
        let drawer = book.drawers.iter();
        let drawer = drawer
            .clone()
            .find(|drawer| drawer.language.eq_ignore_ascii_case(language))?
            .clone();
        let id = book
            .hasher
            .hash_one((&drawer.language, source, dress, wanted));
        if let Some(kept) = book.kept.get_mut(&id) {
            let looked = std::mem::replace(&mut kept.looked, Instant::now());
            if !kept.without_room || looked.elapsed() <= LOOKED_AT {
                return Some(kept.stage.clone());
            }
        }
        let block = Block {
            era: book.era,
            id,
            drawing: book.hasher.hash_one((&drawer.language, source, dress)),
            drawer,
            source: source.to_owned(),
            dress,
            wanted,
        };
        book.ask(Ask::Draw(block));
        book.keep(id, Stage::Waits);
        Some(Stage::Waits)
    }

    /// The picture of that code block to go into, on paper of its own: the one that stands in the answer while the
    /// large one is being drawn, or where there is none.
    pub fn large(&self, language: &str, source: &str, dress: Dress) -> Option<Arc<RenderImage>> {
        [Wanted::Large, Wanted::Beside]
            .into_iter()
            .find_map(
                |wanted| match self.stage(language, source, dress, wanted)? {
                    Stage::Drawn(drawn) => Some(drawn.image),
                    Stage::Waits | Stage::Not(_) => None,
                },
            )
    }

    fn told(&self, news: News, cx: &mut App) {
        let mut book = self.0.borrow_mut();
        let gone = match news {
            News::Drawers(drawers) => {
                book.drawers = drawers;
                book.era += 1;
                // Another plugin, or another version of one, draws otherwise, and what one could not draw it may.
                std::mem::take(&mut book.kept).into_values().collect()
            }
            News::Drawn(era, ..) if era != book.era => return,
            News::Drawn(_, id, drawn) => {
                let stage = drawn.map_or_else(|why| Stage::Not(why.into()), Stage::Drawn);
                let before = book.keep(id, stage);
                let mut gone = book.tidy();
                gone.extend(before);
                gone.extend(book.leave_out(id));
                gone
            }
        };
        drop(book);
        for kept in gone {
            if let Stage::Drawn(drawn) = kept.stage {
                cx.drop_image(drawn.image, None);
            }
        }
        cx.refresh_windows();
    }
}

impl Book {
    fn ask(&self, ask: Ask) {
        if let Some(asks) = &self.asks {
            // It ends with the app alone.
            asks.send(ask).ok();
        }
    }

    /// Keeps `stage` for the block `id` and hands back what stood for it.
    fn keep(&mut self, id: u64, stage: Stage) -> Option<Kept> {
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
    fn leave_out(&mut self, id: u64) -> Option<Kept> {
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
    fn tidy(&mut self) -> Vec<Kept> {
        let mut held = self.bytes();
        let mut idle: Vec<(Instant, u64, usize)> = self
            .kept
            .iter()
            .filter(|(_, kept)| kept.looked.elapsed() > LOOKED_AT)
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

impl Kept {
    fn bytes(&self) -> usize {
        match &self.stage {
            Stage::Drawn(drawn) => drawn.image.as_bytes(0).map_or(0, <[u8]>::len),
            Stage::Waits | Stage::Not(_) => 0,
        }
    }
}

/// The one who draws, on a thread of its own: one block after the other, the one asked for last first, since that is
/// where the owner is now.
struct Hand<F, P> {
    opens: F,
    paints: P,
    plugins: Option<Arc<Plugins>>,
    tells: UnboundedSender<News>,
    /// The latest drawings as the plugins made them.
    svgs: VecDeque<(u64, Arc<str>)>,
}

impl<F, P> Hand<F, P>
where
    F: Fn() -> Option<Arc<Plugins>>,
    P: FnMut(&str, Room) -> Result<Pixels, String>,
{
    fn new(opens: F, paints: P, tells: UnboundedSender<News>) -> Self {
        Self {
            opens,
            paints,
            plugins: None,
            tells,
            svgs: VecDeque::new(),
        }
    }

    /// Draws until the app is gone.
    fn work(mut self, asked: &Receiver<Ask>) {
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
                    // They were asked for by the drawers before: the windows ask again.
                    blocks.clear();
                    News::Drawers(drawers)
                }
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => match blocks.pop() {
                    Some(block) => {
                        // The words may be the plugin's, or out of its drawing.
                        let drawn = self.drawn(&block).map_err(|why| in_one_line(&why));
                        News::Drawn(block.era, block.id, drawn)
                    }
                    None => continue,
                },
            };
            if self.tells.send(news).is_err() {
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

    fn drawn(&mut self, block: &Block) -> Result<Drawn, String> {
        let svg = self.svg(block)?;
        let room = match block.wanted {
            Wanted::Beside => Room {
                scale: SHARP,
                widest: READING_WIDTH * SHARP,
                highest: HIGHEST * SHARP,
            },
            Wanted::Large => Room {
                scale: SHARP * SHARP,
                widest: f32::MAX,
                highest: f32::MAX,
            },
        };
        let pixels = (self.paints)(&svg, room)?;
        #[expect(clippy::cast_precision_loss)]
        let points = |pixels: u32| pixels as f32 / SHARP;
        let size = match block.wanted {
            Wanted::Beside => size(points(pixels.width), points(pixels.height)),
            Wanted::Large => size(pixels.own.0, pixels.own.1),
        };
        let pixels = match block.wanted {
            Wanted::Beside => pixels,
            Wanted::Large => pixels.on_paper(block.dress.paper),
        };
        let image = pixels.image().ok_or("the drawing has no size")?;
        Ok(Drawn { image, size })
    }

    /// The drawing as its plugin makes it, once for every size of it.
    fn svg(&mut self, block: &Block) -> Result<Arc<str>, String> {
        if let Some((_, svg)) = self.svgs.iter().find(|(id, _)| *id == block.drawing) {
            return Ok(Arc::clone(svg));
        }
        let plugins = self.plugins.as_ref().ok_or("no plugin draws it")?;
        let look = block.dress.look();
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

/// Paints for another Glut where this process was started for that, and says with what it ends ([`painter`]).
pub fn serve_painter() -> Option<i32> {
    painter::serve(svg::ready, svg::pixels)
}

/// `image` as a PNG file, to hand on.
pub fn png(image: &RenderImage) -> Option<Vec<u8>> {
    let size = image.size(0);
    let mut pixels = image.as_bytes(0)?.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let sides = [size.width, size.height].map(|side| u32::try_from(side.0));
    let picture = RgbaImage::from_raw(sides[0].ok()?, sides[1].ok()?, pixels)?;
    let mut png = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

impl Pixels {
    /// The drawing on paper of this colour (`0xrrggbb`), with some of it left round.
    fn on_paper(self, colour: u32) -> Self {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let around = PAPER * (SHARP * SHARP) as u32;
        let [_, red, green, blue] = colour.to_be_bytes();
        let (width, height) = (self.width + 2 * around, self.height + 2 * around);
        let mut rgba = [red, green, blue, u8::MAX].repeat(width as usize * height as usize);
        let row = |width: u32| width as usize * 4;
        for (at, drawn) in self.rgba.chunks_exact(row(self.width)).enumerate() {
            let from = (at + around as usize) * row(width) + row(around);
            let under = &mut rgba[from..from + row(self.width)];
            let pairs = under.as_chunks_mut::<4>().0.iter_mut();
            for (under, over) in pairs.zip(drawn.as_chunks::<4>().0) {
                let through = u32::from(u8::MAX - over[3]);
                for part in 0..3 {
                    let shows = u32::from(under[part]) * through / u32::from(u8::MAX);
                    under[part] = over[part].saturating_add(u8::try_from(shows).unwrap_or(u8::MAX));
                }
            }
        }
        Self {
            width,
            height,
            rgba,
            own: self.own,
        }
    }

    /// As GPUI draws a picture: blue first, and no colour multiplied by its alpha.
    fn image(mut self) -> Option<Arc<RenderImage>> {
        for pixel in self.rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            let alpha = u32::from(pixel[3]);
            for part in &mut pixel[..3] {
                let whole = (u32::from(*part) * 255).checked_div(alpha).unwrap_or(0);
                *part = u8::try_from(whole).unwrap_or(u8::MAX);
            }
        }
        let picture = RgbaImage::from_raw(self.width, self.height, self.rgba)?;
        Some(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
    }
}

#[cfg(test)]
pub mod tests {
    use std::path::PathBuf;

    use gpui_kit::TestAppContext;

    use super::{
        Arc, Diagrams, Drawer, Dress, Duration, Instant, LOOKED_AT, News, Plugins, Stage, Wanted,
    };

    const DRESS: Dress = Dress {
        dark: true,
        paper: 0x10_20_30,
        surface: 0x20_20_20,
        raised: 0x30_30_30,
        ink: 0xf0_f0_f0,
        quiet: 0xa0_a0_a0,
        line: 0x80_80_80,
        accent: 0xe8_74_3b,
        soft: 0x40_20_10,
        series: [0x11_11_11; super::SERIES],
    };

    /// The owner's plugins below `dir`: the one that draws is installed.
    pub fn plugins(tag: &str) -> Arc<Plugins> {
        let dir: PathBuf =
            std::env::temp_dir().join(format!("glut-gui-diagram-{tag}-{}", std::process::id()));
        glut::own::goes_with_the_test(&dir);
        let plugins = glut_app::plugins::open(dir.join("plugins")).expect("the plugins");
        let release = glut_app::plugins::testing::drawer(&dir);
        let offer = plugins
            .fetch(&release.display().to_string())
            .expect("an offer");
        plugins.install(offer).expect("installed");
        plugins
    }

    /// Drawings by `plugins`, once it is known who draws what.
    pub fn started(plugins: &Arc<Plugins>, cx: &mut TestAppContext) -> Diagrams {
        // The one who draws has a thread of its own, which the test waits for.
        cx.executor().allow_parking();
        let theirs = Arc::clone(plugins);
        let opens = move || Some(Arc::clone(&theirs));
        cx.update(|cx| Diagrams::start_with(opens, super::svg::pixels, cx));
        let diagrams = cx.update(|cx| Diagrams::of(cx)).expect("they were started");
        until(cx, || !diagrams.0.borrow().drawers.is_empty());
        diagrams
    }

    pub fn until(cx: &TestAppContext, done: impl Fn() -> bool) {
        let began = Instant::now();
        while !done() {
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "waited for a drawing"
            );
            std::thread::sleep(Duration::from_millis(5));
            cx.run_until_parked();
        }
    }

    /// What stands for `source` once it no longer waits.
    fn ended(diagrams: &Diagrams, source: &str, wanted: Wanted, cx: &TestAppContext) -> Stage {
        let stage = || {
            diagrams
                .stage("Boxes", source, DRESS, wanted)
                .expect("it is drawn")
        };
        until(cx, || !matches!(stage(), Stage::Waits));
        stage()
    }

    #[gpui_kit::test]
    fn a_block_is_drawn_once_in_the_colours_it_stands_in(cx: &mut TestAppContext) {
        let diagrams = started(&plugins("once"), cx);
        let nobody = diagrams.stage("rust", "fn main() {}", DRESS, Wanted::Beside);
        assert!(nobody.is_none(), "nobody draws Rust");
        let first = diagrams.stage("boxes", "a box", DRESS, Wanted::Beside);
        assert!(matches!(first, Some(Stage::Waits)));
        let Stage::Drawn(drawn) = ended(&diagrams, "a box", Wanted::Beside, cx) else {
            panic!("it is drawn");
        };
        assert_eq!((drawn.size.width, drawn.size.height), (40., 20.));
        // Blue first, as GPUI draws it.
        assert_eq!(
            drawn.image.as_bytes(0).unwrap()[..4],
            [0x30, 0x20, 0x10, 0xff]
        );
        let Stage::Drawn(again) = ended(&diagrams, "a box", Wanted::Beside, cx) else {
            panic!("it is drawn");
        };
        assert!(
            Arc::ptr_eq(&drawn.image, &again.image),
            "not drawn anew at the next frame"
        );
        let light = Dress {
            dark: false,
            paper: 0xff_ff_ff,
            ..DRESS
        };
        let other = diagrams.stage("boxes", "a box", light, Wanted::Beside);
        assert!(
            matches!(other, Some(Stage::Waits)),
            "in other colours it is another picture"
        );
        let Stage::Drawn(large) = ended(&diagrams, "a box", Wanted::Large, cx) else {
            panic!("it is drawn");
        };
        let widths = [&large, &drawn].map(|drawn| i32::from(drawn.image.size(0).width));
        assert_eq!(
            widths,
            [160 + 2 * 24 * 4, 80],
            "the large one is finer, on paper of its own, and says it is as large"
        );
        assert_eq!(large.size, drawn.size);
    }

    #[test]
    fn large_it_lies_on_paper_and_what_shows_through_is_the_papers() {
        let drawn = super::Pixels {
            width: 2,
            height: 1,
            // Half see-through red, its colour multiplied by its alpha, and nothing.
            rgba: vec![0x80, 0, 0, 0x80, 0, 0, 0, 0],
            own: (1., 0.5),
        };
        let large = drawn.on_paper(0x10_20_30);
        let around = super::PAPER * 4;
        assert_eq!(
            (large.width, large.height),
            (2 + 2 * around, 1 + 2 * around)
        );
        let at = |x: u32, y: u32| {
            let from = (y * large.width + x) as usize * 4;
            large.rgba[from..from + 4].to_vec()
        };
        assert_eq!(at(0, 0), [0x10, 0x20, 0x30, 0xff]);
        assert_eq!(at(around, around), [0x80 + 0x07, 0x0f, 0x17, 0xff]);
        assert_eq!(at(around + 1, around), [0x10, 0x20, 0x30, 0xff]);
        let image = large.image().expect("a picture");
        let png = super::png(&image).expect("a file");
        let read = image::load_from_memory(&png).expect("a picture").to_rgba8();
        assert_eq!(read.get_pixel(0, 0).0, [0x10, 0x20, 0x30, 0xff]);
    }

    #[gpui_kit::test]
    fn after_a_plugin_changed_a_block_is_drawn_anew_and_a_late_answer_is_none(
        cx: &mut TestAppContext,
    ) {
        let diagrams = started(&plugins("era"), cx);
        let stage = || {
            let stage = diagrams.stage("boxes", "a box", DRESS, Wanted::Beside);
            stage.expect("it is drawn")
        };
        until(cx, || matches!(stage(), Stage::Drawn(_)));
        let (era, id, drawers) = {
            let book = diagrams.0.borrow();
            let id = *book.kept.keys().next().expect("the block");
            (book.era, id, book.drawers.clone())
        };
        // Another version of it draws the same language: what the old one drew is gone.
        cx.update(|cx| diagrams.told(News::Drawers(drawers), cx));
        assert!(matches!(stage(), Stage::Waits));
        let late = News::Drawn(era, id, Err("the plugin draws nothing now".into()));
        cx.update(|cx| diagrams.told(late, cx));
        assert!(matches!(stage(), Stage::Waits));
        until(cx, || matches!(stage(), Stage::Drawn(_)));
    }

    #[gpui_kit::test]
    fn a_picture_too_many_is_none_until_it_is_looked_at_again(cx: &mut TestAppContext) {
        let diagrams = started(&plugins("room"), cx);
        let stage = |source| {
            let stage = diagrams.stage("boxes", source, DRESS, Wanted::Beside);
            stage.expect("somebody draws it")
        };
        until(cx, || matches!(stage("a box"), Stage::Drawn(_)));
        let held = diagrams.0.borrow().bytes();
        diagrams.0.borrow_mut().room = held;
        until(cx, || !matches!(stage("another box"), Stage::Waits));
        assert!(matches!(stage("another box"), Stage::Not(_)));
        assert!(matches!(stage("a box"), Stage::Drawn(_)), "it stays");
        assert_eq!(diagrams.0.borrow().bytes(), held);
        diagrams.0.borrow_mut().room = 2 * held;
        assert!(matches!(stage("another box"), Stage::Not(_)));
        for kept in diagrams.0.borrow_mut().kept.values_mut() {
            kept.looked -= 2 * LOOKED_AT;
        }
        until(cx, || matches!(stage("another box"), Stage::Drawn(_)));
    }

    #[gpui_kit::test]
    fn a_block_that_cannot_be_drawn_says_why_and_a_plugin_that_is_gone_draws_none(
        cx: &mut TestAppContext,
    ) {
        let plugins = plugins("not");
        let diagrams = started(&plugins, cx);
        let Stage::Not(why) = ended(&diagrams, "fail", Wanted::Beside, cx) else {
            panic!("it is not drawn");
        };
        assert_eq!(why, "no box in line 1");
        plugins.set_enabled("drawer", false).unwrap();
        let Stage::Not(why) = ended(&diagrams, "a later box", Wanted::Beside, cx) else {
            panic!("it is not drawn");
        };
        assert_eq!(why, "the plugin drawer draws nothing now");
        diagrams.told(
            News::Drawers(Vec::<Drawer>::new()),
            &mut cx.app.borrow_mut(),
        );
        assert!(
            diagrams
                .stage("boxes", "a box", DRESS, Wanted::Beside)
                .is_none()
        );
    }
}
