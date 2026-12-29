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
        changes_scope: &'static str,
        changes_turn: &'static str,
        changes_session: &'static str,
        changes_since: &'static str,
        changes_step_of: &'static str,
        changes_files: &'static str,
        changes_steps: &'static str,
        changes_step: &'static str,
        changes_step_shown: &'static str,
        changes_new: &'static str,
        changes_gone: &'static str,
        changes_seen: &'static str,
        changes_progress: &'static str,
        changes_back: &'static str,
        changes_back_file: &'static str,
        changes_comment: &'static str,
        changes_yours: &'static str,
        changes_why: &'static str,
        changes_what: &'static str,
        changes_add: &'static str,
        changes_restore: &'static str,
        changes_restore_title: &'static str,
        changes_restore_about: &'static str,
        changes_restore_yes: &'static str,
        changes_told: &'static str,
        changes_send: &'static str,
        changes_send_words: &'static str,
        changes_none: &'static str,
        changes_lost: &'static str,
        changes_more: &'static str,
        changes_back_all: &'static str,
        changes_back_made: &'static str,
        changes_overtaken: &'static str,
        changes_send_short: &'static str,
        files_back: &'static str,
        file_back: &'static str,
        files_undone: &'static str,
        files_undone_since: &'static str,
        files_since: &'static str,
        rewind_own: &'static str,
        quoted: &'static str,
        /// `{words}` in quotation marks.
        rewind_before: &'static str,
        rewind_both: &'static str,
        rewind_both_about: &'static str,
        rewind_talk: &'static str,
        rewind_talk_about: &'static str,
        rewind_files: &'static str,
        rewind_files_about: &'static str,
        rewind_new: &'static str,
        rewind_new_about: &'static str,
        branch_about: &'static str,
        changes_same: &'static str,
        changes_no_session: &'static str,
        changes_no_snapshots: &'static str,
        changes_failed: &'static str,
        changes_reading: &'static str,
        changes_cut: &'static str,
        changes_next: &'static str,
        changes_previous: &'static str,
        changes_of: &'static str,
        changes_lines: &'static str,
        changes_line: &'static str,
        /// The rail's key back to the projects.
        projects_key: &'static str,
        /// The system's folder dialog's button for a new project.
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
        /// The kinds of steps Glut takes, over what each works on: a file read, a folder listed, a file changed, a file
        /// written, a command run, a search, a page fetched, a subagent.
        step_read: &'static str,
        step_list: &'static str,
        step_edit: &'static str,
        step_write: &'static str,
        step_run: &'static str,
        step_search: &'static str,
        step_fetch: &'static str,
        step_agent: &'static str,
        /// How a step stands, for a screen reader and where it went wrong.
        step_running: &'static str,
        step_done: &'static str,
        step_failed: &'static str,
        step_refused: &'static str,
        /// Secrets Glut hid in what a step gave back: `{n}` how many.
        step_hidden: &'static str,
        /// The model's thinking: while it grows, and once it is complete.
        thinking_now: &'static str,
        thought: &'static str,
        /// The task list: `{done}` of `{all}` are done.
        tasks: &'static str,
        /// More kinds of steps: a plan offered, a script run, a skill read, a name looked up in the code, the project's
        /// memory, a command ended.
        step_plan: &'static str,
        step_script: &'static str,
        step_skill: &'static str,
        step_lookup: &'static str,
        /// What a question about a connection a command makes is about.
        step_connect: &'static str,
        step_memory: &'static str,
        step_stop: &'static str,
        /// A host a command was kept from: `{host}`.
        step_blocked: &'static str,
        /// Under a result that shows only its beginning until the turn ends.
        step_cut: &'static str,
        /// In a subagent's step of a kept session, whose own steps are not kept.
        step_not_kept: &'static str,
        /// How many steps a subagent took: `{n}`.
        step_count: &'static str,
        /// The tokens come down so far: `{n}`.
        live_tokens: &'static str,
        /// A task not begun yet, for a screen reader.
        task_open: &'static str,
        /// What a key that copies says for a moment after.
        copied: &'static str,
        /// On a card too low to show its question whole: nothing but no is taken until it was read to its end.
        ask_scroll: &'static str,
        /// On the card of a command that would run outside the sandbox: what it is, and what that means.
        ask_bare: &'static str,
        ask_bare_about: &'static str,
        /// On the card of a command that would run with the Keychain open.
        ask_keys_open: &'static str,
        ask_keys_open_about: &'static str,
        /// The card of a plan: where it stands, the field for what goes back with it, its keys (`{mode}` the mode it is
        /// carried out in) and which of the keyboard's answer it (`{keys}` the digits of the other modes).
        plan_in_details: &'static str,
        plan_note: &'static str,
        plan_build: &'static str,
        plan_back: &'static str,
        plan_keys: &'static str,
        /// The card of a server's form or page: who gets the answer (`{server}`), its keys, which of the keyboard's
        /// answer it, and that it is to be read first.
        form_about: &'static str,
        form_send: &'static str,
        form_decline: &'static str,
        form_keys: &'static str,
        form_scroll: &'static str,
        /// Of a page whose address is not encrypted.
        page_bare: &'static str,
        page_bare_about: &'static str,
        page_open: &'static str,
        page_keys: &'static str,
        /// The card that asks for the model of an agent or a skill: its question, its field to search with, how many
        /// more there are (`{n}`), that none fits, the key for none, and the keyboard's keys.
        model_ask: &'static str,
        model_search: &'static str,
        model_more: &'static str,
        model_unknown: &'static str,
        model_none: &'static str,
        model_skip: &'static str,
        model_keys: &'static str,
        /// A step or a question that renames a symbol across the project.
        step_rename: &'static str,
        /// Under a text of which no more than its beginning is kept.
        step_head_only: &'static str,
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
        pill_limit: &'static str,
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
        /// What stands under the card until Details was read as far as a yes covers it.
        details_scroll: &'static str,
        /// The change stands on the card itself.
        change_here: &'static str,
        /// A link of the model's, clicked: its whole address is asked about.
        link_title: &'static str,
        link_open: &'static str,
        link_stay: &'static str,
        link_not_web: &'static str,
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
        /// The key that allows once, where there is no room for the terminal's words.
        allow_short: &'static str,
        /// The window's own settings cannot be read, `{reason}` why; the key that sets them aside, and `{path}` where
        /// they lie then.
        look_unreadable: &'static str,
        look_unreadable_about: &'static str,
        look_anew: &'static str,
        look_aside: &'static str,
        /// The typeface `{name}` the owner chose is not there.
        font_missing: &'static str,
        /// The size chosen is more than the window holds, which is `{size}` percent.
        size_too_large: &'static str,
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
        /// The question before the app quits, and its key: an agent works, or something written was never sent.
        quit_title: &'static str,
        quit_busy: &'static str,
        quit_unsent: &'static str,
        quit_yes: &'static str,
        /// A session that can only be read, why, and the key that goes on with it: its folder is gone, or it is open
        /// elsewhere (`{where}` as in the list).
        reading_gone: &'static str,
        reading_gone_key: &'static str,
        /// A session whose project's main folder is gone too: it can only be read.
        reading_project_gone: &'static str,
        reading_elsewhere: &'static str,
        reading_elsewhere_key: &'static str,
        /// The menu bar's first menu after Glut's own, and the item that folds the sessions' panel.
        menu_file: &'static str,
        menu_sessions: &'static str,
        /// A project whose folder is gone, quietly under its name: its sessions can be read, none goes on.
        lost_title: &'static str,
        /// Where no project is open: the conversation's line.
        projects_choose: &'static str,
        /// The panel's key for a new project, by the system's folder dialog.
        project_new: &'static str,
        /// A project's menu: its folder shown by the system — macOS's Finder, or another system's file manager —, and
        /// off the list.
        project_reveal: &'static str,
        project_reveal_files: &'static str,
        project_hide: &'static str,
        /// The hint after a project went off the list, which offers to undo it (`{name}` its name).
        project_hidden: &'static str,
        /// The part of the list before this week.
        part_last_week: &'static str,
        /// The months' names, January first, by commas; and a month's part: `{month}` its name, `{year}` its year.
        months: &'static str,
        month_year: &'static str,
        /// A part's deletion (`{count}` "12 sessions"): its menu's item, the question and what it says.
        group_delete: &'static str,
        group_delete_title: &'static str,
        group_delete_about: &'static str,
        /// The hint after a part's deletion, `{count}` how many.
        sessions_deleted: &'static str,
        /// The names over the list `/help` shows and over the session's skills in it, and what only the terminal has
        /// yet (`{names}`).
        commands_title: &'static str,
        commands_skills: &'static str,
        commands_elsewhere: &'static str,
        /// A command the window does not have yet.
        command_elsewhere: &'static str,
        /// The field's list of what fits while a command or a file is written, for a screen reader.
        suggestions: &'static str,
        /// The field's keys while Glut works: into the turn under way, or after it.
        interject: &'static str,
        queue: &'static str,
        /// The messages that wait until Glut is done, and the keys of one.
        queued: &'static str,
        take_back: &'static str,
        queue_drop: &'static str,
        /// Under a message sent while Glut works, until the model reads it.
        on_the_way: &'static str,
        /// What Glut does itself, over the field.
        work_compacting: &'static str,
        work_handing_off: &'static str,
        work_switching: &'static str,
        work_restoring: &'static str,
        /// Glut looks at what was built for the owner's goal.
        work_looking: &'static str,
        rewind_here: &'static str,
        rewind_go: &'static str,
        rewind_fork: &'static str,
        /// The entry of a list that is in use, for a screen reader.
        in_use: &'static str,
        /// The models whose name holds `{words}`; and under a list of models, how to reach the rest.
        models_found: &'static str,
        models_foot: &'static str,
        /// The name over the list of providers.
        providers_title: &'static str,
        /// Under the list of providers: where another is set up, and its key.
        providers_foot: &'static str,
        /// The names over the lists of projects, of languages and of what a search found.
        projects_title: &'static str,
        languages_title: &'static str,
        search_found: &'static str,
        search_none: &'static str,
        /// A theme there is none of.
        theme_unknown: &'static str,
        /// How the model's thinking stands in the conversation: its name, and the three ways.
        thinking_title: &'static str,
        thinking_off: &'static str,
        thinking_folded: &'static str,
        thinking_open: &'static str,
        /// The handoff between two sessions: its name, and its two commands.
        handoff_title: &'static str,
        handoff_write_about: &'static str,
        handoff_read_about: &'static str,
        /// What the system tells while the window is behind others: its name, the three ways, and from when on a turn's
        /// end counts.
        notify_heading: &'static str,
        notify_on_about: &'static str,
        notify_asks_about: &'static str,
        notify_off_about: &'static str,
        notify_foot: &'static str,
        notify_unknown: &'static str,
        /// `/init` where the folder's guide is a CLAUDE.md (`{name}`), and its keys.
        init_title: &'static str,
        init_about: &'static str,
        init_yes: &'static str,
        init_no: &'static str,
        /// A message of the owner's with what looks like a secret (`{kinds}` of which kinds), and its keys.
        secrets_title: &'static str,
        secrets_about: &'static str,
        secrets_masked: &'static str,
        secrets_as_is: &'static str,
        secrets_back: &'static str,
        /// Over the messages that wait after a stop or a failure, and the key that sends them on.
        queue_held: &'static str,
        /// The same in a small window, and where a list stands there to pick from.
        queue_held_short: &'static str,
        queue_held_pick: &'static str,
        queue_go: &'static str,
        /// Over the field, where Glut ended a turn before the model was done; beside it stands `go_on`.
        stopped_says: &'static str,
        /// The same where the session's budget is spent, and the button that begins `/budget` in the field.
        stopped_spent: &'static str,
        stopped_raise: &'static str,
        /// More files than `@` finds: `{n}` how many it does.
        files_more: &'static str,
        /// The two cards of the typefaces: the interface, and what is read and written.
        settings_interface: &'static str,
        settings_reading: &'static str,
        /// A typeface and a size, and what each is for.
        settings_font: &'static str,
        settings_font_about: &'static str,
        settings_size: &'static str,
        settings_reading_font_about: &'static str,
        /// `{larger}`, `{smaller}`, `{normal}`: the keys that size it.
        settings_reading_size_about: &'static str,
        settings_code_font: &'static str,
        settings_code_font_about: &'static str,
        /// No choice of the owner’s: `{name}` is the typeface Glut brings.
        font_standard: &'static str,
        size_normal: &'static str,
        as_interface: &'static str,
        /// What the choices look like: its name, and Markdown with a word in bold and one of code.
        settings_sample: &'static str,
        settings_sample_words: &'static str,
        /// The menu’s items that size what is read.
        find_title: &'static str,
        /// Which place the owner is at: `{at}` of `{count}`.
        find_count: &'static str,
        find_none: &'static str,
        find_older: &'static str,
        find_newer: &'static str,
        find_close: &'static str,
        menu_find: &'static str,
        menu_find_older: &'static str,
        menu_find_newer: &'static str,
        menu_find_sessions: &'static str,
        menu_larger: &'static str,
        menu_smaller: &'static str,
        menu_normal: &'static str,
        /// The key that adds pictures and files to a message.
        attach: &'static str,
        /// A picture of the conversation: {n}, by which the model knows it.
        picture: &'static str,
        /// A picture from the clipboard, which has no name.
        picture_pasted: &'static str,
        /// A code block a plugin draws, large over the window.
        drawing: &'static str,
        drawing_gone: &'static str,
        own_still_runs: &'static str,
        queue_held_own: &'static str,
        pictures_more: &'static str,
        pictures_rest: &'static str,
        /// Stands where a picture is still being read.
        picture_reading: &'static str,
        /// Takes a picture out of the message.
        picture_remove: &'static str,
        /// In place of a picture whose file is gone: {n}.
        picture_gone: &'static str,
        /// The key that opens a picture shown large in the system's own viewer.
        picture_elsewhere: &'static str,
        /// The key that opens the room to draw on a picture shown large.
        picture_draw: &'static str,
        /// What a picture is called with what the owner drew on it: {name}. In the owner's words, for the model reads it.
        picture_marked: &'static str,
        picture_unkept: &'static str,
        /// The room to draw on a picture: its tools and colours, and how it ends.
        marks_tools: &'static str,
        marks_pen: &'static str,
        marks_arrow: &'static str,
        marks_rectangle: &'static str,
        marks_text: &'static str,
        marks_write: &'static str,
        marks_colours: &'static str,
        marks_red: &'static str,
        marks_yellow: &'static str,
        marks_green: &'static str,
        marks_blue: &'static str,
        marks_clear: &'static str,
        marks_done: &'static str,
        /// The picture with what was drawn could not be made: {name}, {reason}.
        marks_unpainted: &'static str,
        /// Before what was drawn is lost.
        marks_drop_title: &'static str,
        marks_drop_about: &'static str,
        marks_drop: &'static str,
        marks_drop_no: &'static str,
        /// How many pictures go with a waiting message: {n}.
        queue_pictures: &'static str,
        /// What a command the owner ran themselves is called among the steps.
        step_own: &'static str,
        /// Over the field while a `!` command stands there.
        own_for_glut: &'static str,
        /// Over the field while a `!!` command stands there.
        own_alone: &'static str,
        /// The key that stops the owner's own command.
        own_stop: &'static str,
        /// What stands as the output of one they stopped.
        own_stopped: &'static str,
        /// Asked before quitting while a command of the owner's own runs.
        quit_own: &'static str,
        /// The same where the environment holds the key: `{name}` the variable, `{host}`.
        key_about_env: &'static str,
        /// The providers, their keys and sign-ins, and the models.
        again: &'static str,
        close: &'static str,
        go_on: &'static str,
        endpoint_about: &'static str,
        endpoint_name: &'static str,
        endpoint_address: &'static str,
        endpoint_no_name: &'static str,
        endpoint_no_address: &'static str,
        endpoint_change: &'static str,
        /// The title over an endpoint's new address: `{name}`.
        endpoint_change_of: &'static str,
        /// A provider's model was chosen while a session is open: `{model}`.
        model_for_new: &'static str,
        /// The same of a provider that is not the default: `{name}`, `{model}`.
        model_for_one: &'static str,
        endpoint_taken: &'static str,
        first_openrouter: &'static str,
        first_ollama: &'static str,
        key_title: &'static str,
        key_field: &'static str,
        key_show: &'static str,
        key_hide: &'static str,
        key_about: &'static str,
        key_about_optional: &'static str,
        provider_asked: &'static str,
        key_check: &'static str,
        key_checking: &'static str,
        key_refused: &'static str,
        provider_silent: &'static str,
        key_anyway: &'static str,
        provider_anyway: &'static str,
        key_by_sign_in: &'static str,
        key_give: &'static str,
        key_change: &'static str,
        key_from_env: &'static str,
        key_kept: &'static str,
        key_missing: &'static str,
        key_not_needed: &'static str,
        key_unreadable: &'static str,
        signed_in_as: &'static str,
        signed_in: &'static str,
        signed_out: &'static str,
        login_unknown: &'static str,
        model_choose: &'static str,
        model_choose_for: &'static str,
        model_barred: &'static str,
        model_written: &'static str,
        models_order: &'static str,
        models_free: &'static str,
        models_all: &'static str,
        models_none: &'static str,
        models_reading: &'static str,
        models_unlisted: &'static str,
        provider_add: &'static str,
        provider_add_about: &'static str,
        provider_more: &'static str,
        provider_search: &'static str,
        provider_own: &'static str,
        provider_own_about: &'static str,
        provider_default: &'static str,
        provider_make_default: &'static str,
        provider_menu: &'static str,
        provider_no_model: &'static str,
        provider_test: &'static str,
        provider_trying: &'static str,
        provider_answers: &'static str,
        provider_take: &'static str,
        provider_remove: &'static str,
        provider_remove_title: &'static str,
        provider_remove_about: &'static str,
        providers_no_default: &'static str,
        providers_unread: &'static str,
        setup_title: &'static str,
        setup_about: &'static str,
        setup_default: &'static str,
        setup_no_key: &'static str,
        setup_signed_out: &'static str,
        setup_no_model: &'static str,
        setup_model_about: &'static str,
        setup_others: &'static str,
        setup_others_about: &'static str,
        setup_others_key: &'static str,
        sign_in: &'static str,
        sign_in_title: &'static str,
        sign_in_prepares: &'static str,
        sign_in_about: &'static str,
        sign_in_open: &'static str,
        sign_in_open_again: &'static str,
        sign_in_waits: &'static str,
        sign_in_paste: &'static str,
        sign_in_pasted: &'static str,
        sign_in_ended: &'static str,
        sign_out: &'static str,
        sign_out_title: &'static str,
        sign_out_about: &'static str,
        /// The overview beside the conversation: its name, and in the menu.
        overview: &'static str,
        menu_overview: &'static str,
        /// Its tabs beside the plan.
        overview_todos: &'static str,
        overview_agents: &'static str,
        overview_gate: &'static str,
        overview_usage: &'static str,
        /// A long list shown whole, `{n}` in it, and short again.
        show_all: &'static str,
        show_fewer: &'static str,
        /// Where Glut sums up the conversation by itself: `{at}` tokens.
        usage_compacts_at: &'static str,
        usage_compacts_asked: &'static str,
        usage_window_unknown: &'static str,
        /// Where the size of the model's window comes from: `{source}`.
        usage_window_from: &'static str,
        /// What the session used: the terms of its numbers.
        usage_read: &'static str,
        usage_cached: &'static str,
        usage_written: &'static str,
        usage_cost: &'static str,
        usage_no_price: &'static str,
        usage_effort: &'static str,
        usage_budget: &'static str,
        /// The session's own limit (`/budget`), as `usage_budget` is each turn's.
        usage_limit: &'static str,
        /// What Glut spared the model by keeping command output short.
        usage_spared: &'static str,
        usage_spared_here: &'static str,
        usage_month: &'static str,
        usage_spared_ever: &'static str,
        /// `{n}` characters.
        usage_chars: &'static str,
        usage_turns: &'static str,
        /// A turn's number, what it read and wrote, and what it took.
        usage_turn: &'static str,
        usage_in_out: &'static str,
        usage_calls: &'static str,
        /// How long the model took to its first word: `{secs}` seconds.
        usage_first: &'static str,
        usage_none: &'static str,
        usage_since: &'static str,
        /// How the session is guarded: the terms and what they say.
        guard_mode: &'static str,
        guard_sandbox: &'static str,
        guard_on: &'static str,
        guard_off: &'static str,
        guard_none: &'static str,
        /// What the turn was refused against what ends it.
        guard_refused: &'static str,
        guard_same: &'static str,
        guard_of: &'static str,
        guard_ends: &'static str,
        guard_always: &'static str,
        guard_always_none: &'static str,
        guard_take_back: &'static str,
        guard_rules: &'static str,
        guard_rules_none: &'static str,
        /// What a rule says.
        rule_allow: &'static str,
        rule_ask: &'static str,
        rule_deny: &'static str,
        guard_hosts_none: &'static str,
        guard_judged: &'static str,
        guard_judged_none: &'static str,
        /// How a step was judged.
        judged_allowed: &'static str,
        judged_you_allowed: &'static str,
        judged_you_refused: &'static str,
        /// How many to-dos are open and done.
        todos_count: &'static str,
        todo_new: &'static str,
        todos_open_file: &'static str,
        todos_drop: &'static str,
        todos_drop_about: &'static str,
        /// The done ones folded into one row: `{n}` of them.
        todos_done: &'static str,
        todos_empty: &'static str,
        todos_no_file: &'static str,
        plan_none: &'static str,
        tasks_none: &'static str,
        agents_none: &'static str,
        agents_all: &'static str,
        agent_stop: &'static str,
        /// A key on the page of a subagent that is done: it goes on as a session of its own.
        agent_go_on: &'static str,
        /// Over the agents while some work beside the turns: stops every one of them.
        agents_stop: &'static str,
        /// Behind how many agents work beside the turns, over the field: turns to them.
        subagents_show: &'static str,
        /// The owner is asked whether something goes that has subagents at work: `{who}` names them, and how many
        /// answers nobody read yet.
        ends_subagents: &'static str,
        /// Over the part of what a step was called with that holds the words looked for.
        step_called: &'static str,
        /// The search in the conversation, begun by a session's hit that it does not show: Glut's own notes, or what
        /// was cut.
        find_unseen: &'static str,
        /// As `quit_busy`, for several sessions at work: `{n}` of them.
        quit_busy_many: &'static str,
        /// How a session stands that ended while the window showed another.
        session_done: &'static str,
        session_failed: &'static str,
        /// Calls off what a session does, in its menu.
        session_stop: &'static str,
        /// A session the window does not show asks something: `{name}` it. And the key that goes there.
        behind_asks: &'static str,
        behind_look: &'static str,
        /// The pill, of the sessions that go on behind the window's: `{n}` of them.
        behind_count: &'static str,
        /// `/show`: what runs behind the window, that nothing does, and that none is called `{name}`.
        behind_title: &'static str,
        behind_none: &'static str,
        behind_unknown: &'static str,
        /// `/bg` with nothing to do, and with a command.
        behind_usage: &'static str,
        behind_no_command: &'static str,
        /// The session `{name}` began behind the window.
        behind_begun: &'static str,
        /// The next running session, and the one before.
        menu_next_running: &'static str,
        menu_previous_running: &'static str,
        /// What `/bg`, `/show` and `/close` do here, where that is another thing than in the terminal.
        about_bg: &'static str,
        about_show: &'static str,
        about_close: &'static str,
        /// The context of a session opened again: how full it is only the model's next answer tells.
        usage_unknown_yet: &'static str,
        /// Of a turn: `{n}` calls of tools.
        usage_tool_calls: &'static str,
        /// Over the overview, where it hides the conversation and the owner writes a to-do: a question waits behind it.
        overview_asked: &'static str,
        /// A file beside the conversation: the key that shows it, the one that hands it on, the lines that are meant.
        file_show: &'static str,
        /// The search in the file.
        file_find: &'static str,
        file_in_editor: &'static str,
        file_line: &'static str,
        file_lines: &'static str,
        file_empty: &'static str,
        /// It went while it was open; and why one is not shown.
        file_was: &'static str,
        file_missing: &'static str,
        file_outside: &'static str,
        file_no_text: &'static str,
        file_large: &'static str,
        /// Several sessions behind the window wait for the owner: `{n}` how many.
        behind_ask: &'static str,
        /// `/close` ended the session `{name}`.
        behind_closed: &'static str,
        /// The session for `/bg` could not be made, and the one it was written in is gone: `{reason}` why.
        behind_failed: &'static str,
        /// `/bg` was written as the terminal takes it.
        behind_no_place: &'static str,
        /// A session is to end that would take something with it: `{name}` its name.
        close_title: &'static str,
        close_works: &'static str,
        close_waits: &'static str,
        close_yes: &'static str,
        /// `{n}` agents work behind the window already, and the owner begins one more.
        more_title: &'static str,
        more_about: &'static str,
        more_yes: &'static str,
        /// How a session stands that is still being made.
        session_begins: &'static str,
        session_waits_delete: &'static str,
        /// What another agent wrote, over its text after its name: a message, a request, an answer, the owner's own
        /// words from another window, Glut's word.
        letter_message: &'static str,
        letter_request: &'static str,
        letter_answer: &'static str,
        letter_yours: &'static str,
        letter_notice: &'static str,
        /// An agent whose session is gone.
        letter_another: &'static str,
        /// A message of another agent that waits for the owner: `{name}` whose it is.
        letter_title: &'static str,
        letter_in: &'static str,
        letter_drop: &'static str,
        letter_keys: &'static str,
        /// The system says so where the owner looks elsewhere.
        letter_waits: &'static str,
        /// Why it waits.
        letter_wider_now: &'static str,
        letter_often: &'static str,
        letter_answers: &'static str,
        /// `{name}` works in the mode `{theirs}`, this session in `{ours}`.
        letter_mode: &'static str,
        /// The owner discarded a message of `{name}`.
        letter_dropped: &'static str,
        /// A hook of the owner's refused a message of `{name}`: `{reason}` why.
        letter_refused: &'static str,
        /// How a session stands whose agent has done its turn and left a command running.
        session_job: &'static str,
        /// What goes with a session that ends, one paragraph each: a command the agent left running.
        close_job: &'static str,
        /// What the owner began to write on its changes.
        close_notes: &'static str,
        /// Nothing goes with it.
        close_rests: &'static str,
        quit_job: &'static str,
        /// Why a session is not deleted: a command of its agent's runs in it.
        session_job_delete: &'static str,
        /// Something the owner wrote on its changes was not sent.
        session_notes_delete: &'static str,
        /// What the commands do that are about another thing here than in the terminal.
        about_send: &'static str,
        about_role: &'static str,
        about_sessions: &'static str,
        about_name: &'static str,
        /// What a letter is: a plan the owner handed over.
        letter_plan: &'static str,
        /// How a session stands that has nothing to do.
        session_rests: &'static str,
        /// `/send`.
        send_usage: &'static str,
        send_title: &'static str,
        /// The groups of the list: the sessions of this window, and those of others.
        send_here: &'static str,
        send_windows: &'static str,
        send_alone: &'static str,
        /// `{name}` is what the owner wrote.
        send_unknown: &'static str,
        send_which: &'static str,
        send_no_plan: &'static str,
        /// What became of it; `{name}` is the session it went to.
        sent_now: &'static str,
        sent_later: &'static str,
        sent_waits: &'static str,
        /// `/role`.
        role_title: &'static str,
        /// `{name}` the role, `{about}` where it comes from and its tools.
        role_plays: &'static str,
        role_none: &'static str,
        /// `/sessions`.
        windows_title: &'static str,
        /// The role the session plays.
        pill_role: &'static str,
        crew_said: &'static str,
        /// Over the field in a session shown for its question alone: where the answer leads, `{name}`; the key that goes
        /// back now, and the one that stays.
        visit_back: &'static str,
        visit_now: &'static str,
        visit_stay: &'static str,
        /// The key at another session: a message to it. `{name}` is what it is called.
        crew_write: &'static str,
        /// What an agent says it works on, in its own words.
        crew_doing: &'static str,
        /// What went between two agents, beside a message, a request and an answer.
        crew_unanswered: &'static str,
        crew_overlap: &'static str,
        crew_arrived: &'static str,
        crew_left: &'static str,
        /// The helpers a session leads end with it.
        close_helpers: &'static str,
        /// A helper worked in a copy of the repository of its own.
        close_copy: &'static str,
        /// Why a session is not deleted: it has helpers, or is one with work of its own.
        session_team_delete: &'static str,
        /// Where a plan stands that was given to another session to build: its number.
        plan_handed_to: &'static str,
        /// What an agent does among the others: writes to one, looks who is there, has helpers begin, takes a helper's
        /// work.
        step_tell: &'static str,
        step_who: &'static str,
        step_helpers: &'static str,
        step_take: &'static str,
        /// The menus: a new session in a git worktree of its own.
        tree_new: &'static str,
        /// A session's menu: another session in the same worktree.
        tree_new_here: &'static str,
        /// A session's menu: its worktree's work goes into the project's folder.
        tree_take: &'static str,
        /// A session's menu: its worktree goes.
        tree_drop: &'static str,
        /// A worktree takes a while to make.
        tree_making: &'static str,
        /// A worktree cannot go while its session works.
        tree_busy: &'static str,
        /// A worktree cannot go while another session works in it.
        tree_shared: &'static str,
        /// What the worktree holds is not what the owner was shown any more.
        tree_changed: &'static str,
        /// The question before a worktree's work is taken over.
        tree_take_title: &'static str,
        /// What taking over does; `held` says how many commits.
        tree_take_about: &'static str,
        /// Takes the work over.
        tree_take_yes: &'static str,
        /// The question where the worktree holds changes nobody committed.
        tree_commit_title: &'static str,
        /// Why they are committed first.
        tree_commit_about: &'static str,
        /// Puts the request to commit into the session's field.
        tree_commit_yes: &'static str,
        /// The request itself, for the owner to send to the agent.
        tree_commit_words: &'static str,
        /// The question before a worktree goes.
        tree_drop_title: &'static str,
        /// What is lost with it.
        tree_drop_loses: &'static str,
        /// Nothing is lost with it.
        tree_drop_empty: &'static str,
        /// Deletes the worktree.
        tree_drop_yes: &'static str,
        /// A session began in the background in a worktree of its own.
        behind_begun_tree: &'static str,
        /// A session with a worktree of its own ended.
        behind_closed_tree: &'static str,
        /// What `/loop` does, in a few words.
        about_loop: &'static str,
        /// A session's state: it rests until its loop's next round.
        session_loops: &'static str,
        /// Over the list of the loops.
        loop_title: &'static str,
        /// A loop's interval, as `every` is written: 10m.
        loop_every: &'static str,
        /// Which round of a loop it is, of how many at most.
        loop_round: &'static str,
        /// When a loop's next round begins, by the clock.
        loop_next: &'static str,
        /// A loop's round runs.
        loop_now: &'static str,
        /// Ends the loop.
        loop_end: &'static str,
        /// A loop was started.
        loop_begun: &'static str,
        /// A loop ended by itself, or was ended.
        loop_over: &'static str,
        /// The owner ended a loop that runs in another session.
        loop_stopped: &'static str,
        /// `/loop stop` could mean several.
        loop_which: &'static str,
        /// A loop whose rounds each have a conversation of their own goes on in the next one.
        loop_moved: &'static str,
        /// A round ended, of a loop the owner wants to hear of each time.
        loop_round_done: &'static str,
        /// What ends with a session that runs a loop.
        close_loop: &'static str,
        /// A loop runs as the owner quits.
        quit_loop: &'static str,
        /// A session that runs a loop is not deleted.
        session_loop_delete: &'static str,
        /// Why a message waits: this session works in a looser mode than the one it comes from.
        letter_wider_mode: &'static str,
        /// … the one it comes from plays a role that narrows it, this one does not.
        letter_wider_role: &'static str,
        /// … the owner allowed something here for good that they did not allow there.
        letter_wider_rules: &'static str,
        /// … this one works in another folder.
        letter_wider_folder: &'static str,
        /// … the message did not say what the one it comes from may do.
        letter_wider_unknown: &'static str,
        /// … something else was open or at work here as it came.
        letter_open: &'static str,
        /// … the turn it was to follow was stopped or failed.
        letter_unfinished: &'static str,
        /// How a loop stands, where there is little room: `{n}` rounds of `{most}`, then the time of the next.
        loop_short: &'static str,
        /// Ends the loop, on a key with little room.
        loop_end_short: &'static str,
        /// The key that pauses the goal.
        goal_pause: &'static str,
        /// The plans' page: runs while Glut is closed.
        page_plans: &'static str,
        about_schedule: &'static str,
        schedule_how: &'static str,
        /// When a plan runs: `{time}`, `{days}`, `{n}`.
        plan_daily: &'static str,
        plan_on_days: &'static str,
        plan_hourly: &'static str,
        plan_every_days: &'static str,
        plan_every_hours: &'static str,
        plan_every_minutes: &'static str,
        /// The days of the week, Monday first, short and apart by a space.
        plan_days: &'static str,
        plan_today: &'static str,
        plan_tomorrow: &'static str,
        plan_yesterday: &'static str,
        /// The units of an interval.
        unit_minutes: &'static str,
        unit_hours: &'static str,
        unit_days: &'static str,
        /// The keys beside a number, for a screen reader.
        number_less: &'static str,
        number_more: &'static str,
        /// What ran while no Glut was open: `{runs}`.
        plans_since: &'static str,
        /// `{n}` runs that ended together.
        plans_ended: &'static str,
        /// A run of the plan `{name}` ended `{how}`.
        plan_ended: &'static str,
        plans_unread: &'static str,
        /// No plan yet: what they are for.
        plans_none: &'static str,
        plans_none_lead: &'static str,
        /// Plans to begin with: their titles, and the task each writes.
        plans_ideas: &'static str,
        idea_morning: &'static str,
        idea_morning_task: &'static str,
        idea_night: &'static str,
        idea_night_task: &'static str,
        idea_week: &'static str,
        idea_week_task: &'static str,
        /// The loops of the window, under the plans.
        plans_loops: &'static str,
        /// A plan, as it is made and changed: `{name}`.
        plan_new: &'static str,
        plan_draft: &'static str,
        plan_change_title: &'static str,
        plan_task: &'static str,
        plan_task_hint: &'static str,
        plan_task_help: &'static str,
        plan_no_task: &'static str,
        plan_name: &'static str,
        plan_name_help: &'static str,
        plan_name_taken: &'static str,
        plan_when: &'static str,
        plan_at_time: &'static str,
        plan_often: &'static str,
        plan_unit: &'static str,
        plan_first: &'static str,
        plan_no_day: &'static str,
        plan_every_bad: &'static str,
        plan_folder: &'static str,
        plan_folder_pick: &'static str,
        plan_folder_other: &'static str,
        plan_folder_prompt: &'static str,
        plan_no_folder: &'static str,
        plan_model: &'static str,
        plan_no_model: &'static str,
        plan_may: &'static str,
        /// `{means}` what its mode lets it do.
        plan_nobody: &'static str,
        plan_usd: &'static str,
        plan_usd_help: &'static str,
        plan_usd_bad: &'static str,
        plan_minutes: &'static str,
        plan_minutes_help: &'static str,
        plan_minutes_bad: &'static str,
        plan_tokens: &'static str,
        /// `{name}` the subscription.
        plan_tokens_help: &'static str,
        plan_tokens_bad: &'static str,
        plan_more: &'static str,
        plan_allow: &'static str,
        plan_allow_help: &'static str,
        plan_deny: &'static str,
        plan_deny_help: &'static str,
        plan_beside: &'static str,
        plan_beside_help: &'static str,
        plan_folder_add: &'static str,
        plan_folder_drop: &'static str,
        plan_make: &'static str,
        plan_keep: &'static str,
        plan_keeping: &'static str,
        /// What can be done to a plan, and what comes of it.
        plan_run: &'static str,
        plan_begins: &'static str,
        plan_stop: &'static str,
        plan_stops: &'static str,
        plan_pause: &'static str,
        plan_resume: &'static str,
        plan_change: &'static str,
        plan_drop: &'static str,
        plan_drop_title: &'static str,
        plan_drop_about: &'static str,
        /// `{rules}` the plan may from now on.
        plan_allows_now: &'static str,
        /// How a plan stands: since `{time}`.
        plan_goes: &'static str,
        plan_goes_short: &'static str,
        plan_paused: &'static str,
        plan_failed: &'static str,
        /// The terms of a plan.
        plan_next: &'static str,
        plan_allow_short: &'static str,
        plan_deny_short: &'static str,
        plan_limits: &'static str,
        plan_limits_said: &'static str,
        plan_runs: &'static str,
        plan_no_runs: &'static str,
        /// A run in the record.
        run_by_hand: &'static str,
        run_unpriced: &'static str,
        run_refused: &'static str,
        run_allow: &'static str,
        run_allowed: &'static str,
        run_open: &'static str,
        /// As `tree_take_about`, where the branch is not one Glut made: it stays.
        tree_keeps_take: &'static str,
        /// Under a question about a worktree: `{files}` git ignores there.
        tree_ignored: &'static str,
        /// The question where a worktree has another branch checked out than its own.
        tree_stray_title: &'static str,
        /// `{now}` where it stands, `{branch}` its own.
        tree_stray_about: &'static str,
        /// The request itself, the owner's words to the agent.
        tree_stray_words: &'static str,
        /// The question after a take-over both sides changed the same places for.
        tree_merge_title: &'static str,
        /// `{files}` where, `{into}` and `{branch}` the two sides.
        tree_merge_about: &'static str,
        /// The request itself, the owner's words to the agent.
        tree_merge_words: &'static str,
        /// As `tree_drop_empty`, where commits stay on `{branch}`.
        tree_drop_keeps: &'static str,
        /// The question before a session is deleted whose worktree holds work.
        tree_delete_title: &'static str,
        /// `{held}` lies in its worktree and nowhere else.
        tree_delete_loses: &'static str,
        /// As `tree_delete_loses`, where only files git ignores lie there.
        tree_delete_files: &'static str,
        tree_delete_yes: &'static str,
        /// Of several sessions deleted at once `{name}` stays, for its worktree holds work.
        tree_delete_alone: &'static str,
        /// A worktree cannot go: a loop runs in its session.
        tree_loops: &'static str,
        /// A worktree cannot go: words the owner began on its changes would.
        tree_notes: &'static str,
        /// A new worktree lacks what is not committed in the project: `{n}` files.
        tree_begins: &'static str,
        /// The settings' MCP servers: their section, that there are none, that their files cannot be read.
        servers_title: &'static str,
        servers_none: &'static str,
        servers_about: &'static str,
        servers_unread: &'static str,
        /// The row that adds one, and its key.
        server_more: &'static str,
        server_add_about: &'static str,
        server_add: &'static str,
        /// The dialog that names one, new or changed.
        server_add_title: &'static str,
        server_add_take: &'static str,
        /// `{name}`
        server_change_title: &'static str,
        server_keep: &'static str,
        server_what: &'static str,
        /// How its address or command is written.
        server_name_about: &'static str,
        server_change_about: &'static str,
        server_unread: &'static str,
        server_dots: &'static str,
        /// How a server stands: `{n}` tools.
        server_connects: &'static str,
        server_tools: &'static str,
        server_connected: &'static str,
        server_next: &'static str,
        server_failed: &'static str,
        server_signs_in: &'static str,
        server_not_allowed: &'static str,
        server_project: &'static str,
        /// What it is signed in with.
        server_token: &'static str,
        server_header: &'static str,
        /// The keys and menu entries of a server.
        server_allow: &'static str,
        server_restart: &'static str,
        server_try: &'static str,
        server_change: &'static str,
        server_remove: &'static str,
        server_remove_about: &'static str,
        server_sign_out_about: &'static str,
        /// A project's server that waits for the owner's yes: `{name}`.
        server_allow_title: &'static str,
        server_wants: &'static str,
        server_still_wants: &'static str,
        /// `{host}` another host than the one signed in at.
        server_tokens_from: &'static str,
        /// A token typed for a server: `{name}`, `{host}`.
        server_token_title: &'static str,
        server_token_field: &'static str,
        server_token_about: &'static str,
        server_token_registered: &'static str,
        server_token_missing: &'static str,
        /// The secret of the owner's own client: `{client}`.
        server_client_field: &'static str,
        server_client_about: &'static str,
        /// The language in the settings.
        settings_language: &'static str,
        settings_language_about: &'static str,
        /// The limit of tokens where the plan’s provider is no subscription.
        plan_tokens_unpriced: &'static str,
        /// After `plan_limits_said`: what holds where the model has no known price.
        plan_limits_tokens: &'static str,
        /// When a plan that is being changed runs next.
        plan_then: &'static str,
        /// An amount like `1.000`: a thousand to some, one to others.
        plan_usd_unclear: &'static str,
        /// Under `plan_drop_about`, where a run of it goes on.
        plan_drop_goes: &'static str,
        plan_unknown: &'static str,
        /// The plan being changed was deleted elsewhere: the form stays, of a new one.
        plan_gone: &'static str,
        /// Beside a refusal that no rule of its own would let.
        run_no_rule: &'static str,
        /// Asks what the plan `{name}` may do from its next run on.
        run_allow_title: &'static str,
        /// Over the rules a yes adds.
        run_allow_rules: &'static str,
        /// The narrowest a yes may be.
        run_allow_exact: &'static str,
        /// How far a yes goes.
        run_allow_reach: &'static str,
        /// Where one of the rules lets something heavy.
        run_allow_heavy: &'static str,
        run_allow_yes: &'static str,
        /// The section of the plugins in the settings.
        plugins_title: &'static str,
        /// There is no plugin yet.
        plugins_none: &'static str,
        /// What a plugin is, where there is none yet.
        plugins_about: &'static str,
        /// The plugins cannot be read.
        plugins_unread: &'static str,
        /// The row that adds one more plugin.
        plugin_more: &'static str,
        /// The key that adds a plugin.
        plugin_add: &'static str,
        /// Where plugins come from.
        plugin_add_about: &'static str,
        /// The key that opens a plugin’s own view.
        plugin_open: &'static str,
        /// The same with its `{name}`.
        plugin_open_named: &'static str,
        /// Back to the list of all plugins.
        plugins_all: &'static str,
        /// The mark of a plugin a newer release waits for.
        plugin_newer_mark: &'static str,
        /// Release `{version}` is there and not installed.
        plugin_newer: &'static str,
        /// Whether a plugin is switched on.
        plugin_on: &'static str,
        /// The switch in the list, with the plugin’s `{name}`.
        plugin_on_named: &'static str,
        /// The installed `{version}`.
        plugin_version: &'static str,
        /// The key that looks for a newer release.
        plugin_look: &'static str,
        /// The key that installs the newer release.
        plugin_update: &'static str,
        /// The key that goes back to `{version}`.
        plugin_back: &'static str,
        /// Whether it installs updates itself.
        plugin_auto: &'static str,
        /// When it does.
        plugin_auto_about: &'static str,
        /// Why one from a folder never does.
        plugin_auto_folder: &'static str,
        /// What a plugin may do.
        plugin_rights: &'static str,
        /// The right to offer the model tools.
        plugin_right_tool: &'static str,
        /// The right to run commands.
        plugin_right_command: &'static str,
        /// The right to read files.
        plugin_right_files: &'static str,
        /// The right to draw code blocks.
        plugin_right_draw: &'static str,
        /// To read documents of a kind, `{kind}`.
        plugin_right_read: &'static str,
        /// To show the model pages of a document.
        plugin_right_pictures: &'static str,
        /// The right to keep something of its own.
        plugin_right_storage: &'static str,
        /// The key that takes an allowance back.
        plugin_take_back: &'static str,
        /// Over a plugin’s own page: whose words these are.
        plugin_page_about: &'static str,
        /// Something is being done to a plugin.
        plugin_works: &'static str,
        /// The row that removes a plugin.
        plugin_remove_row: &'static str,
        /// The key that does.
        plugin_remove: &'static str,
        /// What goes with it.
        plugin_remove_about: &'static str,
        /// The dialog that adds a plugin.
        plugin_add_title: &'static str,
        /// Where the plugin comes from.
        plugin_source: &'static str,
        /// What can be written there.
        plugin_source_help: &'static str,
        /// What was written is none of these.
        plugin_source_wrong: &'static str,
        /// It is being fetched, before anything is installed.
        plugin_fetches: &'static str,
        /// Whether `{name}` is installed.
        plugin_install_title: &'static str,
        /// The key that installs it, with the rights it asks for.
        plugin_install: &'static str,
        /// Whether the update of `{name}` is installed.
        plugin_update_title: &'static str,
        /// Whether `{name}` goes back to `{version}`.
        plugin_back_title: &'static str,
        /// What that means.
        plugin_back_about: &'static str,
        /// The key that goes back.
        plugin_back_take: &'static str,
        /// The mark of a right the version before did not ask for.
        plugin_right_new: &'static str,
        /// A diff's words for a screen reader: what happened to a line, and the word before its number.
        diff_added: &'static str,
        diff_removed: &'static str,
        diff_unchanged: &'static str,
        diff_line: &'static str,
        /// What a fold says of the lines it hides.
        diff_hidden_one: &'static str,
        diff_hidden: &'static str,
        /// A fold's keys.
        diff_above: &'static str,
        diff_below: &'static str,
        diff_all: &'static str,
        /// The section of what Glut keeps on the disk.
        storage_title: &'static str,
        /// While it is counted.
        storage_counting: &'static str,
        /// `{size}`: all of `~/.glut`.
        storage_total: &'static str,
        /// What of it a pass would take away.
        storage_can_go: &'static str,
        storage_none_goes: &'static str,
        /// When the last pass was, `{when}`; that one runs daily.
        storage_daily: &'static str,
        storage_never: &'static str,
        /// The key that cleans up now, and while it does.
        storage_clean: &'static str,
        storage_cleaning: &'static str,
        /// What came of it.
        storage_freed: &'static str,
        storage_freed_none: &'static str,
        /// What the daily pass freed, told in passing.
        storage_told: &'static str,
        /// The card of the terms.
        storage_terms: &'static str,
        /// What is not removed by age.
        storage_keeps: &'static str,
        /// A term.
        storage_day: &'static str,
        storage_days: &'static str,
        /// A kind: `{size}` it takes, `{goes}` of it can go.
        storage_of: &'static str,
        /// A kind nothing is kept of.
        storage_empty: &'static str,
        /// The owner's terms cannot be read.
        storage_unread: &'static str,
        /// Sets them back.
        storage_anew: &'static str,
        /// The kinds, and what each is.
        storage_snapshots: &'static str,
        storage_snapshots_about: &'static str,
        storage_journals: &'static str,
        storage_journals_about: &'static str,
        storage_sessions: &'static str,
        storage_sessions_about: &'static str,
        storage_results: &'static str,
        storage_results_about: &'static str,
        storage_lean: &'static str,
        storage_lean_about: &'static str,
        storage_images: &'static str,
        storage_images_about: &'static str,
        storage_documents: &'static str,
        storage_documents_about: &'static str,
        storage_exports: &'static str,
        storage_exports_about: &'static str,
        storage_quarantine: &'static str,
        storage_quarantine_about: &'static str,
        storage_arena: &'static str,
        storage_arena_about: &'static str,
        storage_spending: &'static str,
        storage_spending_about: &'static str,
        storage_plugins_about: &'static str,
        storage_trees: &'static str,
        storage_trees_about: &'static str,
        storage_other: &'static str,
        storage_other_about: &'static str,
        /// The section about Glut itself.
        about_title: &'static str,
        /// No newer version is known.
        about_newest: &'static str,
        /// A newer one is there: `{version}`.
        about_newer: &'static str,
        about_newer_how: &'static str,
        /// Opens the site.
        about_open: &'static str,
        /// Whether Glut looks for newer versions.
        about_look: &'static str,
        about_look_about: &'static str,
        /// What is new in `{version}`.
        about_news: &'static str,
        /// The versions before.
        about_earlier: &'static str,
        /// Told once after an update.
        about_updated: &'static str,
        /// The key beside it.
        about_whats_new: &'static str,
        /// Updates of the owner's plugins wait for their word.
        about_plugin_waits: &'static str,
        about_plugins_wait: &'static str,
        /// A term's picker for a screen reader: `{name}` the kind.
        storage_term_of: &'static str,
        /// Over the reason, where the project's own file of servers cannot be read.
        servers_project_unread: &'static str,
        /// In passing: an update that asks for more waits until the owner looks at it.
        plugin_update_waits: &'static str,
        plugin_update_look: &'static str,
        /// One that is installed and cannot be read: `{id}`, `{path}`.
        plugin_unread: &'static str,
        /// The key of a dialog whose end was not in sight yet: it goes on, and only then says yes.
        read_on: &'static str,
        /// The card of a side question (`/btw`), about this session.
        aside_title: &'static str,
        /// The same about another session. `{name}`.
        aside_title_of: &'static str,
        /// Why a side question got no answer.
        aside_looks_up: &'static str,
        aside_as_message: &'static str,
        aside_again: &'static str,
        /// What `/btw` takes, where it was given too little.
        aside_usage: &'static str,
        /// The two ways a team works, each on its half of a switch.
        team_guided: &'static str,
        team_free: &'static str,
        /// When the critic looks, on the parts of a switch.
        team_critic_never: &'static str,
        team_critic_large: &'static str,
        team_critic_always: &'static str,
        /// Takes a picked model back: the part runs on the lead's again.
        team_model_back: &'static str,
        /// The key over the field that opens the team's dialog.
        team_choose: &'static str,
        /// How a station stands that this task passes over, and one it has not come to: for a screen reader.
        team_skipped: &'static str,
        team_ahead: &'static str,
        /// The arena's page (T61).
        page_arena: &'static str,
        about_arena: &'static str,
        arena_new: &'static str,
        arena_compare: &'static str,
        /// `{folder}`: the project the session in the window works in.
        arena_lead: &'static str,
        arena_models: &'static str,
        arena_no_models: &'static str,
        arena_add_model: &'static str,
        /// `{name}`: the model.
        arena_drop_model: &'static str,
        /// A model that runs on this machine.
        arena_local: &'static str,
        arena_task: &'static str,
        arena_task_hint: &'static str,
        arena_blind: &'static str,
        arena_blind_help: &'static str,
        arena_start: &'static str,
        /// `{minutes}` and `{usd}`: what stops a model.
        arena_limits: &'static str,
        arena_needs_session: &'static str,
        arena_needs_models: &'static str,
        arena_needs_task: &'static str,
        arena_no_box: &'static str,
        arena_stands: &'static str,
        arena_goes: &'static str,
        arena_over: &'static str,
        arena_ended: &'static str,
        arena_begins: &'static str,
        /// `{n}` of `{of}` models are over.
        arena_progress: &'static str,
        arena_waits: &'static str,
        arena_making: &'static str,
        arena_works: &'static str,
        /// Over the last follow-up.
        arena_followed: &'static str,
        arena_time: &'static str,
        arena_cost: &'static str,
        /// The tokens a model used.
        arena_used: &'static str,
        arena_calls: &'static str,
        arena_changes: &'static str,
        /// Beside the best time, cost or tokens.
        arena_best: &'static str,
        /// The session of a model.
        arena_talk: &'static str,
        /// What of a model is shown.
        arena_part: &'static str,
        arena_take: &'static str,
        arena_was_taken: &'static str,
        arena_more: &'static str,
        arena_more_hint: &'static str,
        arena_more_help: &'static str,
        arena_send: &'static str,
        arena_check: &'static str,
        arena_check_run: &'static str,
        arena_check_help: &'static str,
        arena_check_which: &'static str,
        /// A check runs.
        arena_checks: &'static str,
        arena_passed: &'static str,
        arena_failed: &'static str,
        arena_judge: &'static str,
        arena_judge_title: &'static str,
        arena_judge_after: &'static str,
        /// `{name}`: the model; `{n}` files; `{folder}`: the owner's.
        arena_taken: &'static str,
        arena_take_title: &'static str,
        /// Over the files, one under the other.
        arena_take_about: &'static str,
        /// Over the files that become programs.
        arena_take_runs: &'static str,
        arena_end: &'static str,
        arena_end_title: &'static str,
        arena_end_about: &'static str,
        /// `{name}`: the model that was taken.
        arena_end_taken: &'static str,
        arena_no_changes: &'static str,
        arena_changes_later: &'static str,
        arena_talk_later: &'static str,
        /// The bench: task sets that every model does, checked by themselves.
        bench: &'static str,
        bench_lead: &'static str,
        bench_none: &'static str,
        /// `{root}`: the folder the sets lie in.
        bench_none_lead: &'static str,
        bench_sets: &'static str,
        bench_start: &'static str,
        bench_times: &'static str,
        /// `{n}`: 1 to 5.
        bench_times_n: &'static str,
        bench_times_help: &'static str,
        bench_results: &'static str,
        bench_no_results: &'static str,
        bench_passed: &'static str,
        /// How often a model was taken in the free arena.
        bench_wins: &'static str,
        bench_free: &'static str,
        /// Over the runs that did not pass.
        bench_failed: &'static str,
        /// `{task}`: the task's name.
        bench_progress: &'static str,
        /// `{set}`: the task set.
        bench_done: &'static str,
        bench_end: &'static str,
        bench_end_title: &'static str,
        bench_end_about: &'static str,
        bench_stopped: &'static str,
        quit_arena: &'static str,
        storage_clean_title: &'static str,
        /// `{days}`: the term, as `storage_days` says it.
        storage_clean_about: &'static str,
        /// `{days}`: as `storage_days` says it.
        storage_term_title: &'static str,
        storage_term_about: &'static str,
        storage_term_yes: &'static str,
        /// `{count}` sessions of `{size}`, of which `{n}` can go.
        storage_sessions_of: &'static str,
        /// After `storage_freed` or `storage_told`.
        storage_sessions_gone: &'static str,
        /// Under `arena_no_box`.
        arena_no_box_about: &'static str,
        /// What the provider keeps of a resting session (`/cache`), and what that is for.
        cache_title: &'static str,
        cache_about: &'static str,
        /// The ways to keep it, and what each comes to.
        cache_ping: &'static str,
        cache_ping_about: &'static str,
        cache_hour: &'static str,
        cache_hour_about: &'static str,
        cache_off: &'static str,
        cache_off_about: &'static str,
        cache_compact: &'static str,
        cache_compact_about: &'static str,
        /// The editor beside the window, in the pill: what it is connected for.
        pill_editor: &'static str,
        /// The folders beside the working one (`/folder`), and what a click does there.
        folders_title: &'static str,
        folder_take_away: &'static str,
        folder_more: &'static str,
        folder_more_about: &'static str,
        /// The key of the system's dialog for one.
        folder_add_prompt: &'static str,
        /// Over the files a take deletes.
        arena_take_deletes: &'static str,
        /// What a build left in the copy; `{files}` names the kinds, each with its count.
        arena_take_leaves: &'static str,
        /// Under what a take writes.
        arena_take_kept: &'static str,
        /// The card of a side question a model answered with nothing.
        aside_no_answer: &'static str,
        /// A long change on a card, where what is hidden is one line's rest.
        diff_hidden_rest: &'static str,
        arena_back_title: &'static str,
        arena_back_about: &'static str,
        /// The menu item and key that bring another running session, or a new one, into sight.
        menu_beside: &'static str,
        menu_under: &'static str,
        menu_left: &'static str,
        menu_right: &'static str,
        menu_up: &'static str,
        menu_down: &'static str,
        menu_alone: &'static str,
        /// In the menu of a session in the panel.
        session_beside: &'static str,
        session_under: &'static str,
        split_narrow: &'static str,
        split_low: &'static str,
        split_most: &'static str,
        /// The key at the head of a session in sight: it goes on behind the window.
        split_away: &'static str,
        /// The seam between two sessions under one another, for a screen reader.
        split_seam: &'static str,
        swap_none: &'static str,
        /// `{name}`: a session in sight that does not have the keys; a click there goes to it.
        side_message: &'static str,
        /// Over that line, where the session asks something.
        side_waits: &'static str,
        about_split: &'static str,
        about_swap: &'static str,
        /// `{n}`: over the field of a new session, right after the start.
        stood_together: &'static str,
        stood_open: &'static str,
        /// The section of the settings about writing a message.
        writing_title: &'static str,
        writing_vim: &'static str,
        /// ⎋ is the Escape key.
        writing_vim_about: &'static str,
        /// Neither beside nor below is there room for another session.
        split_full: &'static str,
        /// `/split resume`, which the terminal has: here the sessions stand in the panel, `beside` and `below` in the
        /// menu of each.
        split_resume: &'static str,
        /// Where there is no room for the sentence before it: how many sessions open again.
        stood_open_n: &'static str,
        /// Of the sessions that stood together, how many could not be opened to go on with.
        stood_missing: &'static str,
        /// Edit → the message in the owner’s own editor (⇧⌘E).
        menu_write: &'static str,
        /// Over the field while the message is open in the owner’s editor.
        written_out: &'static str,
        /// In its place where `{terminal}` was handed the message and nothing began.
        written_unbegun: &'static str,
        /// The key there: the owner goes on in the field.
        written_here: &'static str,
        written_still: &'static str,
        editors_none: &'static str,
        no_terminal: &'static str,
        writing_editor: &'static str,
        /// `{keys}` as one reads them on the keyboard.
        writing_editor_about: &'static str,
        /// In the picker while there is none.
        writing_editor_none: &'static str,
        writing_terminal: &'static str,
        /// `{name}`: the editor.
        writing_terminal_about: &'static str,
        /// Which editor it is, in the card named after it.
        writing_editor_which: &'static str,
        /// Read block by block: `{n}` of `{count}`.
        blocks_at: &'static str,
        blocks_step: &'static str,
        blocks_fold: &'static str,
        /// Gives the keys back to the message.
        blocks_end: &'static str,
        /// The conversation read with the keys alone.
        menu_read: &'static str,
        menu_steps: &'static str,
        menu_thoughts: &'static str,
        /// The session in sight beside others goes on out of sight.
        menu_put_away: &'static str,
        /// The submenu of the overview's tabs.
        menu_tabs: &'static str,
        menu_help: &'static str,
        /// The settings' section that shows every key.
        keys_title: &'static str,
        keys_writing: &'static str,
        keys_working: &'static str,
        keys_send: &'static str,
        keys_line: &'static str,
        keys_commands: &'static str,
        keys_files: &'static str,
        /// A command of the owner's own, with `!`.
        keys_own: &'static str,
        keys_picture: &'static str,
        keys_older: &'static str,
        keys_stop: &'static str,
        /// ⏎ while Glut works.
        keys_steer: &'static str,
        /// ⇥ while Glut works.
        keys_queue: &'static str,
        /// ⌥↑: the last message that waits.
        keys_back: &'static str,
        keys_mode: &'static str,
        keys_scroll: &'static str,
        /// What the letters do while the conversation is read block by block, one word for each.
        keys_reading: &'static str,
        /// The keys of the text's ends, on an empty line.
        keys_ends: &'static str,
        keys_rewind: &'static str,
        /// The neighbours of a session in sight.
        keys_sides: &'static str,
        /// The next file on the page of the changes.
        keys_files_step: &'static str,
        keys_vim: &'static str,
        /// Under the list of the commands: `{keys}` shows every key.
        help_keys: &'static str,
        blocks_copy: &'static str,
        stood_missing_one: &'static str,
        stood_wait: &'static str,
        tree_called_off: &'static str,
        side_lacks: &'static str,
        /// Over what a call would do, whole, beside its question.
        asked_whole: &'static str,
        /// As `written_still`, for another session: `{session}` its title.
        written_still_for: &'static str,
        /// Messages written in the owner’s editor, and what is said of them.
        storage_messages: &'static str,
        storage_messages_about: &'static str,
        /// A language server refused after an edit, which was made all the same: `{name}`.
        step_unstarted: &'static str,
        /// The groups of the settings.
        settings_of_models: &'static str,
        settings_of_window: &'static str,
        settings_of_glut: &'static str,
        /// What each part of the settings holds, in two or three words.
        providers_in: &'static str,
        servers_in: &'static str,
        plugins_in: &'static str,
        look_in: &'static str,
        writing_in: &'static str,
        keys_in: &'static str,
        storage_in: &'static str,
        about_in: &'static str,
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

/// Has Schimmer's own parts speak the language read now, as near as they can: they know German and English.
pub fn tell_schimmer() {
    schimmer::lang::set(match glut::lang::current() {
        Lang::De => schimmer::lang::Lang::De,
        _ => schimmer::lang::Lang::En,
    });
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
