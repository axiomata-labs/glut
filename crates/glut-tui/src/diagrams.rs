//! Code blocks a plugin draws, as the terminal shows them (glut-notes/plans/glut-mermaid.md): a Mermaid diagram stands
//! in an answer as a picture, in the theme's colours, its words about as large as the terminal's own. Only where the
//! terminal draws images itself ([`crate::graphics`]): in half blocks no word of one could be read, so its source
//! stands there. Who draws it, and how, is `glut_app::drawings`.

use std::collections::HashMap;
use std::hash::{BuildHasher as _, RandomState};
use std::sync::{Arc, Weak};
#[cfg(not(test))]
use std::sync::{Mutex, PoisonError};

use glut_app::drawings::{self, Drawings, Dress, News, Pixels, Room, SERIES, Stage, Surface};
use glut_app::host::Screen;
use ratatui::style::Color;
use ratatui::text::Line;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::graphics::{self, Cell};
use crate::theme;

/// How high a row of words is that are as large as a drawing's ([`InCells::WORDS`]), in points: a cell is as high.
const ROW: f32 = 19.;
/// The columns the painted width goes by: a drawing wider than the stream is painted anew at every so many, and the
/// terminal makes it as narrow as it stands.
const STEP: u16 = 40;
/// Where fewer columns are free the source stands: no word of a picture could be read.
const NARROWEST: u16 = 20;
/// The rows left free above and below the highest drawing, so that it is seen at one glance with the words round it,
/// and the steps its height goes by.
const LEFT_FREE: u16 = 8;
const HIGH_STEP: u16 = 8;
/// The most pictures remembered as the latest of their blocks before those nobody keeps are forgotten.
const MOST_LATEST: usize = 256;
/// The most code blocks of one answer that stand as pictures, the others as their source: each that is there has the
/// whole answer laid out anew.
pub const MOST_IN_ONE: usize = 32;
/// How strongly a box stands out from the ground, and the ink's share of black or white.
const SURFACE: f32 = 0.05;
const INK: f32 = 0.88;

/// The terminal, where drawings stand in cells.
pub struct InCells;

/// The room a drawing has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Wanted {
    columns: u16,
    rows: u16,
    cell: Cell,
    /// Whether it lies on paper of its own: where the terminal did not tell its background, ink could vanish on it.
    on_paper: bool,
}

/// A drawing as the terminal is sent it, as many whole cells as it takes.
#[derive(Debug)]
pub struct Sheet {
    /// Its own among all of them.
    pub number: u32,
    pub columns: u16,
    pub rows: u16,
    /// Its size in pixels, and itself as a PNG in base64.
    pub size: (u32, u32),
    pub png: String,
}

impl Surface for InCells {
    const WIDTH: u32 = 720;
    const WORDS: f32 = 14.;
    type Wanted = Wanted;
    type Picture = Arc<Sheet>;

    fn room(wanted: &Wanted) -> Room {
        let Cell { width, height } = wanted.cell;
        // The paper takes a cell on every side.
        let free = if wanted.on_paper { 2 } else { 0 };
        let side = |cells: u16, pixels: u16| {
            f32::from(cells.saturating_sub(free).max(1)) * f32::from(pixels)
        };
        Room {
            scale: f32::from(height) / ROW,
            widest: side(wanted.columns, width),
            highest: side(wanted.rows, height),
        }
    }

    fn picture(pixels: Pixels, dress: &Dress, wanted: &Wanted) -> Result<Arc<Sheet>, String> {
        static NUMBERS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let (cell_width, cell_height) =
            (u32::from(wanted.cell.width), u32::from(wanted.cell.height));
        let paper = wanted.on_paper.then_some(dress.paper);
        let pixels = match paper {
            Some(paper) => pixels.on_paper(paper, cell_width),
            None => pixels,
        };
        // Whole cells, so that a row of the drawing is a row of the screen.
        let columns = pixels.width.div_ceil(cell_width);
        let rows = pixels.height.div_ceil(cell_height);
        let size = (columns * cell_width, rows * cell_height);
        let cells = |cells: u32| u16::try_from(cells).map_err(|_| "the drawing is too large");
        let (columns, rows) = (cells(columns)?, cells(rows)?);
        let png = glut::images::png(size.0, size.1, spread(pixels, size, paper))?;
        Ok(Arc::new(Sheet {
            number: NUMBERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            columns,
            rows,
            size,
            png: glut::images::to_base64(&png),
        }))
    }

