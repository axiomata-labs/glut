//! Where the window stood and how large it was when the owner closed it, beside its look in `~/.glut/gui.json`
//! ([`crate::look`]): it opens there again. After Hauch's and Lirvel's; here the screen is kept too, for macOS counts a
//! window's place from the corner of the screen it stands on.

use std::path::Path;

use gpui_kit::{App, Bounds, Pixels, Size, Window, WindowBounds, WindowOptions, point, px, size};
use serde_json::{Map, Value, json};

use crate::look;

/// The place's name in the file.
const WINDOW: &str = "window";
/// How much of the window's head must lie on the screen, px: less, and the owner could not pull it back.
const REACH: (f32, f32) = (120., 40.);

/// A window's place, px, on the screen of that UUID.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    bounds: Bounds<Pixels>,
    /// It filled the screen; `bounds` are then what it returns to. macOS tells a zoomed window as one of that size.
    maximized: bool,
    /// `None` where the system does not name its screens.
    screen: Option<String>,
}

impl Place {
    /// Where `window` stands now. From full screen it is the window it returns to: full screen is no place to open in.
    pub fn of(window: &Window, cx: &App) -> Self {
        let (bounds, maximized) = match window.window_bounds() {
            WindowBounds::Windowed(bounds) | WindowBounds::Fullscreen(bounds) => (bounds, false),
            WindowBounds::Maximized(bounds) => (bounds, true),
        };
        let screen = window
            .display(cx)
            .and_then(|display| display.uuid().ok())
            .map(|uuid| uuid.to_string());
        Self {
            bounds,
            maximized,
            screen,
        }
    }

    /// The place kept below `home`, if one whole is.
    pub fn read(home: &Path) -> Option<Self> {
        let values = look::values(home).ok()?;
        let place = values.get(WINDOW)?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "GPUI counts pixels in f32, and it wrote them"
        )]
        let number = |name: &str| place.get(name)?.as_f64().map(|value| px(value as f32));
        Some(Self {
            bounds: Bounds::new(
                point(number("x")?, number("y")?),
                size(number("width")?, number("height")?),
            ),
            maximized: place.get("maximized").and_then(Value::as_bool) == Some(true),
            screen: place
                .get("screen")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }

    /// Keeps the place below `home`, the file's other values as they are.
    pub fn save(&self, home: &Path) -> Result<(), String> {
        let mut place = Map::new();
        let mut number = |name: &str, value: Pixels| {
            place.insert(name.to_owned(), json!(f32::from(value).round()));
        };
        number("x", self.bounds.origin.x);
        number("y", self.bounds.origin.y);
        number("width", self.bounds.size.width);
        number("height", self.bounds.size.height);
        place.insert("maximized".to_owned(), json!(self.maximized));
        if let Some(screen) = &self.screen {
            place.insert("screen".to_owned(), json!(screen));
        }
        let mut values = look::values(home)?;
        values.insert(WINDOW.to_owned(), Value::Object(place));
        look::write(home, values)
    }

    /// Has the window of `options` open here: on its screen, or in its size in the middle of the main one where that
    /// screen is gone or would not show the window's head.
    pub fn apply(&self, options: &mut WindowOptions, cx: &App) {
        let displays = cx.displays();
        let display = match &self.screen {
            Some(screen) => displays
                .into_iter()
                .find(|display| display.uuid().is_ok_and(|uuid| uuid.to_string() == *screen)),
            None => cx.primary_display(),
        };
        let least = options.window_min_size.unwrap_or_default();
        let id = display.as_ref().map(|display| display.id());
        let bounds = display
            .and_then(|display| self.on(display.bounds(), least))
            .unwrap_or_else(|| Bounds::centered(id, self.bounds.size.max(&least), cx));
        options.display_id = id;
        options.window_bounds = Some(if self.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        });
    }

    /// The window's bounds on a screen of `screen`, no larger than it and no smaller than `least`; `None` where its
    /// head would be out of reach.
    fn on(&self, screen: Bounds<Pixels>, least: Size<Pixels>) -> Option<Bounds<Pixels>> {
        let origin = self.bounds.origin;
        let size = self.bounds.size.min(&screen.size).max(&least);
        let (across, down) = (px(REACH.0), px(REACH.1));
        let reached = origin.x + size.width >= screen.left() + across
            && origin.x <= screen.right() - across
            && origin.y >= screen.top()
            && origin.y <= screen.bottom() - down;
        reached.then_some(Bounds::new(origin, size))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::Place;
    use crate::look::{self, Look};

    fn place(x: f32, y: f32, width: f32, height: f32) -> Place {
        Place {
            bounds: Bounds::new(point(px(x), px(y)), size(px(width), px(height))),
            maximized: false,
            screen: Some("a-screen".to_owned()),
        }
    }

    #[test]
    fn a_place_is_kept_beside_the_look() {
        let home = std::env::temp_dir().join(format!("glut-gui-place-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        assert_eq!(Place::read(&home), None);
        let left = place(-40., 60., 900., 640.);
        left.save(&home).expect("kept");
        assert_eq!(Place::read(&home), Some(left));
        assert_eq!(Look::read(&home), Look::default());
        let mut values = look::values(&home).expect("readable");
        values.insert("window".to_owned(), serde_json::json!({"x": 1}));
        look::write(&home, values).expect("kept");
        assert_eq!(Place::read(&home), None, "half a place is none");
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_window_opens_where_its_head_can_be_reached() {
        let screen = Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.)));
        let least = size(px(480.), px(360.));
        let on = |place: Place| place.on(screen, least);
        let inside = place(100., 80., 900., 640.);
        assert_eq!(on(inside.clone()), Some(inside.bounds));
        let partly_left = place(-700., 80., 900., 640.);
        assert_eq!(on(partly_left.clone()), Some(partly_left.bounds));
        let larger = on(place(0., 0., 3000., 100.)).expect("reached");
        assert_eq!(larger.size, size(px(1440.), px(360.)));
        for (x, y) in [(-900., 80.), (1400., 80.), (100., -30.), (100., 890.)] {
            assert_eq!(on(place(x, y, 900., 640.)), None, "{x} {y}");
        }
    }
}
