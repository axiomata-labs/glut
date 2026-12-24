//! The keys that scroll an area of the window's while the focus is elsewhere: in the search over a list, say.

use gpui_kit::*;

/// How far an arrow scrolls, px.
const SCROLL_STEP: f32 = 40.;

/// Scrolls as `key` asks — ↑ ↓, Page Up, Page Down, Home and End —, and says whether it was one of them.
pub fn scrolled_by(scroll: &ScrollHandle, key: &str) -> bool {
    let (now, end) = (-scroll.offset().y, scroll.max_offset().y);
    let page = scroll.bounds().size.height;
    let to = match key {
        "up" => now - px(SCROLL_STEP),
        "down" => now + px(SCROLL_STEP),
        "pageup" => now - page,
        "pagedown" => now + page,
        "home" => Pixels::ZERO,
        "end" => end,
        _ => return false,
    };
    let down = to.clamp(Pixels::ZERO, end.max(Pixels::ZERO));
    scroll.set_offset(point(scroll.offset().x, -down));
    true
}
