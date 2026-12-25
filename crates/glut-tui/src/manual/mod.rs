//! The commands' manual pages (the help box, `/help`): what each `/` command does in full, in each of Glut's
//! languages — one file per language, English the source, every command in `commands::COMMANDS`' order. The texts
//! are Markdown files in the package's `manual/<lang>/`, embedded here and rendered by the website.

mod de;
mod en;
mod es;
mod fr;
mod it;
mod ja;
mod pt;
mod zh;

use glut::lang::Lang;

/// The pages of `lang`.
fn pages(lang: Lang) -> &'static [(&'static str, &'static str)] {
    match lang {
        Lang::En => &en::PAGES,
        Lang::De => &de::PAGES,
        Lang::Fr => &fr::PAGES,
        Lang::It => &it::PAGES,
        Lang::Es => &es::PAGES,
        Lang::Zh => &zh::PAGES,
        Lang::Ja => &ja::PAGES,
        Lang::Pt => &pt::PAGES,
    }
}

/// Command `name`'s page in the language read now, else in English; empty for no command of that name.
pub fn page(name: &str) -> &'static str {
    page_in(glut::lang::current(), name)
}

/// As [`page`], in `lang`.
pub fn page_in(lang: Lang, name: &str) -> &'static str {
    let find = |pages: &'static [(&'static str, &'static str)]| {
        pages
            .iter()
            .find(|(page, _)| *page == name)
            .map(|(_, text)| *text)
    };
    let text = find(pages(lang))
        .or_else(|| find(&en::PAGES))
        .unwrap_or_default();
    // A Markdown file ends with a line break the help box does not show.
    text.strip_suffix('\n').unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::COMMANDS;

    #[test]
    fn every_language_has_every_commands_page_in_order_keeping_its_words() {
        let names: Vec<&str> = COMMANDS.iter().map(|command| command.name).collect();
        for lang in Lang::ALL {
            let written: Vec<&str> = pages(lang).iter().map(|(name, _)| *name).collect();
            assert_eq!(written, names, "{}: every command, in order", lang.code());
            for ((_, english), (name, text)) in en::PAGES.iter().zip(pages(lang)) {
                assert!(
                    !text.trim().is_empty(),
                    "{}: /{name} has no page",
                    lang.code()
                );
                let lost = crate::texts::check::kept_in(english, text);
                assert!(lost.is_empty(), "{}: /{name} lost {lost:?}", lang.code());
            }
        }
    }

    #[test]
    fn the_budget_page_shows_the_footer_as_glut_writes_it() {
        for lang in Lang::ALL {
            glut::lang::set_for_thread(Some(lang));
            let shown = format!("{} / {}", glut::lang::usd(0.84, 2), glut::lang::usd(2.0, 0));
            // Glut's no-break space reads as the manual's ordinary space.
            let shown = shown.replace('\u{a0}', " ");
            let text = page_in(lang, "budget");
            assert!(
                text.contains(&format!("`{shown}`")),
                "{}: {shown}",
                lang.code()
            );
        }
        glut::lang::set_for_thread(None);
    }

    #[test]
    fn the_budget_page_names_more_and_speaks_to_the_reader_in_each_language() {
        let pages = [
            (
                Lang::En,
                "<more>",
                "your settings",
                "A fork",
                "next message",
            ),
            (
                Lang::De,
                "<mehr>",
                "deinen Einstellungen",
                "Abzweigung",
                "nächsten Nachricht",
            ),
            (
                Lang::Fr,
                "<plus>",
                "tes réglages",
                "bifurcation",
                "message suivant",
            ),
            (
                Lang::It,
                "<più>",
                "tue impostazioni",
                "diramazione",
                "messaggio successivo",
            ),
            (
                Lang::Es,
                "<más>",
                "tus ajustes",
                "bifurcación",
                "siguiente mensaje",
            ),
            (Lang::Zh, "<更多>", "你的设置", "分叉", "下一条消息"),
            (
                Lang::Ja,
                "<もっと>",
                "あなたの設定",
                "分岐",
                "次のメッセージ",
            ),
            (
                Lang::Pt,
                "<mais>",
                "tuas definições",
                "ramificação",
                "próxima mensagem",
            ),
        ];
        for (lang, more, settings, fork, next) in pages {
            let text = page_in(lang, "budget");
            assert!(
                text.contains(&format!("/budget {more}")),
                "{}: {more}",
                lang.code()
            );
            assert!(text.contains(settings), "{}: {settings}", lang.code());
            assert!(text.contains(fork), "{}: {fork}", lang.code());
            assert!(text.contains(next), "{}: {next}", lang.code());
            if lang != Lang::En {
                assert!(
                    !text.contains("/budget <more>"),
                    "{} still says <more>",
                    lang.code()
                );
            }
        }
    }

    #[test]
    fn the_copy_page_uses_the_words_its_language_keeps() {
        let it = page_in(Lang::It, "copy");
        assert!(it.contains("strumento") && !it.contains("attrezzo"));
        let pt = page_in(Lang::Pt, "copy");
        assert!(pt.contains("do Glut") && pt.contains("o Glut"));
        assert!(!pt.contains("da Glut") && !pt.contains("a Glut"));
        let de = page_in(Lang::De, "copy");
        assert!(de.contains("die ihn einrahmen") && !de.contains("mit den Zäunen"));
    }
}
