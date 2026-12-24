//! The vi mode in a real window of GPUI's: what its keys, the mouse and the system's own signs do to the message.

use std::ops::Range;

use glut_app::prefs::Prefs;
use glut_app::tr;
use glut_app::vi::Mode;
use gpui_kit::{
    EntityInputHandler as _, Focusable as _, Modifiers, MouseButton, TestAppContext, px,
};

use super::card_tests::{Opened, scratch};
use crate::settings::AskedWriting;

const MAC: bool = cfg!(target_os = "macos");
const PASTE: &str = if MAC { "cmd-v" } else { "ctrl-v" };

impl Opened<'_> {
    /// The field with the vi mode on, `words` written in it, in Normal mode.
    fn in_vi(&mut self, words: &str) {
        self.view.update(self.visual, |view, cx| {
            view.set_vim(true, cx).expect("kept");
        });
        self.writes(words);
        self.strikes("escape");
        assert_eq!(self.vi(), Some(Mode::Normal));
    }

    fn vi(&mut self) -> Option<Mode> {
        self.view.read_with(self.visual, |view, _| {
            view.vim.as_ref().map(|vim| vim.mode())
        })
    }

    /// Writes `keys` one after the other, `⎋` for Escape.
    fn vi_keys(&mut self, keys: &str) {
        for key in keys.chars() {
            if key == '⎋' {
                self.strikes("escape");
            } else {
                self.visual.simulate_input(&key.to_string());
            }
        }
        self.visual.run_until_parked();
    }

    /// The bytes marked in the field.
    fn marked(&mut self) -> Range<usize> {
        self.view
            .read_with(self.visual, |view, cx| view.input.read(cx).selected_range())
    }
}

#[gpui_kit::test]
fn a_message_is_edited_the_vi_way(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("fix the parser");
    assert_eq!(
        opened.marked(),
        13..14,
        "the cursor stands on the last letter"
    );
    assert!(opened.visual.debug_bounds("pill-vim").is_some());
    opened.vi_keys("bciwlexer");
    assert_eq!(
        (opened.typed().as_str(), opened.vi()),
        ("fix the lexer", Some(Mode::Insert))
    );
    opened.vi_keys("⎋0dw");
    assert_eq!(
        (opened.typed().as_str(), opened.marked()),
        ("the lexer", 0..1)
    );
    opened.vi_keys("u");
    assert_eq!(opened.typed(), "fix the lexer");
    opened.strikes("ctrl-r");
    assert_eq!(opened.typed(), "the lexer");
    // What is marked shows, and the arrows move as the letters do.
    opened.vi_keys("v");
    opened.strikes("right");
    opened.vi_keys("l");
    assert_eq!(
        (opened.marked(), opened.vi()),
        (0..3, Some(Mode::Visual { lines: false }))
    );
    opened.vi_keys("d");
    assert_eq!(
        (opened.typed().as_str(), opened.vi()),
        (" lexer", Some(Mode::Normal))
    );
    // Umlauts are characters like any other.
    opened.vi_keys("ccgrün über⎋bx");
    assert_eq!(opened.typed(), " grün ber", "as far in as before");
}

#[gpui_kit::test]
fn a_command_is_never_typed_and_what_only_types_is_the_fields(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("one two");
    // Signs without a meaning do nothing.
    opened.vi_keys("@#zQ/⎋");
    assert_eq!(opened.typed(), "one two");
    // A new line and a paste come at the cursor and take nothing away.
    opened.vi_keys("0w");
    opened.strikes("shift-enter");
    assert_eq!(opened.typed(), "one \ntwo");
    assert_eq!(opened.vi(), Some(Mode::Normal));
    opened.vi_keys("u");
    opened.writes("one two");
    opened.vi_keys("0w");
    opened.visual.update(|_, cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("and ".into()));
    });
    opened.strikes(PASTE);
    assert_eq!(opened.typed(), "one and two");
    assert_eq!(opened.marked(), 8..9, "on the letter after it");
    // In Insert mode the field writes, and its list of commands comes; not in Normal mode.
    opened.vi_keys("cc/th");
    let suggests = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.suggestions(cx).1.len())
    };
    assert!(suggests(&mut opened) > 0);
    opened.vi_keys("⎋");
    assert_eq!(suggests(&mut opened), 0);
}

