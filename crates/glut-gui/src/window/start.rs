//! A session before its first message: where it works, and the keys that help to begin.

use glut_app::{projects, text};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use schimmer::parts::{Card, Divider, grown};
use schimmer::shell::Palette;

use super::{GlutWindow, Stage, project_name};
use crate::blank;
use crate::row::emblem;
use crate::settings;
use crate::talk::Said;

/// The card's width, and the room between its parts, px.
const WIDTH: f32 = 420.;
const GAP: f32 = 12.;
/// The least room of the conversation that holds the whole card, and its head alone, px at 100 %.
const WHOLE: f32 = 330.;
const HEAD: f32 = 110.;
/// What a note of Glut's takes of it, with the room round it, px at 100 %.
const NOTE: f32 = 56.;

impl GlutWindow {
    /// The card, while nothing stands in the conversation yet and there is room for it.
    pub(super) fn start_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Stage::Talking(live) = &self.stage else {
            return None;
        };
        let said = &live.talk.said;
        if !said.iter().all(|said| matches!(said, Said::Note { .. })) {
            return None;
        }
        // What Glut notes by itself stands right over the field: the card keeps clear of it.
        let notes = NOTE * said.len() as f32;
        let room = self.history_height / crate::look::reading_scale(cx) - notes;
        if room < HEAD {
            return None;
        }
        let palette = Palette::of(cx);
        let branch = self.branch.known().map(text::clean);
        let place = text::clean(&projects::shown_path(&live.folder, &self.home));
        let head = h_flex()
            .gap(grown(GAP))
            .child(emblem(IconName::Folder, true, &palette))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.card_ink)
                            .child(project_name(&live.folder)),
                    )
                    .child(
                        h_flex()
                            .gap(grown(GAP))
                            .text_xs()
                            .text_color(palette.card_quiet)
                            .child(div().min_w_0().truncate().child(place))
                            .children(branch.map(|branch| {
                                h_flex()
                                    .flex_none()
                                    .gap(px(4.))
                                    .child(Icon::new(IconName::GitBranch).xsmall())
                                    .child(branch)
                            })),
                    ),
            );
        let mut card = Card::new().child(head);
        if room >= WHOLE {
            card = card
                .child(Divider::new())
                .child(v_flex().w_full().children(settings::first_keys(cx)));
        }
        let card = div()
            .debug_selector(|| "start-card".into())
            .w_full()
            .max_w(grown(WIDTH))
            .child(card);
        Some(
            div()
                .size_full()
                .pb(grown(notes))
                .child(blank::in_the_middle(card))
                .into_any_element(),
        )
    }
}
