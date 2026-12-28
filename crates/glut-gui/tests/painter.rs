//! The painter as the window starts it: the program itself, given drawings that are meant to break it (security audit
//! 2026-12-27). Each ends within its time and says why, and the next drawing is painted all the same.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

// The program has no library: its module is taken in by its path, with the bound its process needs.
#[expect(dead_code, reason = "a part of it is the program's own side")]
#[path = "../src/diagram/bounds.rs"]
mod bounds;
#[expect(dead_code, reason = "a part of it is the program's own side")]
#[path = "../src/diagram/painter.rs"]
mod painter;

use painter::{Painter, Room};

const ROOM: Room = Room {
    scale: 2.,
    widest: 1440.,
    highest: 1800.,
};
/// Enough for a program built to be debugged.
const LONGEST: Duration = Duration::from_secs(3);

fn painter() -> Painter {
    painter_of(env!("CARGO_BIN_EXE_glut-gui"))
}

fn painter_of(program: impl Into<PathBuf>) -> Painter {
    let program = program.into();
    Painter::new(move || Ok(program.clone()), LONGEST)
}

fn svg(inside: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"1000\" \
         height=\"1000\">{inside}</svg>"
    )
}

/// `count` parts of the kind `element`, each worn by the shape in the one before it, the first by a shape that shows.
fn chain(element: &str, worn: &str, count: usize) -> String {
    let mut parts = String::new();
    for at in 0..count {
        let next = at + 1;
        write!(
            parts,
            "<{element} id=\"m{at}\"><rect width=\"9\" height=\"9\" {worn}=\"url(#m{next})\"/></{element}>"
        )
        .unwrap();
    }
    format!("{parts}<rect width=\"9\" height=\"9\" {worn}=\"url(#m0)\"/>")
}

#[test]
fn an_ordinary_drawing_becomes_pixels_one_after_the_other() {
    let mut painter = painter();
    for (width, fill, drawn) in [
        (20, "#ff0000", [255, 0, 0, 255]),
        (40, "#0000ff", [0, 0, 255, 255]),
    ] {
        let text = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"10\"><rect width=\"100%\" \
             height=\"100%\" fill=\"{fill}\"/></svg>"
        );
        let pixels = painter.paint(&text, ROOM).expect("it is painted");
        assert_eq!((pixels.width, pixels.height), (width * 2, 20));
        assert_eq!(pixels.own, (width as f32, 10.));
        assert_eq!(pixels.rgba.len(), (width * 2 * 20 * 4) as usize);
        assert_eq!(pixels.rgba[..4], drawn);
    }
    let why = painter.paint("no svg", ROOM).err().expect("it is none");
    assert!(why.starts_with("the drawing is no SVG"), "{why}");
}

#[test]
fn a_drawing_that_means_harm_ends_the_painter_and_never_the_window() {
    let round = chain("mask", "mask", 2).replace("url(#m2)", "url(#m0)");
    let endless = "<linearGradient id=\"a\" href=\"#b\"/><linearGradient id=\"b\" href=\"#c\"/><linearGradient \
                   id=\"c\" href=\"#b\"/><rect width=\"9\" height=\"9\" fill=\"url(#a)\"/>";
    let mut grows = String::new();
    for level in 0..8 {
        let next = format!(
            "<rect width=\"9\" height=\"9\" mask=\"url(#m{})\"/>",
            level + 1
        );
        write!(grows, "<mask id=\"m{level}\">{}</mask>", next.repeat(20)).unwrap();
    }
    grows.push_str("<mask id=\"m8\"><rect width=\"9\" height=\"9\"/></mask>");
    grows.push_str("<rect mask=\"url(#m0)\" width=\"9\" height=\"9\"/>");
    let blurred = format!(
        "{}<rect x=\"-20000\" y=\"-20000\" width=\"40000\" height=\"40000\"/>{}",
        "<g filter=\"blur(1)\">".repeat(12),
        "</g>".repeat(12)
    );
    let sought = format!(
        "<style>x {}rect{{fill:red}}</style>{}<rect/>{}",
        "g ".repeat(14),
        "<g>".repeat(150),
        "</g>".repeat(150)
    );
    let harmful = [
        (
            "three masks in a ring",
            chain("mask", "mask", 3).replace("url(#m3)", "url(#m0)"),
        ),
        ("two masks in a ring", round),
        (
            "a long chain of clips",
            chain("clipPath", "clip-path", 24_000),
        ),
        ("a ring of gradients", endless.into()),
        ("masks in masks", grows),
        ("shadows of a vast shape", blurred),
        ("a style that looks for ever", sought),
        (
            "a long text",
            format!("<text>{}</text>", "a".repeat(1_000_000)),
        ),
    ];
    // Side by side, as on a machine of today: each has a painter of its own.
    std::thread::scope(|scope| {
        for (what, inside) in &harmful {
            scope.spawn(move || {
                let mut painter = painter();
                let begun = Instant::now();
                let drawn = painter.paint(&svg(inside), ROOM);
                let took = begun.elapsed();
                let why = drawn.err();
                println!("{what}: {took:?} {why:?}");
                assert!(took < LONGEST + Duration::from_secs(20), "{what}: {took:?}");
                if *what != "two masks in a ring" {
                    assert!(
                        why.is_some_and(|why| why.starts_with("the drawing")),
                        "{what}"
                    );
                }
                let next = painter.paint(&svg("<rect width=\"9\" height=\"9\"/>"), ROOM);
                assert!(next.is_ok(), "after {what}: {:?}", next.err());
            });
        }
    });
}