    fn bytes(picture: &Arc<Sheet>) -> usize {
        picture.png.len()
    }

    /// The answer it stands in holds it.
    fn stands(picture: &Arc<Sheet>) -> bool {
        Arc::strong_count(picture) > 1
    }
}

/// `pixels` as a picture of `size`, which is no smaller: what it leaves free to the right and below shows
/// `paper`, or the ground.
fn spread(pixels: Pixels, size: (u32, u32), paper: Option<u32>) -> Vec<u8> {
    let free = paper.map_or([0; 4], |paper| {
        let [_, red, green, blue] = paper.to_be_bytes();
        [red, green, blue, u8::MAX]
    });
    let row = |width: u32| width as usize * 4;
    let narrow = row(pixels.width);
    let mut spread = free.repeat(size.0 as usize * size.1 as usize);
    let rows = spread.chunks_exact_mut(row(size.0));
    for (wide, drawn) in rows.zip(pixels.unmultiplied().chunks_exact(narrow)) {
        wide[..narrow].copy_from_slice(drawn);
    }
    spread
}

/// The drawings of the screen.
struct Book {
    drawings: Drawings<InCells>,
    /// The picture each code block showed last, by its language and source: it stands on while one in other colours or
    /// another size is painted.
    latest: HashMap<u64, Weak<Sheet>>,
    hasher: RandomState,
}

impl Book {
    fn of(drawings: Drawings<InCells>) -> Self {
        Self {
            drawings,
            latest: HashMap::new(),
            hasher: RandomState::new(),
        }
    }

    fn stage(&mut self, language: &str, source: &str, columns: u16) -> Seen {
        let drawn = self
            .drawings
            .stage(language, source, dress(), wanted(columns));
        let block = self.hasher.hash_one((language, source));
        match drawn {
            Some(Stage::Drawn(sheet)) => {
                if self.latest.len() >= MOST_LATEST {
                    self.latest.retain(|_, sheet| sheet.strong_count() > 0);
                }
                self.latest.insert(block, Arc::downgrade(&sheet));
                Seen::Drawn {
                    sheet,
                    waits: false,
                }
            }
            Some(Stage::Not(why)) => Seen::Not(why),
            Some(Stage::Waits) | None => match self.latest.get(&block).and_then(Weak::upgrade) {
                Some(sheet) => Seen::Drawn { sheet, waits: true },
                None => Seen::Waits,
            },
        }
    }
}

