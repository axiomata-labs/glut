//! The menu bar and the window's keys, as Lohe has them: ⌘1 to ⌘3 go to the rail's pages, ⌘, to the settings, ⌘N
//! begins a session, ⇧⌘N one in a worktree of its own, ⇧⌘⌫ deletes the one in the window (P4) — ⌘⌫ alone is a field's
//! and a change's own: it takes a line, or a part, back —, ⌘B folds the sessions' panel, ⌥⌘B the overview, ⌘F, ⌘G and
//! ⇧⌘G search the conversation and ⇧⌘F all of them, ⌃⇥ and ⇧⌃⇥ go through the running sessions, ⌘+, ⌘− and ⌘0 size what
//! is read, ⌘W closes the window, ⌘Q quits — either ends the session as the window's own button does. The edit items
//! are gpui-kit's own input actions, so they reach a focused field and do nothing elsewhere.
//!
//! The pages' actions are the app's, not the window's elements': on a page without the input nothing is focused, and
//! an element's action would not be heard.

use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{
    App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, WeakEntity, Window, actions,
};

use crate::texts::t;
use crate::window::{GlutWindow, PageKind};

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
        DeleteSession,
        ToggleSessions,
        ToggleOverview,
        Find,
        FindOlder,
        FindNewer,
        FindSessions,
        NextRunning,
        PreviousRunning,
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
            .update(cx, |view, cx| view.new_in_tree(None, cx))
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
    cx.on_action(move |_: &CloseWindow, cx| quit(&window, cx));
    cx.on_action(|_: &Minimize, cx| in_window(|window| window.minimize_window(), cx));
    cx.on_action(|_: &Zoom, cx| in_window(|window| window.zoom_window(), cx));
    cx.bind_keys([
        KeyBinding::new(keys(PageKind::Conversation), GoConversation, None),
        KeyBinding::new(keys(PageKind::Changes), GoChanges, None),
        KeyBinding::new(keys(PageKind::Plans), GoPlans, None),
        KeyBinding::new(keys(PageKind::Arena), GoArena, None),
        KeyBinding::new(keys(PageKind::Settings), GoSettings, None),
        KeyBinding::new(NEW_SESSION, NewSession, None),
        KeyBinding::new(NEW_TREE, NewTree, None),
        KeyBinding::new(DELETE_SESSION, DeleteSession, None),
        KeyBinding::new(TOGGLE_SESSIONS, ToggleSessions, None),
        KeyBinding::new(TOGGLE_OVERVIEW, ToggleOverview, None),
        KeyBinding::new(FIND[0], Find, None),
        KeyBinding::new(FIND[1], FindOlder, None),
        KeyBinding::new(FIND[2], FindNewer, None),
        KeyBinding::new(FIND[3], FindSessions, None),
        KeyBinding::new(RUNNING[0], NextRunning, None),
        KeyBinding::new(RUNNING[1], PreviousRunning, None),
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
    ]);
}
