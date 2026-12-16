//! The question card (glut-gui G9) and the Details slab beside it: what the gate asks, cleaned and cut as the terminal
//! cuts it, the answers it offers as keys, and the change an edit would make. Which press answers is the window's
//! word (`GlutWindow::clicked`, `ask_key`), judged by `glut_app::ask`'s guard.

use std::sync::Arc;
use std::time::Instant;

use glut::permissions::{Answer, AskRequest};
use glut_app::ask;
use glut_app::diff::{self, Piece};
use glut_app::{session, text, tr};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{Change, DiffFold, DiffLine, DiffRow, DiffView, Key, ScrollArea};
use schimmer::shell::Palette;

use crate::live::{Details, OpenAsk};
use crate::texts::{fill, t};
use crate::window::GlutWindow;

/// The cells a target's row is wrapped at before it is cut to its head and tail; the card wraps it again to its width.
const TARGET_WIDTH: usize = 100;
/// The most rows of its target a card shows.
const TARGET_ROWS: usize = 12;
/// The most cells of a scope on its key; a longer one stands in full above the keys, in at most [`SCOPE_ROWS`] rows.
const SCOPE_CHARS: usize = 60;
const SCOPE_ROWS: usize = 4;
/// The most cells of a name another party chose, and of a second model's note.
const NAME_CHARS: usize = 40;
const NOTE_CHARS: usize = 240;
/// The trust card's list: past these rows it scrolls, in this height, px.
const OFFERED_ROWS: usize = 12;
/// The cells a row of it holds, about.
const OFFERED_WIDTH: usize = 60;
const OFFERED_HEIGHT: f32 = 240.;
/// What a diff's row holds beside its code, px: the padding of each number, then its sign, the code's own padding and
/// the scrollbar (Schimmer's `parts::diff`).
const DIFF_NUMBER_PAD: f32 = 16.;
const DIFF_EDGES: f32 = 42.;
/// The fewest cells of code a row holds, however narrow the slab.
const LEAST_CELLS: usize = 16;
/// A tab in a diff: marked where the line changed, for a tab turned into blanks is a change too.
const TAB: &str = "    ";
const TAB_CHANGED: &str = "→   ";
/// How much of the room reckoned for a diff's code is used: a glyph of another font may be wider than its cells.
const ROOM_USED: f32 = 0.9;
/// How a `\r` before a line's break reads behind it.
const RETURN_SIGN: &str = " ␍";
/// The most scopes a card offers: one digit each.
const MOST_SCOPES: usize = 9;
/// The room inside the card and between its parts, px.
const CARD_PAD: f32 = 14.;
const CARD_GAP: f32 = 8.;