/// What a painter taken over does behind its answer to take the drawing first: one that ended without it breaks the
/// pipe under whoever writes it.
#[cfg(unix)]
const TAKES_IT: &str = "exec cat > /dev/null";

/// A painter a drawing took over: a script that answers with `bytes` and then does as it likes.
#[cfg(unix)]
fn taken_over(name: &str, bytes: &[u8], then: &str) -> Painter {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = std::env::temp_dir().join(format!("glut-painter-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    glut::own::goes_with_the_test(&folder);
    let bytes: String = bytes.iter().map(|byte| format!("\\{byte:03o}")).collect();
    let program = folder.join("painter");
    // Written by another program: a painter another test starts meanwhile would inherit the file as this one writes it,
    // and Linux starts none that is still open so (`Text file busy`).
    let written = std::process::Command::new("/bin/sh")
        .args(["-c", "printf '%s' \"$1\" > \"$2\"", "sh"])
        .arg(format!("#!/bin/sh\nprintf '{bytes}'\n{then}\n"))
        .arg(&program)
        .status();
    assert!(written.unwrap().success());
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    painter_of(program)
}

#[cfg(unix)]
#[test]
fn what_a_painter_answers_is_measured_and_one_that_never_answers_is_ended() {
    let picture = |width: u32, height: u32, own: f32| {
        let numbers = [1, width, height, own.to_bits(), own.to_bits()];
        let mut bytes: Vec<u8> = numbers.iter().flat_map(|one| one.to_le_bytes()).collect();
        bytes.extend([0; 16]);
        bytes
    };
    let whole = taken_over("whole", &picture(2, 2, 1.), TAKES_IT).paint(&svg(""), ROOM);
    assert_eq!(whole.expect("four pixels").rgba.len(), 16);
    for (name, bytes) in [
        // Four bytes a pixel, these come to four bytes in all: the product is past what 64 bits hold.
        ("wraps", picture(2_147_418_113, 2_147_549_185, 1.)),
        ("wide", picture(8193, 1, 1.)),
        ("empty", picture(0, 1, 1.)),
        ("vast", picture(8192, 8192, 1.)),
        ("no-size", picture(2, 2, f32::NAN)),
        ("cut", picture(2, 3, 1.)),
    ] {
        // The rest of a picture cut short is waited for as long as its painter runs.
        let then = if name == "cut" { "" } else { TAKES_IT };
        let why = taken_over(name, &bytes, then).paint(&svg(""), ROOM).err();
        assert!(why.is_some(), "{name}");
    }
    let mut painter = taken_over("silent", &[], "exec sleep 600");
    painter.ready_within = Duration::ZERO;
    let begun = Instant::now();
    let why = painter.paint(&svg(""), ROOM).err();
    assert!(why.is_some());
    assert!(
        begun.elapsed() < Duration::from_secs(30),
        "{:?}",
        begun.elapsed()
    );
}

#[test]
fn a_program_that_is_no_painter_is_told_from_one() {
    // The test's own program takes the words for a filter and ends.
    let other = std::env::current_exe().expect("the test");
    let why = painter_of(other).paint(&svg(""), ROOM).err();
    assert_eq!(
        why.as_deref(),
        Some("the drawing broke the one who paints it")
    );
    // One that ends as a painter at rest does: it is not started for the same drawing again and again.
    #[cfg(unix)]
    {
        let why = painter_of("/usr/bin/true").paint(&svg(""), ROOM).err();
        assert_eq!(
            why.as_deref(),
            Some("the drawing broke the one who paints it")
        );
    }
    let why = painter_of("no/such/program")
        .paint(&svg(""), ROOM)
        .err()
        .expect("none");
    assert!(why.starts_with("the one who paints did not start"), "{why}");
}
