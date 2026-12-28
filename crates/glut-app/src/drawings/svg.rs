//! A plugin's drawing made into pixels, in the painter's process alone ([`super::painter`]): the SVG is a stranger's
//! text. Only the elements below are drawn — none that names a file, an address or a script — and no entity is
//! declared. What a drawing may cost is the painter's to hold.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::roxmltree::{Document, Node};
use resvg::usvg::{FontResolver, ImageHrefResolver, Options, Tree, fontdb};

use super::painter::{LONGEST_SIDE, Pixels, Room};

/// The elements that are drawn, or that say something about one that is.
const DRAWN: &[&str] = &[
    "a",
    "circle",
    "clipPath",
    "defs",
    "desc",
    "ellipse",
    "feDropShadow",
    "filter",
    "g",
    "line",
    "linearGradient",
    "marker",
    "mask",
    "metadata",
    "path",
    "polygon",
    "polyline",
    "radialGradient",
    "rect",
    "stop",
    "style",
    "svg",
    "symbol",
    "text",
    "title",
    "tspan",
    "use",
];

/// The longest side of a picture, px, and the most pixels of one.
const LONGEST: f32 = LONGEST_SIDE as f32;
const MOST_PIXELS: f32 = 16_000_000.;
/// How much of a pixel more a side may come to without having it.
const ROUNDED: f32 = 0.01;

/// The system's typefaces, read once.
static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

/// Reads the system's typefaces, which takes longer than a drawing, and leaves this process nothing but them: a file of
/// theirs is read when a drawing asks for it.
///
/// # Errors
///
/// Where the process keeps its rights.
pub fn ready() -> Result<(), String> {
    let folders: BTreeSet<PathBuf> = FONTS
        .faces()
        .filter_map(|face| match &face.source {
            fontdb::Source::File(file) | fontdb::Source::SharedFile(file, _) => file.parent(),
            fontdb::Source::Binary(_) => None,
        })
        .map(Path::to_path_buf)
        .collect();
    glut::sandbox::alone::shut_in(&folders)
}

/// The drawing `svg`, as large as `room` has it.
///
/// # Errors
///
/// In a few words why it is not drawn.
pub fn pixels(svg: &str, room: Room) -> Result<Pixels, String> {
    // Without a document type there are no entities, so none that grow, and none that name a file.
    let document = Document::parse(svg).map_err(|err| format!("the drawing is no SVG: {err}"))?;
    if let Some(name) = document
        .descendants()
        .filter(Node::is_element)
        .map(|element| element.tag_name().name())
        .find(|name| !DRAWN.contains(name))
    {
        return Err(format!("a drawing with <{name}> is not shown"));
    }
    let tree = Tree::from_xmltree(&document, &options()).map_err(|err| err.to_string())?;
    let own = (tree.size().width(), tree.size().height());
    let scale = fitting(own, room);
    // No side is without a pixel; the hair a product is off by makes none of its own.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let side = |points: f32| ((points * scale - ROUNDED).ceil() as u32).max(1);
    let (width, height) = (side(own.0), side(own.1));
    let mut picture = Pixmap::new(width, height).ok_or("the drawing has no size")?;
    let scale = Transform::from_scale(scale, scale);
    resvg::render(&tree, scale, &mut picture.as_mut());
    Ok(Pixels {
        width,
        height,
        rgba: picture.take(),
        own,
    })
}

/// The pixels to a point at which a drawing of `own` size stays within every bound.
fn fitting(own: (f32, f32), room: Room) -> f32 {
    let scale = room
        .scale
        .min(room.widest.min(LONGEST) / own.0)
        .min(room.highest.min(LONGEST) / own.1);
    let pixels = own.0 * own.1 * scale * scale;
    if pixels > MOST_PIXELS {
        scale * (MOST_PIXELS / pixels).sqrt()
    } else {
        scale
    }
}