#[gpui_kit::test]
fn the_mouse_puts_the_cursor_and_marks(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("one two three");
    let field = opened.visual.debug_bounds("field").expect("the field");
    let at = |opened: &mut Opened, byte: usize| {
        let text = opened.view.read_with(opened.visual, |view, cx| {
            view.input.read(cx).range_to_bounds(&(byte..byte + 1))
        });
        text.expect("in sight").center() - gpui_kit::point(px(1.), px(0.))
    };
    let none = Modifiers::default();
    let on = at(&mut opened, 5);
    assert!(field.contains(&on), "{field:?} {on:?}");
    opened.visual.simulate_click(on, none);
    opened.visual.run_until_parked();
    assert_eq!(opened.marked(), 5..6);
    opened.vi_keys("x");
    assert_eq!(opened.typed(), "one to three");
    let (from, to) = (at(&mut opened, 4), at(&mut opened, 9));
    opened
        .visual
        .simulate_mouse_down(from, MouseButton::Left, none);
    opened
        .visual
        .simulate_mouse_move(to, MouseButton::Left, none);
    opened.visual.simulate_mouse_up(to, MouseButton::Left, none);
    opened.visual.run_until_parked();
    let marked = opened.marked();
    assert!(marked.len() > 1, "{marked:?}");
    let kept: String = {
        let typed = opened.typed();
        format!("{}{}", &typed[..marked.start], &typed[marked.end..])
    };
    opened.vi_keys("d");
    assert_eq!(opened.typed(), kept);
}

#[gpui_kit::test]
fn a_sign_the_system_puts_together_is_a_command(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("  one two");
    // `^` waits for a letter to stand on; with `d` after it both come at once.
    let composes = |opened: &mut Opened, marks: &str, comes: &str| {
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.input.update(cx, |field, cx| {
                field.replace_and_mark_text_in_range(None, marks, None, window, cx);
            });
        });
        opened.visual.run_until_parked();
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.input.update(cx, |field, cx| {
                field.replace_text_in_range(None, comes, window, cx);
            });
        });
        opened.visual.run_until_parked();
    };
    composes(&mut opened, "^", "^");
    assert_eq!(
        (opened.typed().as_str(), opened.marked()),
        ("  one two", 2..3)
    );
    opened.vi_keys("$");
    composes(&mut opened, "^", "^D");
    assert_eq!(opened.typed(), "  ");
    opened.vi_keys("u0w");
    composes(&mut opened, "~", "~");
    assert_eq!(opened.typed(), "  One two");
}

#[gpui_kit::test]
fn a_message_goes_from_normal_mode_and_comes_back_by_k(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("/thinking open");
    opened.strikes("enter");
    assert_eq!(
        (opened.typed().as_str(), opened.vi()),
        ("", Some(Mode::Insert))
    );
    opened.vi_keys("begun⎋k");
    assert_eq!(opened.typed(), "/thinking open");
    opened.vi_keys("j");
    assert_eq!(opened.typed(), "begun");
    // The one before is not brought back by undoing.
    opened.vi_keys("uuu");
    assert_ne!(opened.typed(), "/thinking open");
}

