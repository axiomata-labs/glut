//! What the month cost, every session on this machine together (`/spending`, `glut spending`), and the owner's word at
//! which sum they want to hear of it. The books are the library's ([`glut::spending`]); nothing here stops anything —
//! that is the budget's (`/budget`).

use std::path::Path;

use glut::spending::{self, Reader, Spent, Sum};
use serde::{Deserialize, Serialize};

use crate::budget;
use crate::looping::tokens_shown;
use crate::prefs::{self, Prefs};
use crate::said::Said;
use crate::text;

/// The most a warning may stand at, in USD a month.
pub const MOST_USD: f64 = 100_000.0;

/// The most models a month names, the dearest first.
const MOST_MODELS: usize = 8;

/// The parts of the sum the owner is told at, in percent.
const TOLD_AT: [u32; 2] = [80, 100];

/// What the owner was told last: once a month for each of [`TOLD_AT`], whichever session finds it first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub month: String,
    pub percent: u32,
}

/// What was told as the file has it: one a hand spoiled is as none, and spoils no other preference.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Told>, D::Error> {
    let told = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(told).ok())
}

/// `/spending`: alone this month, with a month that one; `warn <usd>` and `warn off` keep when the owner is told.
pub fn command(home: &Path, rest: &str) -> Said {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let bad = || tr!(spending_bad, most = budget::money(MOST_USD));
    match words[..] {
        [] => Ok(this_month(home)),
        ["warn"] => Ok(warning(home, spent_now(home).all.usd)),
        ["warn", "off"] => {
            prefs::set_spending_warn(home, None, None)?;
            Ok(tr!(spending_warn_off).to_owned())
        }
        ["warn", usd] => {
            let limit = budget::usd_up_to(usd, MOST_USD).ok_or_else(bad)?;
            let mut reader = Reader::new(home);
            let usd = reader.now().all.usd;
            // What is past already they read here, and not again a turn later.
            let told = share(usd, limit).map(|percent| Told {
                month: reader.month().to_owned(),
                percent,
            });
            prefs::set_spending_warn(home, Some(limit), told)?;
            Ok(tr!(
                spending_warn_set,
                near = budget::money(limit * f64::from(TOLD_AT[0]) / 100.0),
                limit = budget::money(limit),
                usd = shown(usd)
            ))
        }
        [month] if spending::is_month(month) => Ok(of_month(month, &spending::read(home, month))),
        _ => Err(bad()),
    }
}

/// `glut spending`: [`command`] in the shell.
pub fn headless(words: &[String]) -> std::process::ExitCode {
    let home = glut::permissions::settings::home_dir().map_err(|err| err.to_string());
    match home.and_then(|home| command(&home, &words.join(" "))) {
        Ok(said) => {
            println!("{said}");
            std::process::ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("glut spending: {reason}");
            std::process::ExitCode::from(1)
        }
    }
}

/// What this month came to so far.
pub fn spent_now(home: &Path) -> Spent {
    Reader::new(home).now().clone()
}

fn this_month(home: &Path) -> String {
    let mut reader = Reader::new(home);
    let spent = reader.now().clone();
    let month = reader.month();
    let mut said = of_month(month, &spent);
    let before = spending::months(home);
    if let Some(before) = before.iter().find(|name| name.as_str() < month) {
        let usd = shown(spending::read(home, before).all.usd);
        said.push_str(&format!(
            "\n{}",
            tr!(spending_before, month = before, usd = usd)
        ));
    }
    format!("{said}\n{}", warning(home, spent.all.usd))
}

fn of_month(month: &str, spent: &Spent) -> String {
    if spent.all.answers == 0 {
        return tr!(spending_none, month = month);
    }
    let models = spent.dearest();
    let (named, rest) = models.split_at(models.len().min(MOST_MODELS));
    let usd = amount(&spent.all);
    let mut said = tr!(
        spending_month,
        month = month,
        usd = usd,
        n = spent.all.answers
    );
    for ((provider, model), sum) in named {
        let (provider, model) = (text::clean(provider), text::clean(model));
        said.push_str(&format!("\n  {provider} · {model}: {}", amount(sum)));
    }
    if !rest.is_empty() {
        let mut sum = Sum::default();
        for (_, one) in rest {
            sum.usd += one.usd;
            sum.unpriced += one.unpriced;
        }
        let more = tr!(spending_more, n = rest.len(), usd = amount(&sum));
        said.push_str(&format!("\n  {more}"));
    }
    said
}