/// How the libraries read the SVG: with the system's fonts, and no picture from anywhere.
fn options() -> Options<'static> {
    let usual = FontResolver::default_font_selector();
    Options {
        font_family: "sans-serif".into(),
        fontdb: Arc::clone(&FONTS),
        font_resolver: FontResolver {
            // Words in a typeface that is not there stand in any other rather than nowhere.
            select_font: Box::new(move |font, fonts| {
                usual(font, fonts).or_else(|| {
                    let plain = fontdb::Query {
                        families: &[fontdb::Family::SansSerif],
                        ..fontdb::Query::default()
                    };
                    fonts
                        .query(&plain)
                        .or_else(|| fonts.faces().next().map(|face| face.id))
                })
            }),
            select_fallback: FontResolver::default_fallback_selector(),
        },
        // No picture stands in the elements drawn; were one to, it is opened neither from a file nor from the text.
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(inside: &str) -> String {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
             viewBox=\"0 0 100 50\" width=\"100\" height=\"50\">{inside}</svg>"
        )
    }

    /// Drawn one pixel to a point.
    fn drawn(text: &str) -> Result<Pixels, String> {
        let room = Room {
            scale: 1.,
            widest: 1000.,
            highest: 1000.,
        };
        pixels(text, room)
    }

    fn refused(inside: &str) -> String {
        match drawn(&svg(inside)) {
            Ok(_) => panic!("drawn: {inside:.200}"),
            Err(why) => why,
        }
    }

    fn at(pixels: &Pixels, x: u32, y: u32) -> &[u8] {
        let at = ((y * pixels.width + x) * 4) as usize;
        &pixels.rgba[at..at + 4]
    }

    #[test]
    fn shapes_and_words_become_pixels() {
        let shapes = drawn(&svg(
            "<rect x=\"10\" y=\"10\" width=\"20\" height=\"20\" fill=\"#ff0000\"/>\
             <text x=\"50\" y=\"30\" font-family=\"No Such Face\" font-size=\"20\">Glut</text>",
        ))
        .unwrap();
        assert_eq!((shapes.width, shapes.height), (100, 50));
        assert_eq!(shapes.own, (100., 50.));
        assert_eq!(at(&shapes, 20, 20), [255, 0, 0, 255]);
        assert_eq!(
            at(&shapes, 5, 5),
            [0, 0, 0, 0],
            "what is left empty shows the ground"
        );
        let inked = (50..95).any(|x| (12..32).any(|y| at(&shapes, x, y)[3] > 0));
        assert!(
            inked,
            "words in a typeface that is not there stand in another"
        );
    }

    #[test]
    fn a_drawing_is_as_large_as_there_is_room() {
        let drawn = |text: &str, scale, widest, highest| {
            let room = Room {
                scale,
                widest,
                highest,
            };
            pixels(text, room).unwrap()
        };
        let rect = svg("<rect/>");
        let wide = drawn(&rect, 2., 1000., 1000.);
        assert_eq!((wide.width, wide.height), (200, 100));
        let narrow = drawn(&rect, 2., 60., 1000.);
        assert_eq!((narrow.width, narrow.height), (60, 30));
        let vast =
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9000000\" height=\"4500000\"/>";
        let large = drawn(vast, 2., f32::MAX, f32::MAX);
        assert!(
            large.width <= 8192 && large.width as f32 * large.height as f32 <= MOST_PIXELS * 1.01
        );
    }

    #[test]
    fn nothing_in_a_drawing_reaches_out_of_it() {
        for (inside, name) in [
            ("<image href=\"file:///etc/hosts\"/>", "image"),
            ("<image xlink:href=\"//server/share/a.png\"/>", "image"),
            ("<image href=\"data:image/png;base64,AAAA\"/>", "image"),
            (
                "<filter id=\"f\"><feImage href=\"a.png\"/></filter>",
                "feImage",
            ),
            ("<script>alert(1)</script>", "script"),
            (
                "<foreignObject><p>words</p></foreignObject>",
                "foreignObject",
            ),
        ] {
            assert_eq!(
                refused(inside),
                format!("a drawing with <{name}> is not shown")
            );
        }
        // A link leads nowhere, a style brings nothing in.
        let quiet = "<style>@import url(\"file:///etc/hosts\"); @font-face { src: url(a.woff) }</style>\
                     <a href=\"https://example.com\"><rect width=\"9\" height=\"9\"/></a><use href=\"b.svg#x\"/>";
        assert!(drawn(&svg(quiet)).is_ok());
        let entity =
            "<!DOCTYPE svg [<!ENTITY a \"b\">]><svg xmlns=\"http://www.w3.org/2000/svg\"/>";
        assert!(drawn(entity).is_err());
        assert!(drawn("no svg").is_err());
    }
}