/// The card of the first open question, its keys answering through `view`.
/// `mono` is the theme's monospaced family: a command reads as the terminal shows it.
pub fn card(
    open: &OpenAsk,
    view: WeakEntity<GlutWindow>,
    p: &Palette,
    mono: &SharedString,
) -> AnyElement {
    let request = &open.request;
    let name = |name: &str| ask::one_line(name, NAME_CHARS);
    let tool = name(&request.tool);
    let title = match (&request.plugin, &request.from) {
        (Some(plugin), _) => tr!(plugin_asks_tool, name = name(plugin), tool = tool),
        (None, Some(from)) => tr!(agent_asks_tool, name = name(from), tool = tool),
        (None, None) => tr!(glut_asks_tool, tool = tool),
    };
    let target = ask::rows(&text::clean(&request.target), TARGET_WIDTH, TARGET_ROWS).join("\n");
    let under = request
        .note
        .as_ref()
        .map(|note| tr!(ask_judged, note = ask::one_line(note, NOTE_CHARS)));
    let why = open.why.as_ref().map(|why| tr!(ask_why, reason = why));
    let scopes = request.scopes.len().min(MOST_SCOPES);
    let with_scopes = if request.plugin.is_some() {
        t().ask_keys_plugin
    } else {
        t().ask_keys_scopes
    };
    let hint = match scopes {
        0 => t().ask_keys.to_owned(),
        1 => fill(with_scopes, &[("keys", &"1")]),
        many => fill(with_scopes, &[("keys", &format!("1–{many}"))]),
    };
    let beside = beside(open);
    let answer_key = |key: Key, answer: Answer| {
        let view = view.clone();
        key.on_click(move |event, _, cx| {
            // A focused key's Enter or Space is no click: the card's keys are its plain letters, guarded alike.
            if event.is_keyboard() {
                return;
            }
            view.update(cx, |view, cx| view.clicked(answer, cx)).ok();
        })
    };
    let once = answer_key(
        Key::new("ask-once", tr!(allow_once)).primary(),
        Answer::Allow,
    );
    let mut keys = h_flex()
        .flex_wrap()
        .gap(px(CARD_GAP))
        .child(div().debug_selector(|| "ask-once".into()).child(once));
    let mut in_full: Vec<String> = Vec::new();
    for (at, scope) in request.scopes.iter().take(MOST_SCOPES).enumerate() {
        let scope = scope_name(request, scope);
        if text::text_width(&scope) > SCOPE_CHARS {
            let rows = ask::rows(&scope, TARGET_WIDTH, SCOPE_ROWS).join("\n");
            in_full.push(format!("{} · {rows}", at + 1));
        }
        // Its end stays: ` *` there is how far it goes.
        let scope = text::cut_middle(&scope, SCOPE_CHARS);
        let label = if request.plugin.is_some() {
            tr!(allow_scope_plugin, scope = scope)
        } else {
            tr!(allow_scope, scope = scope)
        };
        let label = format!("{} · {label}", at + 1);
        keys = keys.child(answer_key(
            Key::new(("ask-scope", at), label),
            Answer::AllowWithin(at as u8),
        ));
    }
    keys = keys.child(answer_key(
        Key::new("ask-refuse", tr!(refuse)).grave(),
        Answer::Deny,
    ));
    let pressing = view.clone();
    v_flex()
        .id("ask-card")
        .debug_selector(|| "ask-card".into())
        .gap(px(CARD_GAP))
        .p(px(CARD_PAD))
        .rounded(px(schimmer::parts::CARD_CORNER))
        .bg(p.card)
        .border_1()
        .border_color(p.accent.opacity(0.5))
        .text_color(p.card_ink)
        // Where a press began decides whether its click counts: only on the card, after it settled, in a window
        // already in front (the click that brings it forward answers nothing).
        .capture_any_mouse_down(move |event, window, cx| {
            let counts = !event.first_mouse && window.is_window_active();
            pressing
                .update(cx, |view, _| view.pressed = counts.then(Instant::now))
                .ok();
        })
        .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
        .child(
            div()
                .text_sm()
                .font_family(mono.clone())
                .font_weight(FontWeight::BOLD)
                .child(target),
        )
        .when_some(under, |card, under| {
            card.child(div().text_xs().text_color(p.card_quiet).child(under))
        })
        .when_some(why, |card, why| {
            card.child(div().text_xs().text_color(p.card_quiet).child(why))
        })
        .when_some(beside, |card, beside| {
            card.child(div().text_xs().child(beside))
        })
        .when(!in_full.is_empty(), |card| {
            card.child(
                div()
                    .text_xs()
                    .font_family(mono.clone())
                    .child(in_full.join("\n")),
            )
        })
        .child(keys)
        .child(div().text_xs().text_color(p.card_quiet).child(hint))
        .into_any_element()
}

/// A scope as its key names it: the plan's are modes, named as everywhere.
fn scope_name(request: &AskRequest, scope: &str) -> String {
    if request.tool == glut::planning::EXIT_PLAN {
        session::mode_label_of(scope)
    } else {
        text::clean(scope).replace('\n', " ")
    }
}

/// What the card says of Details: that the change or the text stands there — a narrow window folds it into a drawer —,
/// or that an edit's change cannot be shown.
fn beside(open: &OpenAsk) -> Option<String> {
    match &open.details {
        Some(Details::Change { pieces, .. }) => {
            let count = |wanted: diff::Change| {
                pieces
                    .iter()
                    .filter(|piece| matches!(piece, Piece::Line(line) if line.change == wanted))
                    .count()
            };
            let (added, removed) = (count(diff::Change::Added), count(diff::Change::Removed));
            Some(fill(
                t().in_details_change,
                &[("added", &added), ("removed", &removed)],
            ))
        }
        Some(Details::Whole { .. }) => Some(t().in_details.to_owned()),
        None => matches!(open.request.tool.as_str(), "edit_file" | "write_file")
            .then(|| t().no_preview.to_owned()),
    }
}