#[gpui_kit::test]
fn the_vi_mode_is_switched_by_word_and_in_the_settings(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let home = opened
        .view
        .read_with(opened.visual, |view, _| view.home.clone());
    let shown = |opened: &mut Opened| {
        opened.view.update(opened.visual, |view, cx| {
            view.settings.update(cx, |page, _| page.show_writing().vim)
        })
    };
    assert_eq!((opened.vi(), shown(&mut opened)), (None, false));
    opened.sends("/vim");
    assert_eq!(
        (opened.vi(), shown(&mut opened)),
        (Some(Mode::Insert), true)
    );
    assert_eq!(Prefs::load(&home).vi, Some(true));
    opened.writes("one");
    opened.strikes("escape");
    opened.view.update(opened.visual, |view, cx| {
        view.asked_of_writing(&AskedWriting::Vim(false), cx);
    });
    opened.visual.run_until_parked();
    assert_eq!((opened.vi(), shown(&mut opened)), (None, false));
    assert_eq!(Prefs::load(&home).vi, Some(false));
    // The letter under the cursor is no longer marked: what is typed takes nothing away.
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.input.focus_handle(cx).focus(window, cx);
    });
    opened.vi_keys("x");
    assert_eq!(opened.typed().len(), 4);
}

/// What `keys` make of `words` in Normal mode; the ones after a `!` are the window's by name.
fn after(cx: &mut TestAppContext, words: &str, keys: &[&'static str]) -> (String, Option<Mode>) {
    let mut opened = Opened::talking(cx);
    opened.in_vi(words);
    for key in keys {
        match key.strip_prefix('!') {
            Some(name) => opened.strikes(name),
            None => opened.vi_keys(key),
        }
    }
    (opened.typed(), opened.vi())
}

#[gpui_kit::test]
fn what_no_vi_command_changed_u_brings_back(cx: &mut TestAppContext) {
    let words = "one two three";
    let mut cases = vec![
        (vec!["0w", "!shift-enter"], "one \ntwo three"),
        (vec!["0w", "!delete"], "one wo three"),
        (vec!["0w", "!backspace", "x"], "onetwo three"),
    ];
    if MAC {
        cases.extend([
            (vec!["0w", "!alt-backspace"], "two three"),
            (vec!["0w", "!alt-delete"], "one  three"),
            (vec!["0w", "!cmd-backspace"], "two three"),
            (vec!["!cmd-a", "!cmd-x"], ""),
        ]);
    }
    for (keys, wanted) in cases {
        let normal = Some(Mode::Normal);
        assert_eq!(after(cx, words, &keys), (wanted.into(), normal), "{keys:?}");
        for undo in ["u", if MAC { "!cmd-z" } else { "!ctrl-z" }] {
            let keys: Vec<_> = keys.iter().copied().chain([undo]).collect();
            assert_eq!(after(cx, words, &keys), (words.into(), normal), "{keys:?}");
        }
    }
    // What the system deletes by itself on a Mac is no command.
    for key in ["!ctrl-d", "!ctrl-k", "!ctrl-u", "!ctrl-w"] {
        assert_eq!(after(cx, words, &["0w", key]).0, words, "{key}");
    }
}

#[gpui_kit::test]
fn the_character_under_the_cursor_is_nothing_to_copy_and_what_is_marked_is(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("one two three");
    let clipboard = |opened: &mut Opened| {
        opened
            .visual
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    };
    let keep = gpui_kit::ClipboardItem::new_string("KEEP".into());
    opened.visual.write_to_clipboard(keep);
    let (copy, cut) = if MAC {
        ("cmd-c", "cmd-x")
    } else {
        ("ctrl-c", "ctrl-x")
    };
    opened.vi_keys("0w");
    opened.strikes(copy);
    opened.strikes(cut);
    assert_eq!(clipboard(&mut opened).as_deref(), Some("KEEP"));
    assert_eq!(
        (opened.typed().as_str(), opened.marked()),
        ("one two three", 4..5)
    );
    opened.vi_keys("ve");
    opened.strikes(copy);
    assert_eq!(clipboard(&mut opened).as_deref(), Some("two"));
    // A paste takes the place of what is marked.
    opened.vi_keys("⎋0ve");
    opened.strikes(PASTE);
    assert_eq!(
        (opened.typed().as_str(), opened.vi()),
        ("two two three", Some(Mode::Normal))
    );
    opened.vi_keys("u");
    assert_eq!(opened.typed(), "one two three");
}

#[gpui_kit::test]
fn what_is_marked_by_other_means_is_visual_mode_at_once(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("one two three");
    opened.strikes(if MAC { "cmd-a" } else { "ctrl-shift-home" });
    assert_eq!(opened.vi(), Some(Mode::Visual { lines: false }));
    opened.vi_keys("d");
    assert_eq!(opened.vi(), Some(Mode::Normal));
    assert!(opened.typed().len() <= 1);
}

#[gpui_kit::test]
fn a_sign_from_the_palette_and_a_spoken_sentence_take_nothing_away(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("one two three");
    opened.vi_keys("0w");
    for (comes, wanted) in [
        ("😀", "one 😀two three"),
        ("and then ", "one 😀and then two three"),
    ] {
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.input.update(cx, |field, cx| {
                field.replace_text_in_range(None, comes, window, cx);
            });
        });
        opened.visual.run_until_parked();
        assert_eq!(
            (opened.typed().as_str(), opened.vi()),
            (wanted, Some(Mode::Normal))
        );
    }
    opened.vi_keys("uu");
    assert_eq!(opened.typed(), "one two three");
}