/// Runs `act` on the screen's drawings; there are none where the terminal draws no images.
#[cfg(not(test))]
fn with<T>(act: impl FnOnce(&mut Option<Book>) -> T) -> T {
    static BOOK: Mutex<Option<Book>> = Mutex::new(None);
    act(&mut BOOK.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Each test has drawings of its own.
#[cfg(test)]
fn with<T>(act: impl FnOnce(&mut Option<Book>) -> T) -> T {
    thread_local! {
        static BOOK: std::cell::RefCell<Option<Book>> = const { std::cell::RefCell::new(None) };
    }
    BOOK.with_borrow_mut(act)
}

/// Whether drawings stand here as pictures now.
#[cfg(not(test))]
pub fn stand() -> bool {
    drawings::has_a_painter()
        && crate::pictures::drawing() == crate::pictures::Drawing::Inline
        && graphics::protocol().is_some()
}

/// A test that has drawings has them stand, whatever terminal it runs in.
#[cfg(test)]
pub fn stand() -> bool {
    with(|book| book.is_some())
}

/// What a session on `screen` is told of it: a terminal that draws images is another one.
pub fn screen(screen: Screen) -> Screen {
    match screen {
        Screen::Terminal if stand() => Screen::DrawingTerminal,
        other => other,
    }
}

/// Begins to draw where the terminal draws images; what is heard goes to [`told`].
pub fn begin() -> Option<UnboundedReceiver<News<InCells>>> {
    if !drawings::has_a_painter() {
        return None;
    }
    graphics::protocol()?;
    let (drawings, news) = Drawings::of_the_owner();
    with(|book| *book = Some(Book::of(drawings)));
    Some(news)
}

/// Why answers with a drawing are laid out anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fresh {
    /// Other languages are drawn than before, or by others.
    Drawers,
    /// One that was waited for came.
    Drawing,
    /// The terminal has other cells, or more rows or fewer.
    Room,
}

/// Takes in what the one who draws told.
pub fn told(news: News<InCells>) -> Fresh {
    let fresh = if news.is_who_draws() {
        Fresh::Drawers
    } else {
        Fresh::Drawing
    };
    with(|book| {
        if let Some(book) = book {
            // What stands nowhere any more goes out of the terminal's memory as its last keeper lets go of it.
            book.drawings.told(news);
        }
    });
    fresh
}

/// The owner did something to a plugin, or another Glut may have.
pub fn plugins_changed() {
    with(|book| {
        if let Some(book) = book {
            book.drawings.plugins_changed();
        }
    });
}

/// Whether a code block in `language` can stand here as a picture `columns` wide.
pub fn draws(language: &str, columns: u16) -> bool {
    let can = columns >= NARROWEST && stand();
    can && with(|book| {
        let book = book.as_ref();
        book.is_some_and(|book| book.drawings.draws(language))
    })
}

/// What stands for a code block that somebody draws.
#[derive(Debug)]
pub enum Seen {
    /// Its source, until the picture is there.
    Waits,
    /// Its picture; it `waits` for another one where it has other colours or another size than it should.
    Drawn { sheet: Arc<Sheet>, waits: bool },
    /// Its source, and why there is no picture.
    Not(Arc<str>),
}

/// What stands for the code block `source` in `language`, which somebody draws ([`draws`]).
pub fn seen(language: &str, source: &str, columns: u16) -> Seen {
    with(|book| {
        book.as_mut()
            .map_or(Seen::Waits, |book| book.stage(language, source, columns))
    })
}

/// The rows `sheet` stands in, at most `columns` wide; none where there are more pictures than can be told apart.
pub fn rows(sheet: &Arc<Sheet>, columns: u16) -> Option<Vec<Line<'static>>> {
    let (columns, rows) = within(sheet, columns);
    let mark = graphics::mark_sheet(sheet, columns, rows)?;
    Some(mark.cells(columns, rows))
}

/// The room for a drawing in a stream `columns` wide: the same for many widths and heights of the window.
fn wanted(columns: u16) -> Wanted {
    let (cell, rows) = graphics::measured();
    let high = rows.saturating_sub(LEFT_FREE);
    Wanted {
        columns: columns.div_ceil(STEP).max(1) * STEP,
        rows: (high - high % HIGH_STEP).max(HIGH_STEP),
        cell,
        on_paper: crate::background::known().is_none(),
    }
}

/// The cells `sheet` takes where `columns` are free: its own, or as many fewer as make it fit.
fn within(sheet: &Sheet, columns: u16) -> (u16, u16) {
    if sheet.columns <= columns {
        return (sheet.columns, sheet.rows);
    }
    // To the nearest: a flat one rounded down would be squashed.
    let own = u32::from(sheet.columns);
    let rows = (u32::from(sheet.rows) * u32::from(columns) + own / 2) / own;
    (columns.max(1), u16::try_from(rows).unwrap_or(1).max(1))
}

/// The theme's colours, on the terminal's own ground.
fn dress() -> Dress {
    let palette = theme::c();
    let ground = theme::ground();
    let dark = is_dark(ground);
    let far = if dark { Color::White } else { Color::Black };
    let ink = theme::mix(ground, plain(far), INK);
    let hues = theme::hues();
    Dress {
        dark,
        paper: number(ground),
        surface: number(theme::mix(ground, ink, SURFACE)),
        ink: number(ink),
        quiet: number(palette.quiet),
        accent: number(palette.glow),
        series: std::array::from_fn::<_, SERIES, _>(|at| number(hues[at % hues.len()])),
    }
}

