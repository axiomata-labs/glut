//! What the window does for itself, over a home of a test's own: no test looks anything up in the network, for only a
//! Glut on its own does.

use std::fs::File;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use glut::Message;
use glut::clean::Keep;
use glut_app::prefs::Prefs;
use glut_app::store::Session;
use gpui_kit::TestAppContext;

use super::PageKind;
use super::card_tests::{Opened, settle};
use super::commands::Question;
use super::house::Clears;
use crate::pictures::Picture;
use crate::settings::{AskedAbout, AskedStorage, Said};

/// A session of `project` kept in `home`, last worked in `days` ago.
fn kept_ago(home: &Path, project: &Path, days: u64) -> PathBuf {
    let mut session = Session::new(project, "p", "m");
    session.title = format!("{days} days old");
    session.conversation = vec![Message::user("hello")];
    let dir = home.join(".glut/sessions");
    std::fs::create_dir_all(&dir).expect("a store");
    let path = dir.join(format!("{}.json", session.id));
    std::fs::write(&path, serde_json::to_string(&session).expect("written")).expect("kept");
    // How old one is its file says.
    let then = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
    let file = File::options().write(true).open(&path).expect("the file");
    file.set_modified(then).expect("aged");
    path
}

impl Opened<'_> {
    fn asks_storage(&mut self, asked: &AskedStorage) {
        self.view
            .update(self.visual, |view, cx| view.asked_of_storage(asked, cx));
        self.visual.run_until_parked();
    }

    /// The terms and what can go, as the page says them; or why there are none.
    fn storage_counted(&mut self) -> Result<(Keep, u64), String> {
        self.view.read_with(self.visual, |view, cx| {
            let counted = view.settings.read(cx).storage();
            counted.expect("counted")
        })
    }

    /// What the owner is asked before sessions go.
    fn clears(&mut self) -> Option<Clears> {
        self.view
            .read_with(self.visual, |view, _| match &view.asking {
                Some(Question::Clears(clears)) => Some(clears.clone()),
                _ => None,
            })
    }

    fn said_of_storage(&mut self) -> Option<Said> {
        self.view.read_with(self.visual, |view, cx| {
            view.settings.read(cx).said_of_storage()
        })
    }

    fn home(&mut self) -> PathBuf {
        self.view
            .read_with(self.visual, |view, _| view.home.clone())
    }

    fn page_shown(&mut self) -> PageKind {
        self.view.read_with(self.visual, |view, _| view.page)
    }
}

#[gpui_kit::test]
fn what_is_past_its_term_goes_by_the_owners_press_and_the_rest_stays(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let home = opened.home();
    let (young, old) = (kept_ago(&home, &home, 20), kept_ago(&home, &home, 120));
    opened.sends("/clean");
    assert_eq!(opened.page_shown(), PageKind::Settings);
    let (keep, goes) = opened.storage_counted().expect("terms");
    assert_eq!(keep, Keep::default());
    assert!(goes > 0, "a session of 120 days is past its 90");
    // A shorter term takes sessions away for good: the owner is asked first, and a no keeps the one of before.
    opened.asks_storage(&AskedStorage::Keep("sessions", 14));
    settle();
    opened.strikes("escape");
    let kept = Keep::load(&home).map(|keep| keep.sessions).ok();
    assert_eq!((kept, opened.clears()), (Some(90), None));
    // Typed, it is asked the same.
    opened.view.update(opened.visual, |view, cx| {
        view.turn_to(PageKind::Conversation, cx);
    });
    opened.sends("/clean keep sessions 14d");
    assert_eq!(opened.page_shown(), PageKind::Settings);
    let asked = Clears::Term {
        days: 14,
        sessions: 2,
    };
    assert_eq!(opened.clears(), Some(asked));
    settle();
    opened.strikes("enter");
    // It is kept for every Glut.
    let (keep, more) = opened.storage_counted().expect("terms");
    assert_eq!(
        (
            keep.sessions,
            Keep::load(&home).map(|keep| keep.sessions).ok()
        ),
        (14, Some(14))
    );
    assert!(
        more > goes && young.exists() && old.exists(),
        "nothing goes before the press"
    );
    // A longer one takes nothing away.
    opened.asks_storage(&AskedStorage::Keep("sessions", 90));
    opened.asks_storage(&AskedStorage::Clean);
    assert!(matches!(
        opened.clears(),
        Some(Clears::Now { sessions: 1, .. })
    ));
    assert!(old.exists(), "not before a yes");
    settle();
    opened.strikes("enter");
    assert!(young.exists() && !old.exists());
    assert!(matches!(opened.said_of_storage(), Some(Said::Well(_))));
    assert_eq!(opened.storage_counted().expect("terms").1, 0);
}