/// Money as the books show it: what was spent never reads as nothing.
pub fn shown(usd: f64) -> String {
    if usd > 0.0 && usd < 0.005 {
        return format!("< {}", glut::lang::usd(0.01, 2));
    }
    budget::money(usd)
}

/// Money, and the tokens nobody knows a price for.
fn amount(sum: &Sum) -> String {
    let tokens = || tr!(spending_tokens, n = tokens_shown(sum.unpriced));
    match (sum.usd > 0.0, sum.unpriced > 0) {
        (false, true) => tokens(),
        (true, true) => format!("{} + {}", shown(sum.usd), tokens()),
        _ => shown(sum.usd),
    }
}

/// When the owner is told, and how near the month is.
fn warning(home: &Path, usd: f64) -> String {
    match Prefs::load(home).spending_limit() {
        None => tr!(spending_warns_none).to_owned(),
        Some(limit) => tr!(
            spending_warns,
            limit = budget::money(limit),
            percent = (usd / limit * 100.0).floor()
        ),
    }
}

/// The highest of [`TOLD_AT`] that `usd` reached of `limit`.
fn share(usd: f64, limit: f64) -> Option<u32> {
    let reached = |percent: &u32| usd >= limit * f64::from(*percent) / 100.0;
    TOLD_AT.into_iter().rev().find(reached)
}

/// Looks for a surface, after each turn of any of its sessions, whether the month came near the sum the owner wants to
/// hear about: what a plan's run at night spent is said after the first turn of the day. One for the whole surface,
/// which says it in the session they look at: told once, it must not stand where nobody reads it.
#[derive(Debug, Default)]
pub struct Watch(Option<Reader>);

