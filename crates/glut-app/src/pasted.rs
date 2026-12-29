//! What a paste is where it is not just text (T45): a terminal's drop of files, and a copied path, are the files'
//! names.

use std::path::{Path, PathBuf};

use glut::paths::Real as _;

/// The files a paste names, when it names nothing else and one of them is an image or a document: a terminal's drop of
/// files is their paths, spaces escaped or quoted. `None`: the paste is text, as the paths of other files are.
pub fn file_paths(text: &str, home: Option<&Path>) -> Option<Vec<PathBuf>> {
    let words = shell_words(text.trim())?;
    let paths: Vec<PathBuf> = words
        .into_iter()
        .map(|word| {
            let path = match (word.strip_prefix("~/"), home) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(word),
            };
            // What is pasted may come from anywhere: a file on another machine stays the text it is, since only to
            // look at it would sign the user in there.
            let there = path.is_absolute()
                && !glut::paths::is_remote(&path.to_string_lossy())
                && path.look().is_some_and(|meta| meta.is_file());
            there.then_some(path)
        })
        .collect::<Option<_>>()?;
    let taken = |path: &PathBuf| is_image(path) || is_document(path);
    paths.iter().any(taken).then_some(paths)
}

/// Whether a file of this name is an image a model takes.
pub fn is_image(path: &Path) -> bool {
    glut::images::is_image_name(&path.to_string_lossy())
}

/// Whether a file of this name is a document a plugin may read.
pub fn is_document(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| glut::documents::kind_of(&name.to_string_lossy()))
        .is_some()
}

/// How a message names `path`: as `@` does where it lies in `folder`, else whole — in quotes where a space in it would
/// part it in two.
pub fn mention(path: &Path, folder: &Path) -> String {
    match path.strip_prefix(folder) {
        Ok(inside) if !inside.as_os_str().is_empty() => word(&format!("@{}", inside.display())),
        _ => word(&path.display().to_string()),
    }
}

/// `named` as a word of a message, with the space after it.
pub(crate) fn word(named: &str) -> String {
    if named.contains(char::is_whitespace) {
        format!("\"{named}\" ")
    } else {
        format!("{named} ")
    }
}

/// `text` split as a shell would split a line of paths: spaces part them, a backslash escapes the next character — on
/// Windows it is part of a path —, quotes hold spaces. `None` for a line that is no such list (an open quote, a line break).
fn shell_words(text: &str) -> Option<Vec<String>> {
    if text.contains('\n') {
        return None;
    }
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), c) => word.push(c),
            (None, '\\') if !cfg!(windows) => word.push(chars.next()?),
            (None, '\'' | '"') => quote = Some(c),
            (None, ' ') => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            (None, c) => word.push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    if !word.is_empty() {
        words.push(word);
    }
    Some(words)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{file_paths, mention};

    #[test]
    fn a_file_is_named_as_the_message_would() {
        let folder = Path::new("/project");
        let named = |path: &str| mention(Path::new(path), folder);
        assert_eq!(named("/project/src/a.rs"), "@src/a.rs ");
        assert_eq!(named("/project"), "/project ");
        assert_eq!(named("/project/my notes.md"), "\"@my notes.md\" ");
        assert_eq!(named("/other/b.rs"), "/other/b.rs ");
    }

    /// Quickly at that: nobody asks the network for the machine.
    #[cfg(windows)]
    #[test]
    fn a_picture_on_another_machine_stays_text() {
        for path in [
            r"\\server.invalid\share\a.png",
            "//server.invalid/share/a.png",
        ] {
            assert_eq!(file_paths(path, None), None, "{path}");
        }
    }

    #[test]
    fn a_paste_of_image_paths_is_images_and_anything_else_text() {
        let dir = std::env::temp_dir().join(format!("glut-pasted-{}", std::process::id()));
        glut::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let one = dir.join("a shot.png");
        let two = dir.join("b.JPG");
        std::fs::write(&one, b"x").unwrap();
        std::fs::write(&two, b"x").unwrap();
        let escaped = if cfg!(windows) {
            format!("\"{}\" {}", one.display(), two.display())
        } else {
            format!(
                "{} {}",
                one.display().to_string().replace(' ', "\\ "),
                two.display()
            )
        };
        assert_eq!(
            file_paths(&escaped, None),
            Some(vec![one.clone(), two.clone()])
        );
        assert_eq!(
            file_paths(&format!("'{}'", one.display()), None),
            Some(vec![one.clone()])
        );
        assert_eq!(
            file_paths(&format!("look at {}", two.display()), None),
            None
        );
        assert_eq!(
            file_paths(&dir.join("gone.png").display().to_string(), None),
            None
        );
        assert_eq!(file_paths("relative.png", None), None);
        // A document counts as an image does, and what is dropped with either comes along; other files alone are text.
        let (bill, notes) = (dir.join("Bill.PDF"), dir.join("notes.txt"));
        std::fs::write(&bill, b"x").unwrap();
        std::fs::write(&notes, b"x").unwrap();
        let line = |paths: &[&std::path::PathBuf]| {
            let quoted: Vec<String> = paths
                .iter()
                .map(|path| format!("'{}'", path.display()))
                .collect();
            quoted.join(" ")
        };
        let all = [&bill, &two, &notes];
        assert_eq!(
            file_paths(&line(&all), None),
            Some(all.map(Clone::clone).to_vec())
        );
        assert_eq!(file_paths(&line(&[&notes]), None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