/// White and black as a mixture takes them.
fn plain(colour: Color) -> Color {
    match colour {
        Color::White => Color::Rgb(0xff, 0xff, 0xff),
        Color::Black => Color::Rgb(0, 0, 0),
        other => other,
    }
}

/// Whether `ground` is nearer to black than to white, as the eye sees it.
fn is_dark(ground: Color) -> bool {
    let [_, red, green, blue] = number(ground).to_be_bytes().map(u32::from);
    2126 * red + 7152 * green + 722 * blue < 10_000 * 128
}

/// `colour` as `0xrrggbb`; a theme names every one so.
fn number(colour: Color) -> u32 {
    match colour {
        Color::Rgb(red, green, blue) => u32::from_be_bytes([0, red, green, blue]),
        _ => 0x80_80_80,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown;
    use crate::transcript::{Kind, Thinking, Transcript};

    const CELL: Cell = Cell {
        width: 10,
        height: 20,
    };

    fn painted(width: u32, height: u32) -> Pixels {
        Pixels {
            width,
            height,
            rgba: [0xff, 0, 0, 0xff].repeat((width * height) as usize),
            own: (1., 1.),
        }
    }

    fn sheet(wanted: Wanted, pixels: Pixels) -> Arc<Sheet> {
        InCells::picture(pixels, &dress(), &wanted).unwrap()
    }

    const ROOM: Wanted = Wanted {
        columns: 80,
        rows: 32,
        cell: CELL,
        on_paper: false,
    };

    #[test]
    fn a_drawing_takes_whole_cells_and_its_words_are_the_terminals() {
        let room = InCells::room(&ROOM);
        assert_eq!((room.widest, room.highest), (800., 640.));
        // Fourteen points of words with the space between two rows of them: a cell.
        assert!((room.scale * 19. - 20.).abs() < 0.01);
        let drawn = sheet(ROOM, painted(95, 41));
        assert_eq!((drawn.columns, drawn.rows), (10, 3));
        assert_eq!(drawn.size, (100, 60));
        let png = glut::images::from_base64(&drawn.png).unwrap();
        assert_eq!(glut::images::dimensions(&png), Some((100, 60)));
        // Where the ground is not known it lies on paper, a cell's width round it, within the same room.
        let wanted = Wanted {
            on_paper: true,
            ..ROOM
        };
        assert_eq!(InCells::room(&wanted).widest, 780.);
        let drawn = sheet(wanted, painted(95, 41));
        assert_eq!((drawn.columns, drawn.rows), (12, 4));
    }

    #[test]
    fn what_a_drawing_leaves_of_its_last_cells_is_free() {
        let spread = spread(painted(1, 1), (2, 2), None);
        assert_eq!(spread[..4], [0xff, 0, 0, 0xff]);
        assert_eq!(spread[4..], [0; 12]);
    }

    #[test]
    fn a_drawing_wider_than_the_stream_is_made_to_fit() {
        let drawn = sheet(ROOM, painted(800, 400));
        assert_eq!(within(&drawn, 120), (80, 20));
        assert_eq!(within(&drawn, 80), (80, 20));
        assert_eq!(within(&drawn, 40), (40, 10));
        assert_eq!(within(&drawn, 1), (1, 1));
        // Many widths of the window share one painting.
        assert_eq!(wanted(81), wanted(120));
        assert_ne!(wanted(80), wanted(81));
    }

    /// The drawings of a test: by the plugin of the tests, which draws `boxes`.
    struct Drawn(UnboundedReceiver<News<InCells>>);

    impl Drawn {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glut-cells-{tag}-{}", std::process::id()));
            glut::own::goes_with_the_test(&dir);
            let plugins = glut_app::plugins::open(dir.join("plugins")).expect("the plugins");
            let release = glut_app::plugins::testing::drawer(&dir);
            let offer = plugins.fetch(&release.display().to_string());
            plugins
                .install(offer.expect("an offer"))
                .expect("installed");
            let (drawings, news) =
                Drawings::begun(move || Some(Arc::clone(&plugins)), drawings::pixels);
            with(|book| *book = Some(Book::of(drawings)));
            let mut drawn = Self(news);
            assert_eq!(drawn.hear(), Fresh::Drawers);
            drawn
        }

        fn hear(&mut self) -> Fresh {
            told(self.0.blocking_recv().expect("the thread draws"))
        }
    }

    const SAID: &str = "So it goes:\n\n```boxes\na box\n```\n\nThat is all.";

    fn stream(text: &str) -> Transcript {
        let mut stream = Transcript::default();
        stream.push(Kind::Answer {
            text: text.into(),
            streaming: false,
        });
        stream
    }

    fn words(stream: &mut Transcript, width: u16) -> Vec<String> {
        let lines = stream.blocks[0].lines(width, Thinking::Off).iter();
        lines.map(crate::select::text_of).collect()
    }

    #[test]
    fn the_line_read_keeps_its_place_as_a_drawing_comes() {
        let mut drawn = Drawn::new("place");
        let all = |stream: &mut Transcript| -> Vec<String> {
            let thinking = stream.thinking;
            let blocks = stream.blocks.iter_mut();
            blocks
                .flat_map(|block| block.lines(60, thinking).to_vec())
                .map(|line| crate::select::text_of(&line))
                .collect()
        };
        let at = |rows: &[String], words: &str| rows.iter().position(|row| row.contains(words));
        let read = ["So it goes:", "That is all.", "And then?", "a box"].map(|words| {
            let mut stream = stream(SAID);
            stream.push(Kind::Owner("And then?".into()));
            let source = all(&mut stream);
            (words, stream, at(&source, words).unwrap(), source.len())
        });
        let fresh = [drawn.hear()];
        for (words, mut stream, before, height) in read {
            let now = stream.touch_drawings_at(&fresh, before, 60);
            let picture = all(&mut stream);
            assert_ne!(picture.len(), height, "as high as its source");
            if words == "a box" {
                assert!(stream.blocks[0].is_blank_at(now), "a line of the picture");
            } else {
                assert_eq!(Some(now), at(&picture, words), "{words}");
            }
        }
    }

    #[test]
    fn beside_a_picture_the_source_of_another_block_is_words() {
        let mut drawn = Drawn::new("words");
        let mut stream = stream(&format!("{SAID}\n\n```boxes\nfail\n```"));
        words(&mut stream, 60);
        let fresh = [drawn.hear(), drawn.hear()];
        for fresh in fresh {
            stream.touch_drawings(fresh);
        }
        let rows = words(&mut stream, 60);
        let block = &stream.blocks[0];
        assert!(block.shows_a_picture());
        for (at, row) in rows.iter().enumerate() {
            assert!(!block.is_blank_at(at) || row.trim().is_empty(), "{row}");
            if ["fail", "not drawn"]
                .iter()
                .any(|words| row.contains(words))
            {
                assert!(block.draws_at(at) && !block.is_blank_at(at), "{row}");
            }
        }
    }

    #[test]
    fn past_so_many_in_one_answer_the_source_stands() {
        let _drawn = Drawn::new("many");
        let blocks: Vec<String> = (0..MOST_IN_ONE + 5)
            .map(|n| format!("```boxes\nbox {n}\n```"))
            .collect();
        let laid = |drawings| markdown::answer(&blocks.join("\n\n"), 60, false, drawings).1;
        for drawings in [markdown::Drawings::AsPictures, markdown::Drawings::AsSource] {
            assert_eq!(laid(drawings).rows.len(), MOST_IN_ONE);
        }
    }

    #[test]
    fn a_code_block_stands_as_its_picture_once_it_is_drawn() {
        let mut drawn = Drawn::new("stands");
        let mut stream = stream(SAID);
        let source = words(&mut stream, 60);
        assert!(
            source.iter().any(|row| row.contains("▎ a box")),
            "{source:?}"
        );
        assert!(stream.blocks[0].has_drawings() && !stream.blocks[0].shows_a_picture());
        stream.touch_drawings(drawn.hear());
        let picture = words(&mut stream, 60);
        assert!(
            !picture.iter().any(|row| row.contains("a box")),
            "{picture:?}"
        );
        assert!(stream.blocks[0].shows_a_picture());
        let at = picture.iter().position(|row| row.contains("So it goes:"));
        let at = at.unwrap() + 2;
        assert!(stream.blocks[0].draws_at(at) && !stream.blocks[0].draws_at(at - 2));
        assert!(picture[at].trim().is_empty());
        // The words after it keep their distance.
        let after = picture.iter().position(|row| row.contains("That is all."));
        let after = after.unwrap();
        assert!(!stream.blocks[0].draws_at(after - 1) && stream.blocks[0].draws_at(after - 2));
        // The owner turns it to its source, and back.
        stream.toggle(0);
        assert_eq!(words(&mut stream, 60), source);
        assert!(stream.blocks[0].has_drawings());
        stream.toggle(0);
        assert_eq!(words(&mut stream, 60), picture);
        // The scrollback is words.
        let printed = stream.blocks[0].lines_in_words(60, Thinking::Off);
        let printed: Vec<String> = printed.iter().map(crate::select::text_of).collect();
        assert_eq!(printed, source);
        // Too narrow for one.
        assert!(
            words(&mut stream, 18)
                .iter()
                .any(|row| row.contains("a box"))
        );
    }

    #[test]
    fn a_picture_stands_until_the_one_of_another_size_is_there() {
        let mut drawn = Drawn::new("sizes");
        let mut stream = stream(SAID);
        words(&mut stream, 60);
        stream.touch_drawings(drawn.hear());
        words(&mut stream, 60);
        words(&mut stream, 100);
        assert!(stream.blocks[0].shows_a_picture(), "the one there was");
        stream.touch_drawings(Fresh::Room);
        words(&mut stream, 100);
        assert!(stream.blocks[0].shows_a_picture());
        stream.touch_drawings(drawn.hear());
        words(&mut stream, 100);
        assert!(stream.blocks[0].shows_a_picture());
    }

    #[test]
    fn a_block_being_written_and_a_plans_code_stand_as_they_are_written() {
        let _drawn = Drawn::new("written");
        let waits = |text: &str, streaming| {
            let (_, drawn) = markdown::answer(text, 60, streaming, markdown::Drawings::AsPictures);
            drawn.waits
        };
        assert!(
            !waits("```boxes\na b", true),
            "it is not written to its end"
        );
        assert!(!waits("```boxes", true));
        assert!(waits("```boxes\na box\n```", true));
        assert!(waits("> ```boxes\n> a box\n> ```", true));
        assert!(waits("~~~boxes\na box\n~~~\nand", true));
        assert!(waits("```boxes\na b", false), "nothing comes after it");
        assert!(!waits("```rust\nlet a = 1;\n```", false), "nobody draws it");
        let plan = markdown::render(SAID, 60);
        assert!(
            plan.iter()
                .any(|row| crate::select::text_of(row).contains("▎ a box"))
        );
    }

    #[test]
    fn a_block_that_cannot_be_drawn_says_why_under_its_source() {
        let mut drawn = Drawn::new("why");
        let mut stream = stream("```boxes\nfail\n```");
        words(&mut stream, 60);
        stream.touch_drawings(drawn.hear());
        let rows = words(&mut stream, 60);
        assert!(rows.iter().any(|row| row.contains("▎ fail")), "{rows:?}");
        assert!(
            rows.iter().any(|row| row.contains("not drawn: ")),
            "{rows:?}"
        );
    }

    #[test]
    fn every_theme_dresses_a_drawing_in_colours_that_are_told_apart() {
        let dress = dress();
        assert_ne!(dress.paper, dress.ink);
        assert_ne!(dress.paper, dress.surface);
        assert_eq!(dress.dark, is_dark(theme::ground()));
        assert!(is_dark(Color::Rgb(0x1a, 0x1b, 0x26)) && !is_dark(Color::Rgb(0xfa, 0xf4, 0xe8)));
    }
}
