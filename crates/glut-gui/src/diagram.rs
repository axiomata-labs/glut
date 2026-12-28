//! Code blocks a plugin draws, as the window shows them (glut-notes/plans/glut-mermaid.md): a Mermaid diagram stands
//! in an answer as a picture, in the window's own colours. Whoever shows an answer asks [`Diagrams`] at every frame
//! what stands for a block; who draws it, and how, is `glut_app::drawings`.

use std::cell::RefCell;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::Arc;

use glut_app::drawings::{self, Drawings, Dress, News, Pixels, Room, Surface};
use glut_app::text;
use gpui_kit::*;
use image::{Frame, RgbaImage};
use schimmer::parts::CodePicture;
use schimmer::shell::Palette;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::steps::READING_WIDTH;
use crate::texts::{fill, t};

/// The pixels a point has on the screens of today: a picture is as sharp as the words beside it.
const SHARP: f32 = 2.;
/// The highest a drawing stands in an answer, in points; a higher one is made smaller, its large picture is a click
/// away.
const HIGHEST: f32 = 900.;
/// The paper left round a drawing that stands large, in its pixels: it lies on the window's dark room there.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
const AROUND: u32 = 24 * (SHARP * SHARP) as u32;
/// The size of the words around it, in points at 100 %.
const WORDS: f32 = 14.;