/// The trust card: the project's own `.glut/` would add `offered` once trusted — the terminal's words for it —, and
/// the owner trusts it, opens it without, or goes back to the projects.
pub fn trust(
    project: &str,
    folder: &str,
    offered: &[String],
    view: WeakEntity<GlutWindow>,
    p: &Palette,
    mono: &SharedString,
) -> AnyElement {
    let texts = t();
    let answer = |key: Key, trusted: bool| {
        let view = view.clone();
        key.on_click(move |event, _, cx| {
            if event.is_keyboard() {
                return;
            }
            view.update(cx, |view, cx| view.trust_clicked(trusted, cx))
                .ok();
        })
    };
    let back = view.clone();
    let pressing = view.clone();
    let list = div()
        .text_xs()
        .font_family(mono.clone())
        .child(offered.join("\n"));
    // Every line can be read before the answer: a long list scrolls, the keys stay in view.
    let rows: usize = offered
        .iter()
        .map(|line| text::text_width(line) / OFFERED_WIDTH + 1)
        .sum();
    let listed = if rows > OFFERED_ROWS {
        div()
            .h(px(OFFERED_HEIGHT))
            .child(ScrollArea::new("trust-offered", tr!(trust_cmd_adds), list))
            .into_any_element()
    } else {
        list.into_any_element()
    };
    v_flex()
        .id("trust-card")
        .gap(px(CARD_GAP))
        .p(px(CARD_PAD))
        .rounded(px(schimmer::parts::CARD_CORNER))
        .bg(p.card)
        .border_1()
        .border_color(p.accent.opacity(0.5))
        .text_color(p.card_ink)
        .capture_any_mouse_down(move |event, window, cx| {
            let counts = !event.first_mouse && window.is_window_active();
            pressing
                .update(cx, |view, _| view.pressed = counts.then(Instant::now))
                .ok();
        })
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(fill(texts.trust_title, &[("project", &project)])),
        )
        .child(
            div()
                .text_xs()
                .font_family(mono.clone())
                .child(folder.to_owned()),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.card_quiet)
                .child(texts.trust_about),
        )
        .child(div().text_xs().child(tr!(trust_cmd_adds)))
        .child(listed)
        .child(
            h_flex()
                .flex_wrap()
                .gap(px(CARD_GAP))
                .child(answer(
                    Key::new("trust-yes", texts.trust_yes).primary(),
                    true,
                ))
                .child(answer(Key::new("trust-no", texts.trust_no), false))
                .child(Key::new("trust-back", texts.projects_key).quiet().on_click(
                    move |_, _, cx| {
                        back.update(cx, |view, cx| view.back_to_projects(cx)).ok();
                    },
                )),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.card_quiet)
                .child(texts.trust_keys),
        )
        .into_any_element()
}

/// What the Details slab shows of question `number`; `rows` are its change's, made by [`rows`].
pub fn details(
    number: u64,
    details: &Details,
    rows: Arc<[DiffRow]>,
    p: &Palette,
    mono: &SharedString,
) -> AnyElement {
    let texts = t();
    let (title, shown) = match details {
        Details::Change { path, new_file, .. } => {
            let said = if *new_file {
                texts.new_file
            } else {
                texts.change_of
            };
            let title = fill(said, &[("path", path)]);
            let diff = DiffView::new(("ask-diff", number), title.clone(), rows);
            (title, diff.into_any_element())
        }
        Details::Whole { title, text } => {
            let whole = div()
                .text_sm()
                .font_family(mono.clone())
                .text_color(p.ink)
                .child(text.clone());
            let area = ScrollArea::new(("ask-whole", number), title.clone(), whole);
            (title.clone(), area.into_any_element())
        }
    };
    v_flex()
        .size_full()
        .gap(px(CARD_GAP))
        .p(px(CARD_PAD))
        .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
        .child(div().flex_1().min_h_0().child(shown))
        .into_any_element()
}

