//! A command line as Windows hands it to a program: one text, which every program takes apart by itself. Glut's own
//! programs between it and a command hand on what stands behind their arguments as it was written: taken apart and put
//! together again, a command's quotes could end up elsewhere (`cmd /s /c "…"`).

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const DASHES: [u16; 2] = [b'-' as u16; 2];

fn is_blank(unit: u16) -> bool {
    unit == u16::from(b' ') || unit == u16::from(b'\t')
}

fn trimmed(line: &[u16]) -> &[u16] {
    let blanks = line.iter().take_while(|unit| is_blank(**unit)).count();
    &line[blanks..]
}

/// The program `line` begins with, without its quotes, and all that follows it. A program's name is read by a rule of
/// its own: between two quotes, or up to the first blank; a backslash in it is only that.
pub(super) fn split_program(line: &[u16]) -> (&[u16], &[u16]) {
    match line {
        [QUOTE, inside @ ..] => {
            let end = inside.iter().position(|unit| *unit == QUOTE);
            let end = end.unwrap_or(inside.len());
            (&inside[..end], inside.get(end + 1..).unwrap_or_default())
        }
        _ => {
            let end = line.iter().position(|unit| is_blank(*unit));
            line.split_at(end.unwrap_or(line.len()))
        }
    }
}

/// How long the argument is that `line` begins with, its quotes and backslashes counted.
fn argument(line: &[u16]) -> usize {
    let (mut quoted, mut backslashes) = (false, 0);
    for (at, unit) in line.iter().enumerate() {
        match *unit {
            BACKSLASH => backslashes += 1,
            unit => {
                // An odd number of backslashes makes the quote behind them a letter like any.
                if unit == QUOTE && backslashes % 2 == 0 {
                    quoted = !quoted;
                } else if is_blank(unit) && !quoted {
                    return at;
                }
                backslashes = 0;
            }
        }
    }
    line.len()
}

/// What follows the first argument `--` of `line`, as it was written; `None` where there is no such argument.
pub(super) fn behind_dashes(line: &[u16]) -> Option<&[u16]> {
    let mut rest = trimmed(split_program(line).1);
    while !rest.is_empty() {
        let (argument, more) = rest.split_at(argument(rest));
        rest = trimmed(more);
        if argument == DASHES {
            return Some(rest);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn behind(line: &str) -> Option<String> {
        behind_dashes(&units(line)).map(|rest| String::from_utf16(rest).unwrap())
    }

    #[test]
    fn a_command_is_handed_on_as_it_was_written() {
        for (line, handed) in [
            (
                r#"glut --start plan -- "C:\a b\cmd.exe" /s /c ""x" & "y"""#,
                r#""C:\a b\cmd.exe" /s /c ""x" & "y"""#,
            ),
            (
                r#""C:\Program Files\glut.exe" --start "C:\a b\plan" -- pwsh -Command "a -- b""#,
                r#"pwsh -Command "a -- b""#,
            ),
            ("glut\t--start\tplan\t--\tpwsh  ", "pwsh  "),
            // Dashes that are part of an argument are none of ours, whatever quotes stand in it.
            (r#"glut "a -- b" c\" -- d" -- e"#, r#"d" -- e"#),
            (r#"glut "ends in a backslash\\" -- e"#, "e"),
            (r#"glut "a \" -- b" -- e"#, "e"),
            ("glut ---- x--y -- e", "e"),
            ("glut --", ""),
        ] {
            assert_eq!(behind(line).as_deref(), Some(handed), "{line}");
        }
        for line in [
            "",
            "glut",
            "glut --start plan",
            r#"glut "--start -- plan"#,
            "-- a",
        ] {
            assert_eq!(behind(line), None, "{line}");
        }
    }

    #[test]
    fn a_program_is_told_from_its_arguments() {
        for (line, program, rest) in [
            (r#""C:\a b\x.exe" -c "d""#, r"C:\a b\x.exe", r#" -c "d""#),
            (r#""C:\a b\" -c"#, r"C:\a b\", " -c"),
            (r"C:\x.exe -c", r"C:\x.exe", " -c"),
            ("x", "x", ""),
            (r#""x"#, "x", ""),
            ("", "", ""),
        ] {
            let line = units(line);
            let (found, more) = split_program(&line);
            assert_eq!((found, more), (&*units(program), &*units(rest)));
        }
    }
}
