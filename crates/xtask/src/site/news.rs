//! The News page: each release's highlights, newest first, in the site's languages — taken from the very file the
//! terminal UI shows them from after an update (`/news`), so the two never tell a release differently.

use std::collections::HashMap;

use super::links::relative;
use super::{Lang, manual};

// The site reads only its own two languages of the shared file; the terminal UI reads the rest.
#[allow(dead_code)]
#[path = "../../../glut-tui/src/news_entries.rs"]
mod entries;

/// Where the News page of `lang` lies, from the site's top.
pub fn path(lang: Lang) -> String {
    format!("{}news.html", lang.folder())
}

/// The News page's body in `lang`: a heading per release with its date from `changelog` where it has one, then its
/// highlights.
pub fn body(lang: Lang, changelog: &str) -> String {
    let words = lang.words();
    let dates = release_dates(changelog);
    let mut html = format!(
        "<h1 id=\"news\">{}</h1>\n<p class=\"lead\">{}</p>\n",
        manual::escape(words.news_title),
        manual::escape(words.news_lead)
    );
    for entry in entries::NEWS {
        let lines = match lang {
            Lang::En => entry.en,
            Lang::De => entry.de,
        };
        let heading = match dates.get(entry.version) {
            Some(date) => format!("Glut {} · {date}", entry.version),
            None => format!("Glut {}", entry.version),
        };
        html.push_str(&format!(
            "<h2 id=\"v{}\">{}</h2>\n<ul>\n",
            entry.version.replace('.', "-"),
            manual::escape(&heading)
        ));
        for line in lines {
            html.push_str(&format!("<li>{}</li>\n", with_code(line)));
        }
        html.push_str("</ul>\n");
    }
    html.push_str(&format!(
        "<p>{} <a href=\"{}\">{}</a></p>\n",
        manual::escape(words.news_more),
        relative(&path(lang), "docs/changelog.html"),
        manual::escape(words.changelog)
    ));
    html
}

/// Each released version's date, from the changelog's headings (`## [0.1.2] — 2026-11-11`).
fn release_dates(changelog: &str) -> HashMap<&str, &str> {
    changelog
        .lines()
        .filter_map(|line| line.strip_prefix("## ["))
        .filter_map(|rest| rest.split_once(']'))
        .filter_map(|(version, rest)| {
            let date = rest.trim().trim_start_matches('—').trim();
            (!date.is_empty()).then_some((version, date))
        })
        .collect()
}

/// `line` escaped, with each pair of backticks around a piece of code made a `<code>` element.
fn with_code(line: &str) -> String {
    manual::escape(line)
        .split('`')
        .enumerate()
        .map(|(at, part)| {
            if at % 2 == 1 {
                format!("<code>{part}</code>")
            } else {
                part.to_owned()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_released_version_carries_its_date_and_an_unreleased_one_none() {
        let changelog = "# Changelog\n\n## [Unreleased]\n\n## [0.1.2] — 2026-11-11\n\n## [0.1.1] — 2026-11-10\n";
        let dates = release_dates(changelog);
        assert_eq!(dates.get("0.1.2"), Some(&"2026-11-11"));
        assert_eq!(dates.get("0.1.1"), Some(&"2026-11-10"));
        assert_eq!(dates.get("Unreleased"), None);
    }

    #[test]
    fn backticks_become_code_and_the_rest_is_escaped() {
        assert_eq!(
            with_code("`glut plugin add` <owner/repo> & more"),
            "<code>glut plugin add</code> &lt;owner/repo&gt; &amp; more"
        );
    }

    #[test]
    fn every_release_has_a_heading_in_both_languages() {
        let changelog = "## [0.1.2] — 2026-11-11\n";
        for lang in Lang::ALL {
            let page = body(lang, changelog);
            for entry in entries::NEWS {
                assert!(
                    page.contains(&format!("Glut {}", entry.version)),
                    "{}",
                    entry.version
                );
            }
            assert!(page.contains("Glut 0.1.2 · 2026-11-11"));
        }
    }
}