/// The cells of code a diff of `pieces` has room for in a slab `width` wide, beside its numbers and signs; `advance`
/// is a cell's width.
pub fn code_cells(pieces: &[Piece], width: f32, advance: f32) -> usize {
    let most = pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Line(line) => line.old.max(line.new),
            Piece::Folded(_) => None,
        })
        .max()
        .unwrap_or(0);
    let digits = most.max(1).ilog10() as f32 + 1.;
    let room = width - 2. * (digits * advance + DIFF_NUMBER_PAD) - DIFF_EDGES - 2. * CARD_PAD;
    ((room / advance * ROOM_USED).floor().max(0.) as usize).max(LEAST_CELLS)
}

/// The change's pieces as Schimmer's diff rows, the folds numbered in order. Schimmer's rows do not wrap: a line longer
/// than `cells` goes on in rows of its own without a number, so no end of it lies unseen past the edge.
pub fn rows(pieces: &[Piece], cells: usize) -> Arc<[DiffRow]> {
    let mut folds = 0;
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        match piece {
            Piece::Line(line) => {
                let change = match line.change {
                    diff::Change::Same => Change::Same,
                    diff::Change::Added => Change::Added,
                    diff::Change::Removed => Change::Removed,
                };
                let tab = if line.change == diff::Change::Same {
                    TAB
                } else {
                    TAB_CHANGED
                };
                let mut shown = text::revealed(&line.text.replace('\t', tab));
                match line.end {
                    Some(diff::End::CarriageReturn) => shown.push_str(RETURN_SIGN),
                    Some(diff::End::NoBreak) => {
                        shown.push_str(&format!(" ⟨{}⟩", t().no_break));
                    }
                    None => {}
                }
                for (at, part) in text::pieces(&shown, cells).into_iter().enumerate() {
                    let number = |number: Option<u32>| number.filter(|_| at == 0);
                    out.push(DiffRow::Line(DiffLine::new(
                        change,
                        number(line.old),
                        number(line.new),
                        part,
                    )));
                }
            }
            Piece::Folded(hidden) => {
                // Nothing unfolds it here: it offers no way to.
                let fold = DiffFold::new(folds, u32::try_from(*hidden).unwrap_or(u32::MAX));
                out.push(DiffRow::Fold(fold.ways([])));
                folds += 1;
            }
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glut_app::diff;
    use schimmer::parts::DiffRow;

    use super::{code_cells, rows};

    fn shown(rows: &Arc<[DiffRow]>) -> Vec<(Option<u32>, String)> {
        rows.iter()
            .filter_map(|row| match row {
                DiffRow::Line(line) => Some((line.new, line.text.to_string())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_long_line_goes_on_below_instead_of_past_the_edge() {
        let line = format!("ok();{}evil();\n", " ".repeat(40));
        let pieces = diff::folded(diff::lines(None, &line).expect("small"), diff::CONTEXT);
        let shown = shown(&rows(&pieces, 20));
        assert_eq!(shown.len(), 3);
        assert_eq!(shown[0].0, Some(1));
        assert!(shown[1..].iter().all(|(number, _)| number.is_none()));
        assert!(shown[2].1.ends_with("evil();"), "{shown:?}");
    }

    #[test]
    fn a_change_of_what_draws_as_nothing_is_seen() {
        let lines = diff::lines(Some("\tadmin\n"), "    adm\u{200b}in\n").expect("small");
        let shown: Vec<String> = rows(&diff::folded(lines, diff::CONTEXT), 80)
            .iter()
            .filter_map(|row| match row {
                DiffRow::Line(line) => Some(line.text.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(shown, ["→   admin", "    adm⟨U+200B⟩in"]);
    }

    #[test]
    fn the_code_has_the_room_the_numbers_leave_and_never_none() {
        let pieces = diff::folded(diff::lines(None, "a\n").expect("small"), diff::CONTEXT);
        let wide = code_cells(&pieces, 800., 8.);
        assert!(wide > code_cells(&pieces, 400., 8.) && wide < 100);
        assert_eq!(code_cells(&pieces, 10., 8.), super::LEAST_CELLS);
    }
}
