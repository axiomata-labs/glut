//! When and in which words the owner is told of something while they look elsewhere (T53), shared by the terminal's
//! messages and the window's system notifications: what `/notify` chose, and a question named by its kind — never by
//! the model's or a command's words, which a lock screen would show.

use glut::permissions::settings::{NotifySection, NotifyWhen};

/// How many seconds a turn runs before its end is told, unless the owner says otherwise.
pub const DEFAULT_AFTER: u32 = 10;
/// The most seconds `/notify after` takes: an hour, as `notify.after` in the settings.
pub const MAX_AFTER: u32 = glut::permissions::settings::MAX_NOTIFY_AFTER;
/// The longest tool name a message names.
const MOST_TOOL_CHARS: usize = 40;

/// What the owner chose: `/notify` kept, else the settings' `notify`, else on after [`DEFAULT_AFTER`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub when: NotifyWhen,
    pub after: u32,
}

impl Choice {
    /// The kept choice over the settings' over the default.
    pub fn of(
        kept_when: Option<NotifyWhen>,
        kept_after: Option<u32>,
        settings: NotifySection,
    ) -> Self {
        Self {
            when: kept_when.or(settings.when).unwrap_or(NotifyWhen::On),
            after: kept_after
                .or(settings.after)
                .unwrap_or(DEFAULT_AFTER)
                .min(MAX_AFTER),
        }
    }

    /// Whether a question is told at all.
    pub fn tells_asks(self) -> bool {
        self.when != NotifyWhen::Off
    }
}

/// The kind of call an ask is about, by its tool — never its target, which may be a secret.
pub fn ask_kind(tool: &str) -> String {
    match tool {
        "bash" => tr!(notify_ask_command).to_owned(),
        "write_file" | "edit_file" => tr!(notify_ask_file).to_owned(),
        glut::sandbox::proxy::NETWORK_TOOL | "web_fetch" | "web_search" => {
            tr!(notify_ask_network).to_owned()
        }
        "task" => tr!(notify_ask_agent).to_owned(),
        "memory" | "glut_file" => tr!(notify_ask_glut).to_owned(),
        tool if tool.starts_with("mcp__") => tr!(notify_ask_mcp).to_owned(),
        // Another tool's name, as far as it is a name: what else a call names stays off the lock screen.
        tool => {
            let name: String = tool
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .take(MOST_TOOL_CHARS)
                .collect();
            tr!(notify_ask_other, tool = name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kept_choice_goes_before_the_settings_and_off_tells_no_question() {
        let settings = NotifySection {
            when: Some(NotifyWhen::Off),
            after: Some(u32::MAX),
        };
        let choice = Choice::of(None, None, settings);
        assert!(!choice.tells_asks());
        assert_eq!(choice.after, MAX_AFTER);
        assert!(Choice::of(Some(NotifyWhen::Asks), None, settings).tells_asks());
        assert!(Choice::of(None, None, NotifySection::default()).tells_asks());
    }

    #[test]
    fn a_tools_name_is_told_only_as_far_as_it_is_a_name() {
        let said = ask_kind("odd tool: sk-secret\n\u{202e}x");
        assert!(
            !said.contains(':') && !said.contains('\n') && !said.contains('\u{202e}'),
            "{said}"
        );
    }
}