/// The colours an answer stands in now, each as it looks on its ground.
pub fn dress(palette: &Palette) -> Dress {
    let paper = palette.slab.alpha(1.);
    let on_paper = |colour: Hsla| solid(paper.blend(colour));
    Dress {
        dark: palette.dark,
        paper: solid(paper),
        surface: on_paper(palette.card),
        ink: on_paper(palette.ink),
        quiet: on_paper(palette.quiet),
        accent: on_paper(palette.accent),
        series: std::array::from_fn(|at| on_paper(palette.series(at))),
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

/// A drawing as a picture.
#[derive(Clone)]
pub struct Drawn {
    pub image: Arc<RenderImage>,
    /// How large it stands at 100 %, in points.
    pub size: Size<f32>,
}

/// What stands for a code block that is drawn.
pub type Stage = drawings::Stage<Drawn>;

/// The window, where drawings stand.
pub struct InWindow;

impl Surface for InWindow {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    const WIDTH: u32 = READING_WIDTH as u32;
    const WORDS: f32 = WORDS;
    type Wanted = Wanted;
    type Picture = Drawn;

    fn room(wanted: &Wanted) -> Room {
        match wanted {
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
        }
    }

    fn picture(pixels: Pixels, dress: &Dress, wanted: &Wanted) -> Result<Drawn, String> {
        #[expect(clippy::cast_precision_loss)]
        let points = |pixels: u32| pixels as f32 / SHARP;
        let (size, pixels) = match wanted {
            Wanted::Beside => (size(points(pixels.width), points(pixels.height)), pixels),
            Wanted::Large => (
                size(pixels.own.0, pixels.own.1),
                pixels.on_paper(dress.paper, AROUND),
            ),
        };
        let image = image_of(pixels).ok_or("the drawing has no size")?;
        Ok(Drawn { image, size })
    }

    fn bytes(picture: &Drawn) -> usize {
        picture.image.as_bytes(0).map_or(0, <[u8]>::len)
    }
}

/// What stands in an answer for the code block `source` in `language`: `None` where nobody draws that language.
pub fn in_answer(language: &str, source: &str, cx: &mut App) -> Option<CodePicture> {
    let dress = dress(&Palette::of(cx));
    let stage = Diagrams::of(cx)?.stage(language, source, dress, Wanted::Beside)?;
    Some(match stage {
        Stage::Waits => CodePicture::Drawing,
        Stage::Drawn(Drawn { image, size }) => {
            let name = fill(t().drawing, &[("language", &text::clean(language))]);
            CodePicture::drawn(image, size.width, size.height, name)
        }
        Stage::Not(why) => CodePicture::Failed(SharedString::from(why)),
    })
}

/// The drawings of every window, and who draws them.
#[derive(Clone)]
pub struct Diagrams(Rc<RefCell<Drawings<InWindow>>>);

impl Global for Diagrams {}

impl Diagrams {
    /// Begins to draw for every window of the app.
    pub fn start(cx: &mut App) {
        Self::start_with(Drawings::of_the_owner(), cx);
    }

    fn start_with(begun: (Drawings<InWindow>, UnboundedReceiver<News<InWindow>>), cx: &mut App) {
        let (drawings, mut news) = begun;
        let diagrams = Self(Rc::new(RefCell::new(drawings)));
        cx.set_global(diagrams.clone());
        cx.spawn(async move |cx| {
            while let Some(news) = news.recv().await {
                cx.update(|cx| diagrams.told(news, cx));
            }
        })
        .detach();
    }

    /// For a picture of a page: `plugins` draw `source` in `language`, in the window's colours now, before the first
    /// frame. A picture is taken by a clock of its own, which waits for no other thread, and by a program out of a
    /// build folder, which starts no painter: it paints here.
    #[cfg(feature = "shots")]
    pub fn pose(
        plugins: Arc<glut_app::plugins::Plugins>,
        language: &str,
        source: &str,
        cx: &mut App,
    ) {
        let (drawings, mut news) =
            Drawings::begun(move || Some(Arc::clone(&plugins)), drawings::pixels);
        let diagrams = Self(Rc::new(RefCell::new(drawings)));
        let dress = dress(&Palette::of(cx));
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
        self.0.borrow().plugins_changed();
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
        self.0.borrow_mut().stage(language, source, dress, wanted)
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

    fn told(&self, news: News<InWindow>, cx: &mut App) {
        let gone = self.0.borrow_mut().told(news);
        for drawn in gone {
            cx.drop_image(drawn.image, None);
        }
        cx.refresh_windows();
    }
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

/// `pixels` as GPUI draws a picture: blue first, and no colour multiplied by its alpha.
fn image_of(pixels: Pixels) -> Option<Arc<RenderImage>> {
    let (width, height) = (pixels.width, pixels.height);
    let mut plain = pixels.unmultiplied();
    for pixel in plain.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let picture = RgbaImage::from_raw(width, height, plain)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
}

#[cfg(test)]
pub mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use glut_app::drawings::{Drawings, SERIES, pixels};
    use glut_app::plugins::Plugins;
    use gpui_kit::TestAppContext;

    use super::{Arc, Diagrams, Dress, Pixels, Stage, Wanted};

    const DRESS: Dress = Dress {
        dark: true,
        paper: 0x10_20_30,
        surface: 0x20_20_20,
        ink: 0xf0_f0_f0,
        quiet: 0xa0_a0_a0,
        accent: 0xe8_74_3b,
        series: [0x11_11_11; SERIES],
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
        cx.update(|cx| Diagrams::start_with(Drawings::begun(opens, pixels), cx));
        let diagrams = cx.update(|cx| Diagrams::of(cx)).expect("they were started");
        until(cx, || diagrams.0.borrow().any());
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
        let drawn = Pixels {
            width: 2,
            height: 1,
            // Half see-through red, its colour multiplied by its alpha, and nothing.
            rgba: vec![0x80, 0, 0, 0x80, 0, 0, 0, 0],
            own: (1., 0.5),
        };
        let around = super::AROUND;
        let large = drawn.on_paper(0x10_20_30, around);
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
        let image = super::image_of(large).expect("a picture");
        let png = super::png(&image).expect("a file");
        let read = image::load_from_memory(&png).expect("a picture").to_rgba8();
        assert_eq!(read.get_pixel(0, 0).0, [0x10, 0x20, 0x30, 0xff]);
    }
}
