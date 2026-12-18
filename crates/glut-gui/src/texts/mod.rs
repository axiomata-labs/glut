//! What the window says, in each of Glut's languages: one constant per language of the one struct [`Texts`], so a
//! text missing in a language does not compile — as the terminal's catalog (`glut_app::texts`), whose texts the
//! window shares where the words are the same. The language is the one `glut::lang` reads now.

mod de;
mod en;
mod es;
mod fr;
mod it;
mod ja;
mod pt;
mod zh;

use glut::lang::Lang;

glut::catalog! {
    /// Every text of the window that the terminal's catalog does not hold.
    pub struct Texts {
        /// The window's title: `{project}` the project's name.
        window_title: &'static str,
        /// The rail's pages.
        page_conversation: &'static str,
        page_sessions: &'static str,
        page_changes: &'static str,
        page_settings: &'static str,
        /// A page that is not built yet.
        later_page: &'static str,
        /// The rail's key back to the projects.
        projects_key: &'static str,
        /// The project picker: its heading and what a project is.
        projects_title: &'static str,
        projects_intro: &'static str,
        /// No project has been worked in yet.
        projects_none: &'static str,
        /// The key that opens the system's folder dialog, and that dialog's button.
        open_folder: &'static str,
        open_folder_prompt: &'static str,
        /// A folder Glut refuses to work in: `{reason}` why.
        folder_refused: &'static str,
        /// The session is being made.
        starting: &'static str,
        /// It could not be made: `{reason}` why.
        start_failed: &'static str,
        /// The conversation's history and its field, for a screen reader and as the field's hint.
        history: &'static str,
        message: &'static str,
        placeholder: &'static str,
        send: &'static str,
        stop: &'static str,
        /// The key that scrolls the history back to its end.
        to_latest: &'static str,
        /// The owner's name over their messages, for a screen reader.
        you: &'static str,
        /// What a screen reader hears while an answer is being written.
        writing: &'static str,
        /// The gate asked about the Keychain or a command outside the sandbox, which the window does not answer yet:
        /// `{what}` what it asked about.
        ask_refused: &'static str,
        /// A server asked for a form; the window shows none yet.
        form_declined: &'static str,
        /// The pill's tips.
        pill_mode: &'static str,
        pill_model: &'static str,
        pill_context: &'static str,
        pill_cost: &'static str,
        pill_branch: &'static str,
        pill_cache_warm: &'static str,
        pill_cache_cold: &'static str,
        pill_rate: &'static str,
        pill_plan: &'static str,
        pill_keychain: &'static str,
        /// The question card's keys: `{keys}` the digits of its scopes ("1" or "1–3").
        ask_keys_scopes: &'static str,
        ask_keys: &'static str,
        /// The Details slab's name, and what it shows of an edit asked about: `{path}` the file.
        details: &'static str,
        change_of: &'static str,
        new_file: &'static str,
        /// The system notification of a question while the window is behind others.
        notify_title: &'static str,
        /// The trust card's question (`{project}` the project's name) and its two answers.
        trust_title: &'static str,
        trust_yes: &'static str,
        trust_no: &'static str,
        /// The keys of a plugin's question: its digits hold from now on, not for the session.
        ask_keys_plugin: &'static str,
        /// The card's word on what Details shows — it may be folded into a drawer —, or that nothing can be shown.
        in_details_change: &'static str,
        in_details: &'static str,
        no_preview: &'static str,
        /// Behind a changed last line without a line break.
        no_break: &'static str,
        /// What trusting means, and the trust card's keys.
        trust_about: &'static str,
        trust_keys: &'static str,
        /// The settings: the section of the window's look, its theme with what the choices are, and their names.
        settings_look: &'static str,
        settings_theme: &'static str,
        settings_theme_about: &'static str,
        theme_papier: &'static str,
        theme_graphit: &'static str,
        theme_system: &'static str,
        /// What the settings do not hold yet.
        settings_later: &'static str,
        /// A setting that could not be kept, so it was not changed: `{reason}` why.
        settings_not_kept: &'static str,
        /// The window's glass, and what it does.
        settings_glass: &'static str,
        settings_glass_about: &'static str,
        /// The menu bar, worded as the system words its own.
        menu_settings: &'static str,
        menu_services: &'static str,
        menu_hide: &'static str,
        menu_quit: &'static str,
        menu_edit: &'static str,
        menu_undo: &'static str,
        menu_redo: &'static str,
        menu_cut: &'static str,
        menu_copy: &'static str,
        menu_paste: &'static str,
        menu_select_all: &'static str,
        menu_view: &'static str,
        menu_window: &'static str,
        menu_close: &'static str,
        menu_minimize: &'static str,
        menu_zoom: &'static str,
        /// A new session: the panel's key and the menu's.
        session_new: &'static str,
        /// The panel's search.
        sessions_search: &'static str,
        /// A project without a session, and a search that finds none.
        sessions_none: &'static str,
        sessions_not_found: &'static str,
        /// The parts of the list.
        part_pinned: &'static str,
        part_today: &'static str,
        part_yesterday: &'static str,
        part_week: &'static str,
        part_older: &'static str,
        /// A session's menu.
        session_rename: &'static str,
        session_pin: &'static str,
        session_unpin: &'static str,
        session_delete: &'static str,
        /// The dialog of a session's name: its title, its field and its keys.
        session_rename_title: &'static str,
        session_name: &'static str,
        rename: &'static str,
        cancel: &'static str,
        /// The hint after a deletion (`{title}` the session's name), its key, and what closes a hint.
        session_deleted: &'static str,
        undo: &'static str,
        dismiss: &'static str,
        /// Why a session is not deleted: its agent works, or it is open elsewhere.
        session_busy_delete: &'static str,
        session_open_delete: &'static str,
        /// How a session stands, under its name and for a screen reader.
        session_working: &'static str,
        session_waiting: &'static str,
        open_in_terminal: &'static str,
        open_in_window: &'static str,
        open_in_editor: &'static str,
        /// A session that could not be opened: `{reason}` why.
        session_not_opened: &'static str,
        /// The question before the window leaves a session whose agent works, and its keys.
        leave_title: &'static str,
        leave_about: &'static str,
        leave_yes: &'static str,
        leave_no: &'static str,
        /// A session that can only be read, why, and the key that goes on with it: its folder is gone, or it is open elsewhere (`{where}` as in the list).
        reading_gone: &'static str,
        reading_gone_key: &'static str,
        reading_elsewhere: &'static str,
        reading_elsewhere_key: &'static str,
        /// The tip of the project's name over its sessions.
        projects_other: &'static str,
        /// The menu bar's first menu after Glut's own, and the item that folds the sessions' panel.
        menu_file: &'static str,
        menu_sessions: &'static str,
        /// The sessions a project's former folder still holds (`{count}` "9 sessions", `{folder}` that folder), and the
        /// key that brings them over.
        moved_from: &'static str,
        moved_from_key: &'static str,
        /// What came of it: `{count}` brought over, `{count}` left as they are open, and `{reason}` why one stayed.
        moved_done: &'static str,
        moved_open: &'static str,
        moved_not: &'static str,
        /// The projects' page: the folders that are gone, and what to do about them.
        lost_title: &'static str,
        lost_about: &'static str,
        /// Each one's keys: to the place Glut found (`{folder}`), or one chosen in the system's dialog, with its key.
        lost_move: &'static str,
        lost_choose: &'static str,
        lost_choose_prompt: &'static str,
        /// The ones Glut found no place for: `{n}` how many.
        lost_more: &'static str,
        lost_less: &'static str,
        /// A gone folder taken off the page, and the hint that offers to undo it (`{name}` its name).
        lost_hide: &'static str,
        lost_hidden: &'static str,
    }
}

/// The texts of `lang`.
pub fn of(lang: Lang) -> &'static Texts {
    match lang {
        Lang::En => &en::TEXTS,
        Lang::De => &de::TEXTS,
        Lang::Fr => &fr::TEXTS,
        Lang::It => &it::TEXTS,
        Lang::Es => &es::TEXTS,
        Lang::Zh => &zh::TEXTS,
        Lang::Ja => &ja::TEXTS,
        Lang::Pt => &pt::TEXTS,
    }
}

/// The texts of the language read now.
pub fn t() -> &'static Texts {
    of(glut::lang::current())
}

/// `text` with its placeholders filled from `values`.
pub fn fill(text: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    glut::lang::fill(text, values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_each_text_with_the_english_placeholders() {
        let english = of(Lang::En).entries();
        for lang in Lang::ALL {
            let found = glut::lang::mismatches(&english, &of(lang).entries());
            assert!(found.is_empty(), "{lang:?}: {found:?}");
        }
    }
}
