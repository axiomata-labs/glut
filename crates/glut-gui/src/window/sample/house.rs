//! The sections about what Glut keeps and about Glut itself, with samples.

use chrono::{Duration, Utc};
use glut::clean::{KINDS, Keep, Tally};
use glut_app::clean::{Report, VERSION};
use gpui_kit::*;

use super::super::{GlutWindow, PageKind};
use crate::settings::{Said, sized};
use crate::texts::fill;

/// The pages of this file.
pub(super) const PAGES: [&str; 5] = [
    "storage",
    "storage-done",
    "storage-unread",
    "about",
    "about-newer",
];

pub(super) fn pose(view: &mut GlutWindow, page: &str, cx: &mut Context<GlutWindow>) {
    view.page = PageKind::Settings;
    view.settings.update(cx, |settings, cx| match page {
        "about" | "about-newer" => {
            settings.show_about(cx);
            let newer = (page == "about-newer").then(|| "0.99.0".to_owned());
            settings.know_itself(true, newer, cx);
        }
        "storage-unread" => {
            settings.show_storage(cx);
            let why = "/Users/kim/.glut/clean.json: trailing comma at line 3 column 1";
            settings.know_storage(Err(why.into()), cx);
        }
        _ => {
            settings.show_storage(cx);
            settings.know_storage(Ok((Keep::default(), report(page == "storage-done"))), cx);
            if page == "storage-done" {
                let words = crate::texts::t().storage_freed;
                let words = fill(words, &[("size", &sized(312_000_000))]);
                settings.cleans(Some(Said::Well(words)), cx);
            }
        }
    });
}

/// What an owner of some months has: `clean`, just after a pass.
fn report(clean: bool) -> Report {
    let keep = Keep::default();
    let items = [
        ("snapshots", 840_000_000, 260_000_000),
        ("journals", 0, 0),
        ("sessions", 96_400_000, 4_100_000),
        ("results", 148_000_000, 47_000_000),
        ("lean", 212_000, 0),
        ("images", 31_800_000, 900_000),
        ("documents", 12_400_000, 0),
        ("exports", 420_000, 0),
        ("plugins", 18_600_000, 0),
        ("worktrees", 1_260_000_000, 0),
        ("other", 1_700_000, 0),
    ];
    let items: Vec<Tally> = items
        .into_iter()
        .map(|(kind, bytes, goes)| {
            let days = KINDS.contains(&kind).then(|| keep.days(kind)).flatten();
            let mut tally = Tally::new(kind, days);
            tally.bytes = if clean { bytes - goes } else { bytes };
            tally.freeable_bytes = if clean { 0 } else { goes };
            tally
        })
        .collect();
    let ago = if clean { 0 } else { 26 };
    Report {
        version: VERSION,
        dry_run: true,
        total_bytes: items.iter().map(|item| item.bytes).sum(),
        freeable_bytes: items.iter().map(|item| item.freeable_bytes).sum(),
        last_run: Some(Utc::now() - Duration::hours(ago)),
        items,
    }
}
