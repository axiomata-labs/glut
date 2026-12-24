//! The library's reasons in the owner's language: why the gate asks, why a folder is refused. The library says them in
//! its own English words, which its log and the model read too; what the owner reads, a surface says again from the
//! catalog. A reason that is not in it stays as it is: an error of the system's, a note from a newer part of Glut.

/// `reason` in the language set, part by part (`; ` between them).
pub fn told(reason: &str) -> String {
    let catalog = crate::texts::t().reasons;
    let told: Vec<String> = parts(reason)
        .into_iter()
        .map(|part| told_from(catalog, part).unwrap_or_else(|| part.to_owned()))
        .collect();
    told.join("; ")
}

/// The parts of `reason`: a `; ` in a name, which the gate puts in backticks, parts nothing.
fn parts(reason: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut from, mut within) = (0, false);
    for (at, c) in reason.char_indices() {
        match c {
            '`' => within = !within,
            ';' if !within && reason[at..].starts_with("; ") => {
                parts.push(&reason[from..at]);
                from = at + 2;
            }
            _ => {}
        }
    }
    parts.push(&reason[from..]);
    parts
}

fn told_from(catalog: &[(&str, &str)], part: &str) -> Option<String> {
    catalog.iter().find_map(|(pattern, told)| {
        let found = fits(pattern, part)?;
        // Filled from the back, so a brace in what is put in stands for nothing.
        let mut places: Vec<(usize, &str, &str)> = found
            .iter()
            .filter_map(|(name, value)| Some((told.find(name)?, *name, *value)))
            .collect();
        places.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
        let mut out = (*told).to_owned();
        for (at, name, value) in places {
            out.replace_range(at..at + name.len(), value);
        }
        Some(out)
    })
}

/// What stands in `text` where `pattern` has its `{names}`; `None` where the words around them differ.
fn fits<'a>(pattern: &'a str, text: &'a str) -> Option<Vec<(&'a str, &'a str)>> {
    let Some((before, rest)) = pattern.split_once('{') else {
        return (pattern == text).then(Vec::new);
    };
    let (name, after) = rest.split_once('}')?;
    let name = &pattern[before.len()..before.len() + name.len() + 2];
    let text = text.strip_prefix(before)?;
    let next = after.split('{').next().unwrap_or_default();
    let at = match after.contains('{') {
        true => text.find(next)?,
        false => text.len().checked_sub(next.len())?,
    };
    if at == 0 || !text.is_char_boundary(at) {
        return None;
    }
    let mut found = vec![(name, &text[..at])];
    found.extend(fits(after, &text[at..])?);
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glut::lang::Lang;

    fn german(reason: &str) -> String {
        let catalog = crate::texts::of(Lang::De).reasons;
        told_from(catalog, reason).unwrap_or_else(|| reason.to_owned())
    }

    #[test]
    fn a_reason_is_told_with_what_it_names() {
        assert_eq!(
            german("it deletes recursively"),
            "löscht Ordner samt Inhalt"
        );
        assert_eq!(
            german("undo cannot bring back data/{what}"),
            "data/{what} käme nicht zurück"
        );
        assert!(
            german("undo cannot bring back lib: a repository of its own")
                .contains("lib käme nicht zurück: es ist")
        );
        assert!(german("undo cannot bring back the branch wip").starts_with("der Branch wip"));
        assert_eq!(
            german("rule Bash(make *) (the command writes out/a)"),
            "Regel Bash(make *) (der Befehl schreibt out/a)"
        );
        assert_eq!(german("rule Bash(make *)"), "Regel Bash(make *)");
        assert_eq!(
            german("~/a lies in the working folder ~ already: the run reaches it as a/…"),
            "~/a liegt schon im Arbeitsordner ~: Glut erreicht ihn als a/…"
        );
        assert!(
            german(
                "~/x reaches /usr/bin, whose files run as programs: never a folder beside the run"
            )
            .contains("Programm")
        );
        assert_eq!(
            parts("it deletes recursively; undo cannot bring back `x; it deletes a tag`"),
            [
                "it deletes recursively",
                "undo cannot bring back `x; it deletes a tag`"
            ]
        );
        for unknown in [
            "",
            "rule ",
            "a word of someone else's",
            "undo cannot bring back ",
        ] {
            assert_eq!(german(unknown), unknown);
        }
    }

    /// Every reason the gate can give is in every language's catalog, and each keeps what it names.
    #[test]
    fn every_reason_of_the_gate_is_told_in_every_language() {
        let of = |lang| crate::texts::of(lang).reasons;
        let english: Vec<&str> = of(Lang::De).iter().map(|(reason, _)| *reason).collect();
        for lang in Lang::ALL {
            let named: Vec<&str> = of(lang).iter().map(|(reason, _)| *reason).collect();
            assert_eq!(named, english, "{}", lang.code());
            for (reason, told) in of(lang) {
                for name in ["{what}", "{path}", "{place}"] {
                    let kept = reason.contains(name) == told.contains(name);
                    assert!(
                        kept || reason.starts_with("the rules cannot read it"),
                        "{}: {told}",
                        lang.code()
                    );
                }
            }
        }
        let gate = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../glut/src/permissions");
        for file in ["kinds.rs", "loss.rs", "mod.rs"] {
            let source = std::fs::read_to_string(gate.join(file)).unwrap();
            let source = source.split("#[cfg(test)]\nmod tests").next().unwrap();
            // Comments quote the reasons too, some over two lines.
            let code: Vec<&str> = source
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect();
            let source = code.join("\n");
            for said in source.split('"').skip(1).step_by(2) {
                let a_reason = ["it ", "a command it hides ", "undo cannot "]
                    .iter()
                    .any(|start| said.starts_with(start))
                    || said.starts_with("git ")
                        && (said.ends_with(" away") || said.contains(" publishes"));
                if a_reason {
                    let named = said.replace("{}", "x");
                    assert!(
                        told_from(of(Lang::De), &named).is_some(),
                        "{file}: {said:?} is in no catalog"
                    );
                }
            }
        }
    }
}
