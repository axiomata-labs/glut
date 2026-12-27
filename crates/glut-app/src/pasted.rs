//! What a paste is where it is not just text (T45): a terminal's drop of files, and a copied path, are the files'
//! names.

use std::path::{Path, PathBuf};

use glut::paths::Real as _;

/// The image files a paste names, when it names nothing else: a terminal's drop of files is their paths, spaces
/// escaped or quoted. `None`: the paste is text.
pub fn image_paths(text: &str, home: Option<&Path>) -> Option<Vec<PathBuf>> {
    let words = shell_words(text.trim())?;
    if words.is_empty() {
        return None;
    }
    words
        .into_iter()
        .map(|word| {
            let path = match (word.strip_prefix("~/"), home) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(word),
            };
            // What is pasted may come from anywhere: a picture on another machine stays the text it is, since only to
            // look at it would sign the user in there.
            let image = path.is_absolute()
                && !glut::paths::is_remote(&path.to_string_lossy())
                && path.look().is_some_and(|meta| meta.is_file())
                && path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| {
                        matches!(
                            extension.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "gif" | "webp"
                        )
                    });
            image.then_some(path)
        })
        .collect()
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
    use super::image_paths;

    /// Quickly at that: nobody asks the network for the machine.
    #[cfg(windows)]
    #[test]
    fn a_picture_on_another_machine_stays_text() {
        for path in [
            r"\\server.invalid\share\a.png",
            "//server.invalid/share/a.png",
        ] {
            assert_eq!(image_paths(path, None), None, "{path}");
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
            image_paths(&escaped, None),
            Some(vec![one.clone(), two.clone()])
        );
        assert_eq!(
            image_paths(&format!("'{}'", one.display()), None),
            Some(vec![one.clone()])
        );
        assert_eq!(
            image_paths(&format!("look at {}", two.display()), None),
            None
        );
        assert_eq!(
            image_paths(&dir.join("gone.png").display().to_string(), None),
            None
        );
        assert_eq!(image_paths("relative.png", None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
