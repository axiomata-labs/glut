//! The window's program paints for itself, started once more as the painter (`glut_app::drawings::painter`; what may
//! come of a drawing that means harm is tried with `glut`, in `crates/glut-tui/tests/painter.rs`).

use std::time::Duration;

use glut_app::drawings::Room;
use glut_app::drawings::painter::Painter;

#[test]
fn the_windows_program_is_a_painter() {
    let program = || Ok(env!("CARGO_BIN_EXE_glut-gui").into());
    let mut painter = Painter::new(program, Duration::from_secs(3));
    let room = Room {
        scale: 2.,
        widest: 1440.,
        highest: 1800.,
    };
    let drawing = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"10\"><rect width=\"20\" \
                   height=\"10\" fill=\"#ff0000\"/></svg>";
    let pixels = painter.paint(drawing, room).expect("it is painted");
    assert_eq!((pixels.width, pixels.height), (40, 20));
    assert_eq!(pixels.rgba[..4], [255, 0, 0, 255]);
}