#[gpui_kit::test]
fn a_command_begun_by_glut_is_written_on_and_not_commanded(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("");
    opened
        .view
        .update(opened.visual, |view, cx| view.write("/theme ".into(), cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.vi(), Some(Mode::Insert));
    opened.vi_keys("dark");
    assert_eq!(opened.typed(), "/theme dark");
}

#[gpui_kit::test]
fn a_character_heard_elsewhere_is_a_command_too(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.wide(0);
    opened.in_vi("one two three");
    opened.vi_keys("0w");
    opened.strikes(if MAC { "alt-cmd-b" } else { "ctrl-alt-b" });
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.overview.focus.focus(window, cx);
    });
    opened.visual.run_until_parked();
    opened.vi_keys("dw");
    assert_eq!(opened.typed(), "one three");
}

#[gpui_kit::test]
fn only_the_message_is_written_the_vi_way(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("one two");
    opened.vi_keys("i");
    opened.strikes(if MAC { "cmd-f" } else { "ctrl-f" });
    opened.vi_keys("ddjk");
    assert_eq!(opened.typed(), "one two");
    let finds = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.finding.is_some())
    };
    // With the keys in the message, Escape is the message's first.
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.input.focus_handle(cx).focus(window, cx);
    });
    opened.strikes("escape");
    assert_eq!(
        (finds(&mut opened), opened.vi()),
        (true, Some(Mode::Normal))
    );
    opened.strikes("escape");
    assert!(!finds(&mut opened));
}

#[gpui_kit::test]
fn escape_leads_out_of_what_is_written_and_then_stops_glut(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("");
    opened.vi_keys("i");
    opened.sends("first");
    let cancel = opened.live(|live| live.cancel.clone().expect("a turn"));
    for keys in ["next⎋", "d⎋", "v⎋"] {
        opened.vi_keys(keys);
        assert!(!cancel.is_cancelled(), "{keys}");
    }
    // ⌃[ is Escape by its other name.
    opened.strikes("ctrl-[");
    assert!(cancel.is_cancelled());
}

#[gpui_kit::test]
fn a_line_of_commands_sends_nothing_and_says_why(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("one two");
    opened.vi_keys(":wq");
    opened.enter();
    assert_eq!(opened.told(), tr!(vim_no_line));
    assert_eq!(opened.typed(), "one two");
    assert!(!opened.live(|live| live.busy()));
}

