//! The menu bar and the window's keys, as Lohe has them: ⌘1–⌘3 go to the rail's pages, ⌘, to the settings, ⌘W closes
//! the window, ⌘Q quits — either ends the session as the window's own button does. The edit items are gpui-kit's own
//! input actions, so they reach a focused field and do nothing elsewhere.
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
        GoSessions,
        GoChanges,
        GoSettings,
        Hide,
        Quit,
        CloseWindow,
        Minimize,
        Zoom
    ]
);

/// The keys to `page`, as a key binding is written.
pub fn keys(page: PageKind) -> &'static str {
    let mac = cfg!(target_os = "macos");
    match page {
        PageKind::Conversation if mac => "cmd-1",
        PageKind::Sessions if mac => "cmd-2",
        PageKind::Changes if mac => "cmd-3",
        PageKind::Settings if mac => "cmd-,",
        PageKind::Conversation => "ctrl-1",
        PageKind::Sessions => "ctrl-2",
        PageKind::Changes => "ctrl-3",
        PageKind::Settings => "ctrl-,",
    }
}

/// Binds the keys and what they do in `view`'s window.
pub fn bind(view: &WeakEntity<GlutWindow>, cx: &mut App) {
    let go = |page: PageKind| {
        let view = view.clone();
        move |cx: &mut App| {
            view.update(cx, |view, cx| view.go(page, cx)).ok();
        }
    };
    let conversation = go(PageKind::Conversation);
    cx.on_action(move |_: &GoConversation, cx| conversation(cx));
    let sessions = go(PageKind::Sessions);
    cx.on_action(move |_: &GoSessions, cx| sessions(cx));
    let changes = go(PageKind::Changes);
    cx.on_action(move |_: &GoChanges, cx| changes(cx));
    let settings = go(PageKind::Settings);
    cx.on_action(move |_: &GoSettings, cx| settings(cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &CloseWindow, cx| in_window(Window::remove_window, cx));
    cx.on_action(|_: &Minimize, cx| in_window(|window| window.minimize_window(), cx));
    cx.on_action(|_: &Zoom, cx| in_window(|window| window.zoom_window(), cx));
    cx.bind_keys([
        KeyBinding::new(keys(PageKind::Conversation), GoConversation, None),
        KeyBinding::new(keys(PageKind::Sessions), GoSessions, None),
        KeyBinding::new(keys(PageKind::Changes), GoChanges, None),
        KeyBinding::new(keys(PageKind::Settings), GoSettings, None),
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
        Menu::new(texts.menu_edit).items([
            MenuItem::os_action(texts.menu_undo, Undo, OsAction::Undo),
            MenuItem::os_action(texts.menu_redo, Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(texts.menu_cut, Cut, OsAction::Cut),
            MenuItem::os_action(texts.menu_copy, Copy, OsAction::Copy),
            MenuItem::os_action(texts.menu_paste, Paste, OsAction::Paste),
            MenuItem::os_action(texts.menu_select_all, SelectAll, OsAction::SelectAll),
        ]),
        Menu::new(texts.menu_view).items([
            MenuItem::action(texts.page_conversation, GoConversation),
            MenuItem::action(texts.page_sessions, GoSessions),
            MenuItem::action(texts.page_changes, GoChanges),
            MenuItem::action(texts.page_settings, GoSettings),
        ]),
        Menu::new(texts.menu_window).items([
            MenuItem::action(texts.menu_close, CloseWindow),
            MenuItem::action(texts.menu_minimize, Minimize),
            MenuItem::action(texts.menu_zoom, Zoom),
        ]),
    ]);
}
