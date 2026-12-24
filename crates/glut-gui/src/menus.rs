//! The menu bar and the window's keys, as Lohe has them: ⌘1 to ⌘3 go to the rail's pages, ⌘, to the settings, ⌘N begins
//! a session, ⇧⌘N one in a worktree of its own, ⇧⌘⌫ deletes the one in the window (P4) — ⌘⌫ alone is a field's and a
//! change's own: it takes a line, or a part, back —, ⌘B folds the sessions' panel, ⌥⌘B the overview, ⌘F, ⌘G and ⇧⌘G
//! search the conversation and ⇧⌘F all of them, ⌃⇥ and ⇧⌃⇥ go through the running sessions, ⌘D and ⇧⌘D bring one beside
//! and under the window's own, ⌥⌘ and an arrow go to the neighbour there, ⌘+, ⌘− and ⌘0 size what is read, ⌘W closes
//! the window, ⌘Q quits — either ends the session as the window's own button does. The edit items are gpui-kit's own
//! input actions, so they reach a focused field and do nothing elsewhere.
//!
//! The pages' actions are the app's, not the window's elements': on a page without the input nothing is focused, and
//! an element's action would not be heard.

use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{
    Action, App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, WeakEntity, Window, actions,
};

use crate::overview::Tab;
use crate::texts::t;
use crate::window::{GlutWindow, PageKind, To, Where};

actions!(
    glut,
    [
        GoConversation,
        GoChanges,
        GoPlans,
        GoArena,
        GoSettings,
        NewSession,
        NewTree,
        WriteInEditor,
        OpenProject,
        ReadBlocks,
        TurnSteps,
        TurnThoughts,
        ShowKeys,
        ShowNews,
        CloseSide,
        DeleteSession,
        ToggleSessions,
        ToggleOverview,
        Find,
        FindOlder,
        FindNewer,
        FindSessions,
        NextRunning,
        PreviousRunning,
        SplitBeside,
        SplitUnder,
        StandAlone,
        SideLeft,
        SideRight,
        SideUp,
        SideDown,
        TextLarger,
        TextSmaller,
        TextNormal,
        Hide,
        Quit,
        CloseWindow,
        Minimize,
        Zoom
    ]
);

/// Shows a tab of the overview, or folds it where that one stands.
#[derive(Debug, Clone, PartialEq, Eq, Action)]
#[action(namespace = glut, no_json)]
pub struct ShowTab(pub Tab);

/// The keys of a new session and of the sessions' panel.
pub const NEW_SESSION: &str = if cfg!(target_os = "macos") {
    "cmd-n"
} else {
    "ctrl-n"
};
/// The key of a new session in a worktree of its own.
const NEW_TREE: &str = if cfg!(target_os = "macos") {
    "cmd-shift-n"
} else {
    "ctrl-shift-n"
};
/// The key that opens the message in the owner's editor, and as one reads it on the keyboard.
const WRITE: &str = if cfg!(target_os = "macos") {
    "cmd-shift-e"
} else {
    "alt-e"
};
pub const WRITE_KEYS: &str = if cfg!(target_os = "macos") {
    "⇧⌘E"
} else {
    "Alt+E"
};
/// The key that opens another project.
const OPEN: &str = if cfg!(target_os = "macos") {
    "cmd-o"
} else {
    "ctrl-o"
};
/// The keys of the conversation: read block by block, every step unfolded, every thought. With Ctrl they are vi's
/// elsewhere.
const TALK: [&str; 3] = if cfg!(target_os = "macos") {
    ["cmd-r", "cmd-u", "cmd-t"]
} else {
    ["alt-r", "alt-u", "alt-t"]
};
/// The keys of the overview's tabs, in their order.
const TABS: [&str; 5] = if cfg!(target_os = "macos") {
    [
        "cmd-alt-1",
        "cmd-alt-2",
        "cmd-alt-3",
        "cmd-alt-4",
        "cmd-alt-5",
    ]
} else {
    [
        "ctrl-alt-1",
        "ctrl-alt-2",
        "ctrl-alt-3",
        "ctrl-alt-4",
        "ctrl-alt-5",
    ]
};
/// The key of the section that shows them all, and as one reads it on the keyboard.
const SHEET: &str = if cfg!(target_os = "macos") {
    "cmd-/"
} else {
    "ctrl-/"
};
pub const SHEET_KEYS: &str = if cfg!(target_os = "macos") {
    "⌘/"
} else {
    "Ctrl+/"
};
const DELETE_SESSION: &str = if cfg!(target_os = "macos") {
    "cmd-shift-backspace"
} else {
    "ctrl-shift-delete"
};
const TOGGLE_SESSIONS: &str = if cfg!(target_os = "macos") {
    "cmd-b"
} else {
    "ctrl-b"
};