#[gpui_kit::test]
fn the_session_beside_has_nothing_of_this_one_to_undo(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.splits("").expect("beside");
    let here = opened.shown();
    let there = ids.iter().find(|id| **id != here).expect("another").clone();
    opened.in_vi("a draft of this one");
    opened.vi_keys("dd");
    opened.brings(&there);
    assert_eq!(opened.vi(), Some(Mode::Insert));
    opened.vi_keys("⎋u");
    assert_eq!(opened.typed(), "");
}

#[gpui_kit::test]
fn a_file_dropped_on_what_is_marked_takes_nothing_away(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let folder = scratch("vim-drop");
    let file = folder.join("notes.txt");
    std::fs::write(&file, "x").expect("written");
    for marks in ["0w", "0wve"] {
        opened.in_vi("see this now");
        opened.vi_keys(marks);
        opened.drops(std::slice::from_ref(&file));
        let typed = opened.typed();
        assert!(
            typed.starts_with("see ") && typed.contains("notes.txt"),
            "{typed}"
        );
        assert!(typed.ends_with("this now"), "{typed}");
        opened.vi_keys("u");
        assert_eq!(opened.typed(), "see this now", "{marks}");
    }
}

#[gpui_kit::test]
fn a_sign_written_with_option_is_the_command_it_writes(cx: &mut TestAppContext) {
    if !MAC {
        return;
    }
    let mut opened = Opened::talking(cx);
    opened.in_vi("a {b c} d");
    opened.vi_keys("0di");
    let keystroke = gpui_kit::Keystroke {
        modifiers: Modifiers::alt(),
        key: "8".into(),
        key_char: Some("{".into()),
    };
    opened.visual.simulate_event(gpui_kit::KeyDownEvent {
        keystroke,
        is_held: false,
        prefer_character_input: false,
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "a {} d");
}

#[gpui_kit::test]
fn the_menus_undo_leaves_what_was_begun_first(cx: &mut TestAppContext) {
    let (undo, redo) = if MAC {
        ("cmd-z", "cmd-shift-z")
    } else {
        ("ctrl-z", "ctrl-shift-z")
    };
    let mut opened = Opened::talking(cx);
    opened.in_vi("One Two");
    opened.vi_keys("0x");
    // `u` makes small letters of what is marked, is typed over and put in for one: none of that is an undo.
    for begun in ["vl", "r", "d"] {
        opened.vi_keys(begun);
        opened.strikes(undo);
        assert_eq!(opened.typed(), "One Two", "{begun}");
        assert_eq!(opened.vi(), Some(Mode::Normal), "{begun}");
        opened.strikes(redo);
        assert_eq!(opened.typed(), "ne Two", "{begun}");
    }
    opened.vi_keys("Rzz");
    opened.strikes(undo);
    assert_eq!(opened.typed(), "ne Two");
    assert_eq!(opened.vi(), Some(Mode::Normal));
}

#[gpui_kit::test]
fn what_is_typed_over_goes_on_after_an_arrow_a_line_and_a_paste(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("abcdef");
    opened.vi_keys("0Rx");
    opened.strikes("right");
    assert_eq!(opened.vi(), Some(Mode::Replace));
    opened.vi_keys("y");
    assert_eq!(opened.typed(), "xbydef");
    opened
        .visual
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string("++".into()));
    opened.strikes(PASTE);
    assert_eq!(opened.vi(), Some(Mode::Replace));
    assert_eq!(opened.typed(), "xby++def", "a paste takes nothing away");
    opened.vi_keys("z");
    assert_eq!(opened.typed(), "xby++zef");
    opened.strikes("shift-enter");
    assert_eq!(opened.vi(), Some(Mode::Replace));
    opened.vi_keys("!⎋");
    assert_eq!(opened.typed(), "xby++z\n!f");
}

#[gpui_kit::test]
fn what_is_typed_past_the_end_is_not_typed_over_itself(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.in_vi("abc");
    opened.vi_keys("$Rxyz⎋");
    assert_eq!(opened.typed(), "abxyz");
}
