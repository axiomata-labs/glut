//! A server's question (T67, MCP `elicitation/create`) as every surface says it: who asks, what is wrong with a value
//! typed into its form, what became of it, and its page opened. How a form is filled in is each surface's own; what a
//! field takes is `glut::mcp::elicit`'s.

use glut::mcp::elicit::{Asked, Problem, Reply};

use crate::text::{Tone, clean, cut};

/// The most characters of a name a server or a subagent chose.
const NAME_CHARS: usize = 40;
/// The most characters of the name of a field that asks for a secret.
const FIELD_CHARS: usize = 60;

/// Who asks: the server, and the subagent it asks during.
pub fn title(asked: &Asked) -> String {
    let server = cut(&clean(&asked.server), NAME_CHARS);
    match &asked.from {
        Some(from) => tr!(
            form_title_from,
            from = cut(&clean(from), NAME_CHARS),
            server = server
        ),
        None => tr!(form_title, server = server),
    }
}

/// What is wrong with the value of the field `field`.
pub fn problem(field: &str, problem: &Problem) -> String {
    let number = |n: f64| glut::lang::decimal(n, if n.fract() == 0.0 { 0 } else { 2 });
    match problem {
        Problem::Required => tr!(form_required, field = field),
        Problem::TooShort(n) => tr!(form_too_short, field = field, n = n),
        Problem::TooLong(n) => tr!(form_too_long, field = field, n = n),
        Problem::NotEmail => tr!(form_not_email, field = field),
        Problem::NotUri => tr!(form_not_uri, field = field),
        Problem::NotDate => tr!(form_not_date, field = field),
        Problem::NotDateTime => tr!(form_not_date_time, field = field),
        Problem::NotNumber => tr!(form_not_number, field = field),
        Problem::NotInteger => tr!(form_not_integer, field = field),
        Problem::Below(n) => tr!(form_below, field = field, n = number(*n)),
        Problem::Above(n) => tr!(form_above, field = field, n = number(*n)),
        Problem::TooFew(n) => tr!(form_too_few, field = field, n = n),
        Problem::TooMany(n) => tr!(form_too_many, field = field, n = n),
    }
}

/// What the owner is told of a form whose field `field` reads like a secret: it is declined unshown.
pub fn secret(server: &str, field: &str) -> String {
    tr!(
        form_secret,
        server = clean(server),
        field = cut(&clean(field), FIELD_CHARS)
    )
}

/// What went to `server` — never the values, which are the owner's.
pub fn answered(server: &str, reply: &Reply) -> String {
    let server = clean(server);
    match reply {
        Reply::Accept(_) => tr!(form_sent, server = server),
        Reply::Decline => tr!(form_declined, server = server),
        Reply::Cancel => tr!(form_cancelled, server = server),
    }
}

/// Opens the page at `url` that `server` asks the owner to visit, and what to say of it: over SSH the owner's browser
/// is on another machine, so the address stands whole, to open there. Waits for the program that opens it.
pub fn open_page(server: &str, url: &str) -> (String, Tone) {
    let server = clean(server);
    if glut::oauth::open_in_browser(url) {
        let host = glut::mcp::elicit::host_of(url);
        (tr!(page_opened, server = server, host = host), Tone::Quiet)
    } else {
        (
            tr!(page_open_yourself, server = server, url = clean(url)),
            Tone::Heed,
        )
    }
}

#[cfg(test)]
mod tests {
    use glut::mcp::elicit::What;

    use super::*;

    #[test]
    fn a_servers_name_and_its_fields_are_cleaned_and_cut() {
        let asked = Asked {
            server: format!("mail\u{202e}{}", "x".repeat(80)),
            from: None,
            what: What::Secret {
                field: String::new(),
            },
        };
        let title = title(&asked);
        assert!(!title.contains('\u{202e}') && title.chars().count() < 70);
        let said = secret("mail", &"password ".repeat(40));
        assert!(
            said.contains("password") && said.chars().count() < 300,
            "{said}"
        );
    }

    #[test]
    fn a_problem_names_its_field_and_a_whole_number_has_no_decimals() {
        let said = problem("Age", &Problem::Above(150.0));
        assert!(said.contains("Age") && said.contains("150"), "{said}");
        assert!(!said.contains("150.0") && !said.contains("150,0"), "{said}");
    }
}