/// The key of the overview, on the window's other side.
const TOGGLE_OVERVIEW: &str = if cfg!(target_os = "macos") {
    "cmd-alt-b"
} else {
    "ctrl-alt-b"
};

/// The keys of the search in the conversation — on to older places, back to newer ones —, and of the one in all
/// sessions.
const FIND: [&str; 4] = if cfg!(target_os = "macos") {
    ["cmd-f", "cmd-g", "cmd-shift-g", "cmd-shift-f"]
} else {
    ["ctrl-f", "ctrl-g", "ctrl-shift-g", "ctrl-shift-f"]
};

/// The keys to the next running session and the one before, as those of a window's tabs everywhere.
const RUNNING: [&str; 2] = ["ctrl-tab", "ctrl-shift-tab"];

/// The keys that bring another session into sight: beside the window's own, and under it — as terminals have them.
const SPLIT: [&str; 2] = if cfg!(target_os = "macos") {
    ["cmd-d", "cmd-shift-d"]
} else {
    // Ctrl+Alt+D shows the desktop in GNOME.
    ["alt-d", "alt-shift-d"]
};
/// The keys to the neighbour left, right, above and below.
const SIDES: [&str; 4] = if cfg!(target_os = "macos") {
    [
        "cmd-alt-left",
        "cmd-alt-right",
        "cmd-alt-up",
        "cmd-alt-down",
    ]
} else {
    // Every arrow with Ctrl and Alt goes to a workspace there, and with Alt alone through the words of the field.
    ["alt-h", "alt-l", "alt-k", "alt-j"]
};

/// The keys of a larger text: + with ⇧ held, as most keyboards have it, and the key alone.
const TEXT_LARGER: [&str; 2] = if cfg!(target_os = "macos") {
    ["cmd-+", "cmd-="]
} else {
    ["ctrl-+", "ctrl-="]
};
const TEXT_SMALLER: &str = if cfg!(target_os = "macos") {
    "cmd--"
} else {
    "ctrl--"
};
const TEXT_NORMAL: &str = if cfg!(target_os = "macos") {
    "cmd-0"
} else {
    "ctrl-0"
};

/// The keys of [`TextLarger`], [`TextSmaller`] and [`TextNormal`] as one reads them on the keyboard.
pub const TEXT_KEYS: [&str; 3] = if cfg!(target_os = "macos") {
    ["⌘+", "⌘−", "⌘0"]
} else {
    ["Ctrl +", "Ctrl −", "Ctrl 0"]
};

/// The keys to `page`, as a key binding is written.
pub fn keys(page: PageKind) -> &'static str {
    let mac = cfg!(target_os = "macos");
    match page {
        PageKind::Conversation if mac => "cmd-1",
        PageKind::Changes if mac => "cmd-2",
        PageKind::Plans if mac => "cmd-3",
        PageKind::Arena if mac => "cmd-4",
        PageKind::Settings if mac => "cmd-,",
        PageKind::Conversation => "ctrl-1",
        PageKind::Changes => "ctrl-2",
        PageKind::Plans => "ctrl-3",
        PageKind::Arena => "ctrl-4",
        PageKind::Settings => "ctrl-,",
    }
}

