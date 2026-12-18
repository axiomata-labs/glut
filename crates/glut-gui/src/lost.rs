//! Bringing the sessions of a moved project to where it lies now (glut-gui S11): the projects' page names the folders
//! that are gone, the sessions' panel the ones that bear its project's name. One click brings them over, Undo puts them
//! back.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use glut_app::moved::{self, Lost, Moved};
use glut_app::{projects, text};
use gpui_kit::*;
use schimmer::parts::{Toast, show_toast};

use crate::panel::grave;
use crate::texts::{fill, t};

/// What is done once sessions were brought over, or back: the lists are read anew.
pub type Then = Rc<dyn Fn(&mut App)>;

/// "9 sessions", in the owner's language.
pub fn counted(sessions: usize) -> String {
    glut_app::texts::t().sessions_count.of(sessions as u64)
}

/// A gone folder as the window names it.
pub fn shown(folder: &Path, home: &Path) -> String {
    text::clean(&projects::shown_path(folder, home))
}

/// Brings the sessions of the gone folder `from` to `to` off the window's thread, and says so with a hint that offers
/// to undo.
pub fn take_over(home: PathBuf, from: PathBuf, to: PathBuf, then: Then, cx: &mut App) {
    let at = home.clone();
    let taken = cx.background_spawn(async move { moved::take_over(&at, &from, &to) });
    cx.spawn(async move |cx| {
        let taken = taken.await;
        cx.update(|cx| {
            match taken {
                Ok(moved) => say(home, moved, &then, cx),
                Err(reason) => grave(not_moved(&reason), cx),
            }
            then(cx);
        });
    })
    .detach();
}

fn say(home: PathBuf, moved: Moved, then: &Then, cx: &mut App) {
    let Moved {
        before,
        open,
        failed,
    } = moved;
    if let Some(reason) = failed {
        grave(not_moved(&reason), cx);
    }
    if open > 0 {
        grave(fill(t().moved_open, &[("count", &counted(open))]), cx);
    }
    if before.is_empty() {
        return;
    }
    let says = fill(t().moved_done, &[("count", &counted(before.len()))]);
    let then = Rc::clone(then);
    let before: Rc<[moved::Before]> = before.into();
    let toast = Toast::new(says, t().dismiss).key(t().undo, move |_, cx| {
        let (home, before, then) = (home.clone(), before.to_vec(), Rc::clone(&then));
        let back = cx.background_spawn(async move { moved::put_back(&home, &before) });
        cx.spawn(async move |cx| {
            let back = back.await;
            cx.update(|cx| {
                if let Err(reason) = back {
                    grave(not_moved(&reason), cx);
                }
                then(cx);
            });
        })
        .detach();
    });
    show_toast(toast, cx);
}

fn not_moved(reason: &str) -> String {
    fill(t().moved_not, &[("reason", &text::clean(reason))])
}

/// The folders the projects' page shows at once, and the others behind a key: a folder is seldom missed whose new place
/// nobody knows.
pub fn parted(lost: &[Lost]) -> (Vec<&Lost>, Vec<&Lost>) {
    lost.iter().partition(|lost| lost.offered.is_some())
}
