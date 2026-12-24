//! What is new in each version (#158): three to five short lines per release, in every language of the screen,
//! shown once after an update and again by `/news`. The changelog stays the long account for developers; a test
//! keeps every release of it from 0.1.1 on here.

use glut::lang::Lang;

// The data lies in a file of its own, without a `use`, so the site's builder can take in the same file.
#[path = "news_entries.rs"]
mod entries;

pub use entries::{Entry, NEWS};

/// The highlights of `entry` in `lang`.
pub fn lines(entry: &Entry, lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::En => entry.en,
        Lang::De => entry.de,
        Lang::Fr => entry.fr,
        Lang::It => entry.it,
        Lang::Es => entry.es,
        Lang::Zh => entry.zh,
        Lang::Ja => entry.ja,
        Lang::Pt => entry.pt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the README and the library's page name the version, it is this one: a release that forgets them
    /// fails here (they said 0.1.0 through 0.1.1).
    #[test]
    fn the_readme_and_the_librarys_page_name_this_version() {
        let version = env!("CARGO_PKG_VERSION");
        let readme = include_str!("../../../README.md");
        assert!(
            readme.contains(&format!("**Status: {version}, early.**")),
            "README.md's status line names another version than {version}"
        );
        let library = include_str!("../../../docs/library.md");
        assert!(
            library.contains(&format!("The crate is at version `{version}`")),
            "docs/library.md names another version than {version}"
        );
    }

    /// Every release of the changelog from 0.1.1 on has its highlights here, in every language.
    #[test]
    fn every_release_has_its_news_in_every_language() {
        let changelog = include_str!("../../../CHANGELOG.md");
        let releases: Vec<&str> = changelog
            .lines()
            .filter_map(|line| line.strip_prefix("## ["))
            .filter_map(|rest| rest.split_once(']'))
            .map(|(version, _)| version)
            .filter(|version| *version != "Unreleased" && *version != "0.1.0")
            .collect();
        for version in releases {
            let entry = NEWS
                .iter()
                .find(|entry| entry.version == version)
                .unwrap_or_else(|| panic!("no news for {version}"));
            for lang in [
                Lang::En,
                Lang::De,
                Lang::Fr,
                Lang::It,
                Lang::Es,
                Lang::Zh,
                Lang::Ja,
                Lang::Pt,
            ] {
                let lines = lines(entry, lang);
                assert!(
                    (3..=5).contains(&lines.len()),
                    "{version} {lang:?}: {}",
                    lines.len()
                );
            }
        }
        for lang in [
            Lang::En,
            Lang::De,
            Lang::Fr,
            Lang::It,
            Lang::Es,
            Lang::Zh,
            Lang::Ja,
            Lang::Pt,
        ] {
            assert!(
                NEWS.iter()
                    .all(|entry| lines(entry, lang).len() == entry.en.len()),
                "{lang:?}"
            );
        }
    }
}