/// Binds the keys and what they do in `view`'s window.
pub fn bind(view: &WeakEntity<GlutWindow>, cx: &mut App) {
    let go = |page: PageKind| {
        let view = view.clone();
        move |cx: &mut App| {
            view.update(cx, |view, cx| view.go_page(page, cx)).ok();
        }
    };
    let conversation = go(PageKind::Conversation);
    cx.on_action(move |_: &GoConversation, cx| conversation(cx));
    let changes = go(PageKind::Changes);
    cx.on_action(move |_: &GoChanges, cx| changes(cx));
    let plans = go(PageKind::Plans);
    cx.on_action(move |_: &GoPlans, cx| plans(cx));
    let arena = go(PageKind::Arena);
    cx.on_action(move |_: &GoArena, cx| arena(cx));
    let settings = go(PageKind::Settings);
    cx.on_action(move |_: &GoSettings, cx| settings(cx));
    let window = view.clone();
    cx.on_action(move |_: &NewSession, cx| {
        window.update(cx, |view, cx| view.new_session(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &NewTree, cx| {
        window
            .update(cx, |view, cx| {
                view.new_in_tree(None, String::new(), None, cx)
            })
            .ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &DeleteSession, cx| {
        window.update(cx, |view, cx| view.delete_shown(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &ToggleSessions, cx| {
        window.update(cx, |view, cx| view.toggle_panel(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &ToggleOverview, cx| {
        window.update(cx, |view, cx| view.toggle_overview(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &Find, cx| {
        window.update(cx, |view, cx| view.find(cx)).ok();
    });
    let on = |older: bool| {
        let view = view.clone();
        move |cx: &mut App| {
            view.update(cx, |view, cx| view.find_on(older, cx)).ok();
        }
    };
    let (older, newer) = (on(true), on(false));
    cx.on_action(move |_: &FindOlder, cx| older(cx));
    cx.on_action(move |_: &FindNewer, cx| newer(cx));
    let window = view.clone();
    cx.on_action(move |_: &FindSessions, cx| {
        window.update(cx, |view, cx| view.find_sessions(cx)).ok();
    });
    let to = |forward: bool| {
        let view = view.clone();
        move |cx: &mut App| {
            view.update(cx, |view, cx| view.next_running(forward, cx))
                .ok();
        }
    };
    let (next, previous) = (to(true), to(false));
    cx.on_action(move |_: &NextRunning, cx| next(cx));
    cx.on_action(move |_: &PreviousRunning, cx| previous(cx));
    let split = |way: Where| {
        let view = view.clone();
        move |cx: &mut App| {
            view.update(cx, |view, cx| view.split_key(way, cx)).ok();
        }
    };
    let (beside, under) = (split(Where::Beside), split(Where::Under));
    cx.on_action(move |_: &SplitBeside, cx| beside(cx));
    cx.on_action(move |_: &SplitUnder, cx| under(cx));
    let window = view.clone();
    cx.on_action(move |_: &StandAlone, cx| {
        window.update(cx, |view, cx| view.stand_alone(cx)).ok();
    });
    let side = |to: To| {
        let view = view.clone();
        move |cx: &mut App| {
            view.update(cx, |view, cx| view.go_to_side(to, cx)).ok();
        }
    };
    let [left, right] = [side(To::Left), side(To::Right)];
    cx.on_action(move |_: &SideLeft, cx| left(cx));
    cx.on_action(move |_: &SideRight, cx| right(cx));
    let [up, down] = [side(To::Up), side(To::Down)];
    cx.on_action(move |_: &SideUp, cx| up(cx));
    cx.on_action(move |_: &SideDown, cx| down(cx));
    let window = view.clone();
    cx.on_action(move |_: &WriteInEditor, cx| {
        window.update(cx, |view, cx| view.write_in_editor(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &OpenProject, cx| {
        window.update(cx, |view, cx| view.open_project(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &ReadBlocks, cx| {
        window.update(cx, |view, cx| view.read_blocks(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &TurnSteps, cx| {
        window.update(cx, |view, cx| view.turn_steps(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &TurnThoughts, cx| {
        window.update(cx, |view, cx| view.turn_thoughts(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |ShowTab(tab): &ShowTab, cx| {
        window.update(cx, |view, cx| view.turn_tab(*tab, cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &ShowKeys, cx| {
        window.update(cx, |view, cx| view.show_keys(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &ShowNews, cx| {
        window.update(cx, |view, cx| view.show_about(cx)).ok();
    });
    let window = view.clone();
    cx.on_action(move |_: &CloseSide, cx| {
        window.update(cx, |view, cx| view.close_side(cx)).ok();
    });
    let size = |larger: Option<bool>| {
        let view = view.clone();
        move |cx: &mut App| {
            view.update(cx, |view, cx| view.size_text(larger, cx)).ok();
        }
    };
    let (larger, smaller, normal) = (size(Some(true)), size(Some(false)), size(None));
    cx.on_action(move |_: &TextLarger, cx| larger(cx));
    cx.on_action(move |_: &TextSmaller, cx| smaller(cx));
    cx.on_action(move |_: &TextNormal, cx| normal(cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    let window = view.clone();
    cx.on_action(move |_: &Quit, cx| quit(&window, cx));
    let window = view.clone();
    // As a tab closes before its window: with several sessions in sight the one with the keys goes first.
    cx.on_action(move |_: &CloseWindow, cx| {
        if !window
            .update(cx, |view, cx| view.close_side(cx))
            .unwrap_or(false)
        {
            quit(&window, cx);
        }
    });
    cx.on_action(|_: &Minimize, cx| in_window(|window| window.minimize_window(), cx));
    cx.on_action(|_: &Zoom, cx| in_window(|window| window.zoom_window(), cx));
    bind_keys(cx);
}

/// The keys of the menus' actions.
pub fn bind_keys(cx: &mut App) {
    let tabs = TABS.into_iter().zip(Tab::ALL);
    cx.bind_keys(tabs.map(|(keys, tab)| KeyBinding::new(keys, ShowTab(tab), None)));
    cx.bind_keys([
        KeyBinding::new(keys(PageKind::Conversation), GoConversation, None),
        KeyBinding::new(keys(PageKind::Changes), GoChanges, None),
        KeyBinding::new(keys(PageKind::Plans), GoPlans, None),
        KeyBinding::new(keys(PageKind::Arena), GoArena, None),
        KeyBinding::new(keys(PageKind::Settings), GoSettings, None),
        KeyBinding::new(NEW_SESSION, NewSession, None),
        KeyBinding::new(NEW_TREE, NewTree, None),
        KeyBinding::new(WRITE, WriteInEditor, None),
        KeyBinding::new(OPEN, OpenProject, None),
        KeyBinding::new(TALK[0], ReadBlocks, None),
        KeyBinding::new(TALK[1], TurnSteps, None),
        KeyBinding::new(TALK[2], TurnThoughts, None),
        KeyBinding::new(SHEET, ShowKeys, None),
        KeyBinding::new(DELETE_SESSION, DeleteSession, None),
        KeyBinding::new(TOGGLE_SESSIONS, ToggleSessions, None),
        KeyBinding::new(TOGGLE_OVERVIEW, ToggleOverview, None),
        KeyBinding::new(FIND[0], Find, None),
        KeyBinding::new(FIND[1], FindOlder, None),
        KeyBinding::new(FIND[2], FindNewer, None),
        KeyBinding::new(FIND[3], FindSessions, None),
        KeyBinding::new(RUNNING[0], NextRunning, None),
        KeyBinding::new(RUNNING[1], PreviousRunning, None),
        KeyBinding::new(SPLIT[0], SplitBeside, None),
        KeyBinding::new(SPLIT[1], SplitUnder, None),
        KeyBinding::new(SIDES[0], SideLeft, None),
        KeyBinding::new(SIDES[1], SideRight, None),
        KeyBinding::new(SIDES[2], SideUp, None),
        KeyBinding::new(SIDES[3], SideDown, None),
        KeyBinding::new(TEXT_LARGER[1], TextLarger, None),
        // The one bound last is the one the menu shows.
        KeyBinding::new(TEXT_LARGER[0], TextLarger, None),
        KeyBinding::new(TEXT_SMALLER, TextSmaller, None),
        KeyBinding::new(TEXT_NORMAL, TextNormal, None),
    ]);
    // Elsewhere these are the system's own (Alt+F4) or a field's (Ctrl+W, Ctrl+H).
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-w", CloseWindow, None),
            KeyBinding::new("cmd-m", Minimize, None),
        ]);
    } else {
        cx.bind_keys([KeyBinding::new("alt-w", CloseSide, None)]);
    }
}

/// Out of the app — the window is all of it —, asked first where something would go with it.
fn quit(view: &WeakEntity<GlutWindow>, cx: &mut App) {
    if view.update(cx, |view, cx| view.quit(cx)).is_err() {
        cx.quit();
    }
}

/// Does `act` in the window in front — after the action: while it is heard, its window is held.
fn in_window(act: impl FnOnce(&mut Window) + 'static, cx: &mut App) {
    cx.defer(|cx| {
        if let Some(window) = cx.active_window() {
            window.update(cx, |_, window, _| act(window)).ok();
        }
    });
}

/// Sets the menu bar, in the language read now.
pub fn install(cx: &mut App) {
    let texts = t();
    cx.set_menus([
        Menu::new("Glut").items([
            MenuItem::action(texts.menu_settings, GoSettings),
            MenuItem::separator(),
            MenuItem::os_submenu(texts.menu_services, SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(texts.menu_hide, Hide),
            MenuItem::action(texts.menu_quit, Quit),
        ]),
        Menu::new(texts.menu_file).items([
            MenuItem::action(texts.project_new, OpenProject),
            MenuItem::action(texts.session_new, NewSession),
            MenuItem::action(texts.tree_new, NewTree),
            MenuItem::separator(),
            MenuItem::action(texts.menu_next_running, NextRunning),
            MenuItem::action(texts.menu_previous_running, PreviousRunning),
            MenuItem::separator(),
            MenuItem::action(texts.session_delete, DeleteSession),
        ]),
        Menu::new(texts.menu_edit).items([
            MenuItem::os_action(texts.menu_undo, Undo, OsAction::Undo),
            MenuItem::os_action(texts.menu_redo, Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(texts.menu_cut, Cut, OsAction::Cut),
            MenuItem::os_action(texts.menu_copy, Copy, OsAction::Copy),
            MenuItem::os_action(texts.menu_paste, Paste, OsAction::Paste),
            MenuItem::os_action(texts.menu_select_all, SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action(texts.menu_write, WriteInEditor),
            MenuItem::separator(),
            MenuItem::action(texts.menu_find, Find),
            MenuItem::action(texts.menu_find_older, FindOlder),
            MenuItem::action(texts.menu_find_newer, FindNewer),
            MenuItem::action(texts.menu_find_sessions, FindSessions),
        ]),
        Menu::new(texts.menu_view).items([
            MenuItem::action(texts.page_conversation, GoConversation),
            MenuItem::action(texts.page_changes, GoChanges),
            MenuItem::action(texts.page_plans, GoPlans),
            MenuItem::action(texts.page_arena, GoArena),
            MenuItem::action(texts.page_settings, GoSettings),
            MenuItem::separator(),
            MenuItem::action(texts.menu_sessions, ToggleSessions),
            MenuItem::action(texts.menu_overview, ToggleOverview),
            MenuItem::submenu(
                Menu::new(texts.menu_tabs)
                    .items(Tab::ALL.map(|tab| MenuItem::action(tab.name(texts), ShowTab(tab)))),
            ),
            MenuItem::separator(),
            MenuItem::action(texts.menu_read, ReadBlocks),
            MenuItem::action(texts.menu_steps, TurnSteps),
            MenuItem::action(texts.menu_thoughts, TurnThoughts),
            MenuItem::separator(),
            MenuItem::action(texts.menu_beside, SplitBeside),
            MenuItem::action(texts.menu_under, SplitUnder),
            MenuItem::action(texts.menu_left, SideLeft),
            MenuItem::action(texts.menu_right, SideRight),
            MenuItem::action(texts.menu_up, SideUp),
            MenuItem::action(texts.menu_down, SideDown),
            MenuItem::action(texts.menu_put_away, CloseSide),
            MenuItem::action(texts.menu_alone, StandAlone),
            MenuItem::separator(),
            MenuItem::action(texts.menu_larger, TextLarger),
            MenuItem::action(texts.menu_smaller, TextSmaller),
            MenuItem::action(texts.menu_normal, TextNormal),
        ]),
        Menu::new(texts.menu_window).items([
            MenuItem::action(texts.menu_close, CloseWindow),
            MenuItem::action(texts.menu_minimize, Minimize),
            MenuItem::action(texts.menu_zoom, Zoom),
        ]),
        Menu::new(texts.menu_help).items([
            MenuItem::action(texts.keys_title, ShowKeys),
            MenuItem::action(texts.about_title, ShowNews),
        ]),
    ]);
}