#[gpui_kit::test]
fn a_picture_that_waits_over_the_field_is_not_cleaned_away(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let home = opened.home();
    let kept = |colour: u8| {
        let mut png = Vec::new();
        let one = image::RgbImage::from_pixel(1, 1, image::Rgb([colour, 0, 0]));
        one.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("a picture");
        let image = glut::images::keep(&home, &png, 1).expect("kept");
        let then = SystemTime::now() - Duration::from_secs(3 * 24 * 60 * 60);
        let file = File::options().write(true).open(&image.path);
        file.and_then(|file| file.set_modified(then)).expect("aged");
        image
    };
    let (over, stray) = (kept(1), kept(2));
    let path = over.path.clone();
    opened.view.update(opened.visual, |view, _| {
        view.take_in(vec![Picture {
            id: 1,
            name: None,
            image: over,
            drawn: None,
        }]);
    });
    opened.asks_storage(&AskedStorage::Clean);
    assert!(path.exists() && !stray.path.exists());
}

#[gpui_kit::test]
fn terms_that_do_not_read_stop_every_pass_until_the_owner_sets_them_anew(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let home = opened.home();
    let old = kept_ago(&home, &home, 120);
    std::fs::write(home.join(".glut/clean.json"), "{\"sessions\": 90,}").expect("written");
    opened.sends("/clean now");
    assert!(old.exists(), "never by terms that cannot be read");
    assert!(opened.storage_counted().is_err());
    assert!(matches!(opened.said_of_storage(), Some(Said::Wrong(_))));
    opened.asks_storage(&AskedStorage::Anew);
    assert_eq!(opened.storage_counted().expect("terms").0, Keep::default());
    assert_eq!(opened.said_of_storage(), None);
    // The terminal's words work here too, and one that is none is said.
    opened.asks_storage(&AskedStorage::Storage);
    opened.view.update(opened.visual, |view, cx| {
        view.clean("keep lean 45d", cx).expect("a term");
        assert!(view.clean("keep lean soon", cx).is_err());
        assert!(view.clean("everything", cx).is_err());
    });
    assert_eq!(Keep::load(&home).map(|keep| keep.lean).ok(), Some(45));
}

#[gpui_kit::test]
fn the_look_for_a_newer_glut_is_the_owners_switch(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let home = opened.home();
    let about = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.settings.read(cx).about())
    };
    opened.sends("/news");
    assert_eq!(
        about(&mut opened),
        (true, true),
        "on until the owner says no"
    );
    let asks = |opened: &mut Opened, on| {
        opened.view.update(opened.visual, |view, cx| {
            view.asked_about(&AskedAbout::Look(on), cx);
        });
        opened.visual.run_until_parked();
    };
    asks(&mut opened, false);
    assert_eq!(about(&mut opened), (true, false));
    assert_eq!(Prefs::load(&home).update_check, Some(false));
    opened.view.update(opened.visual, |view, cx| {
        view.update("on", cx).expect("kept");
    });
    opened.visual.run_until_parked();
    assert_eq!(Prefs::load(&home).update_check, Some(true));
    // Settings that cannot be read may say no: nothing is asked by them, and the owner's own word stands.
    std::fs::write(
        home.join(".glut/settings.json"),
        "{\"updateCheck\": false,}",
    )
    .expect("written");
    assert!(glut_app::version::wanted(&home));
    std::fs::remove_file(home.join(".glut/prefs.json")).ok();
    assert!(!glut_app::version::wanted(&home));
}