impl Watch {
    /// The line for the owner, once for each part of the sum. Without a sum of theirs nothing is read.
    pub fn news(&mut self, home: &Path) -> Option<String> {
        let prefs = Prefs::load(home);
        let limit = prefs.spending_limit()?;
        let reader = self.0.get_or_insert_with(|| Reader::new(home));
        let usd = reader.now().all.usd;
        let percent = share(usd, limit)?;
        let month = reader.month();
        let known = prefs.spending_told.filter(|told| told.month == month);
        if known.is_some_and(|told| told.percent >= percent) {
            return None;
        }
        // Not kept, it would be said after every turn.
        let told = Told {
            month: month.to_owned(),
            percent,
        };
        prefs::set_spending_told(home, told).ok()?;
        let (usd, limit) = (budget::money(usd), budget::money(limit));
        Some(if percent >= 100 {
            tr!(spending_reached, usd = usd, limit = limit)
        } else {
            tr!(spending_near, usd = usd, limit = limit)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beside::testing::pays;
    use glut::spending::Books;

    /// A home of the test's own, gone with it.
    struct Home(std::path::PathBuf);

    impl Home {
        fn new(tag: &str) -> Self {
            let name = format!("glut-spending-{tag}-{}", std::process::id());
            let home = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&home);
            std::fs::create_dir_all(&home).unwrap();
            Self(home)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_month_is_told_with_its_models_and_when_a_warning_comes() {
        let home = Home::new("said");
        let home = home.path();
        let month = glut::spending::month(chrono::Utc::now());
        let said = command(home, "").unwrap();
        assert!(
            said.starts_with(&format!("{month}: nothing spent\nno warning")),
            "{said}"
        );
        pays(home, 12);
        let usage = glut::Usage {
            input_tokens: 5_000,
            ..Default::default()
        };
        Books::new(home, "chatgpt", None).count("gpt", &usage);
        for model in 0..9 {
            Books::new(home, "zen", None).count(&format!("m{model}"), &usage);
        }
        let said = command(home, "").unwrap();
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(
            lines[0],
            format!("{month}: $12 + 50k tokens without a price (answers: 11)")
        );
        assert_eq!(lines[1], "  openrouter · big: $12");
        assert_eq!(lines[2], "  chatgpt · gpt: 5k tokens without a price");
        assert_eq!(lines[9], "  3 more: 15k tokens without a price");
        assert_eq!(command(home, &month).unwrap(), lines[..10].join("\n"));
        for bad in [
            "2026",
            "12/2026",
            "../../etc",
            "warn",
            "warn 0",
            "warn x",
            "off",
            "warn 5 now",
        ] {
            assert_eq!(command(home, bad).is_err(), bad != "warn", "{bad}");
        }
    }

    #[test]
    fn what_was_spent_never_reads_as_nothing() {
        for (usd, said) in [
            (0.0, "$0"),
            (0.0001, "< $0.01"),
            (0.005, "$0.01"),
            (3.2, "$3.2"),
        ] {
            assert_eq!(shown(usd), said);
        }
    }

    #[test]
    fn the_owner_is_told_once_near_the_sum_and_once_past_it() {
        let home = Home::new("told");
        let home = home.path();
        let (mut watch, mut other) = (Watch::default(), Watch::default());
        pays(home, 7);
        assert_eq!(watch.news(home), None, "no sum, no word");
        let said = command(home, "warn 10").unwrap();
        assert!(
            said.contains("$8") && said.contains("$10") && said.contains("$7"),
            "{said}"
        );
        assert_eq!(watch.news(home), None);
        pays(home, 1);
        assert!(watch.news(home).unwrap().contains("$8"));
        assert_eq!((watch.news(home), other.news(home)), (None, None));
        pays(home, 3);
        assert!(other.news(home).unwrap().contains("$11"));
        assert_eq!((watch.news(home), other.news(home)), (None, None));

        // Set below what is spent already, that was said by the command itself.
        command(home, "warn 5").unwrap();
        assert_eq!(watch.news(home), None);
        // Raised, the new sum counts from its own parts.
        command(home, "warn 20").unwrap();
        pays(home, 6);
        assert!(watch.news(home).unwrap().contains("$17"));
        command(home, "warn off").unwrap();
        pays(home, 60);
        assert_eq!(watch.news(home), None);
        // Another month begins anew.
        command(home, "warn 20").unwrap();
        let told = Told {
            month: "2020-01".into(),
            percent: 100,
        };
        prefs::set_spending_told(home, told).unwrap();
        assert!(watch.news(home).is_some());
    }

    #[tokio::test]
    async fn every_answer_of_a_sessions_model_is_in_the_books_once() {
        use crate::beside::testing::{says, session};
        use glut::ChatModel as _;
        let script = [("go", vec![(0, says("One.")), (0, says("Two."))])];
        let (mut parts, scripted, _reports, _heard) = session(script.into()).await;
        // The engine as every session has it made, of a provider of the owner's.
        let root = &scripted.endpoint.base_url;
        let own = serde_json::json!({"credentialStore": "file", "providers": {
            "own": {"kind": "openai-compatible", "root": root, "model": "m", "key": false}
        }});
        let folder = parts.home.join(".glut");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("providers.json"), own.to_string()).unwrap();
        let prices = glut::Prices {
            input_per_m: 1.0,
            cached_input_per_m: None,
            output_per_m: 1.0,
        };
        parts.owner_prices.insert("m".into(), prices);
        let engine = crate::session::engine(&parts, Some("own"), None, None).await;
        let model = engine.unwrap().0.model;
        let messages = [glut::Message::user("go")];
        model.complete(&messages, &[], None).await.unwrap();
        let mut heard = |_: glut::model::Piece<'_>| {};
        let streamed = model.complete_streaming(&messages, &[], None, &mut heard);
        streamed.await.unwrap();
        model.warm(&messages, &[]).await.unwrap();
        let spent = spent_now(&parts.home);
        assert_eq!((spent.all.answers, spent.all.tokens), (3, 12));
        assert!((spent.all.usd - 12e-6).abs() < 1e-12);
        let named = ("own".to_owned(), "m".to_owned());
        assert_eq!(spent.models.keys().collect::<Vec<_>>(), [&named]);
        let _ = std::fs::remove_dir_all(&parts.home);
    }
}
