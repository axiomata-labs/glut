//! Which model a session goes on with, as every surface offers and reads it: the models at hand by provider, what
//! `/model` and `/effort` name, and a list to pick from by number where nothing better can be shown.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::Path;

use glut::Effort;
use glut::providers::catalog::{self, Plan};
use glut::providers::models::ModelInfo;
use glut::providers::{Providers, models};

use crate::session::Engine;
use crate::store::Session;

/// The word that leaves the thinking level to the owner's settings and the provider.
pub const DEFAULT_EFFORT: &str = "default";
/// How many models used lately join each provider's own in the list.
const MOST_RECENT: usize = 8;

/// How a list of models is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Newest,
    Cheapest,
    Largest,
}

impl Sort {
    /// The order after this one, round.
    pub fn next(self) -> Self {
        match self {
            Sort::Name => Sort::Newest,
            Sort::Newest => Sort::Cheapest,
            Sort::Cheapest => Sort::Largest,
            Sort::Largest => Sort::Name,
        }
    }

    /// How it is said in the language read now (T48).
    pub fn label(self) -> &'static str {
        let at = match self {
            Sort::Name => 0,
            Sort::Newest => 1,
            Sort::Cheapest => 2,
            Sort::Largest => 3,
        };
        crate::texts::t()
            .sort_names
            .get(at)
            .copied()
            .unwrap_or_default()
    }
}

/// What a model is sorted and filtered by.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Facts {
    pub created: Option<i64>,
    /// Input and output price per million tokens, added up.
    pub price: Option<f64>,
    pub window: Option<u32>,
    pub free: bool,
}

impl Facts {
    /// The facts of `model`.
    pub fn of(model: &ModelInfo) -> Self {
        Self {
            created: model.created,
            price: model
                .prices
                .map(|prices| prices.input_per_m + prices.output_per_m),
            window: model.context_window,
            free: model.free(),
        }
    }

    /// Where a model with these facts and `name` stands to another: what the list does not say comes last, and those
    /// that are level go by their name.
    pub fn compare(&self, name: &str, other: &Self, others: &str, sort: Sort) -> Ordering {
        let price = |facts: &Self| facts.price.unwrap_or(f64::INFINITY);
        match sort {
            Sort::Name => Ordering::Equal,
            // `None` is below any `Some` here.
            Sort::Newest => other.created.cmp(&self.created),
            Sort::Cheapest => price(self).total_cmp(&price(other)),
            Sort::Largest => other.window.cmp(&self.window),
        }
        .then_with(|| name.cmp(others))
    }
}

/// A model of one of the owner's providers, to pick.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub provider: String,
    pub model: String,
    /// Its window, its price (or that a subscription covers it), whether it reasons.
    pub about: String,
    pub facts: Facts,
    /// Whether the account may use it, as its provider says.
    pub usable: bool,
}

/// The models of provider `only`, or of all, from the lists kept of them; and the providers there is no list of. The
/// model an entry names itself is always among them. Reads files: not for a thread that draws.
pub fn offers(home: &Path, only: Option<&str>) -> (Vec<Offer>, Vec<String>) {
    let (mut offers, mut missing) = (Vec::new(), Vec::new());
    let Ok(list) = Providers::load(home) else {
        return (offers, missing);
    };
    let wanted = list
        .providers
        .iter()
        .filter(|(id, _)| only.is_none_or(|only| *id == only));
    for (id, entry) in wanted {
        let kept = models::cached(home, id, entry.root().trim_end_matches('/'));
        if kept.is_none() {
            missing.push(id.clone());
        }
        let listed = kept.as_ref().map_or(&[][..], |list| &list.models);
        let own = entry
            .model
            .iter()
            .filter(|own| !listed.iter().any(|model| model.id == **own));
        offers.extend(own.map(|model| Offer {
            provider: id.clone(),
            model: model.clone(),
            about: String::new(),
            facts: Facts::default(),
            usable: true,
        }));
        // A subscription's models cost no money per call (PV4): "plan" where a price would stand.
        let plan = catalog::known(&entry.kind).is_some_and(|known| known.plan != Plan::None);
        offers.extend(listed.iter().map(|model| Offer {
            provider: id.clone(),
            model: model.id.clone(),
            about: about(model, plan),
            facts: Facts::of(model),
            usable: kept.as_ref().is_none_or(|list| list.allows(&model.id)),
        }));
    }
    (offers, missing)
}

/// Those of `offers` that hold every one of `words`, in the order `sort`, the free ones alone where `free`: the ones
/// the account may use first.
pub fn picked_out<'a>(offers: &'a [Offer], words: &str, sort: Sort, free: bool) -> Vec<&'a Offer> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let mut found: Vec<&Offer> = offers
        .iter()
        .filter(|offer| !free || offer.facts.free)
        .filter(|offer| {
            let text = format!("{} {} {}", offer.provider, offer.model, offer.about).to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        })
        .collect();
    found.sort_by(|a, b| {
        b.usable
            .cmp(&a.usable)
            .then_with(|| a.facts.compare(&a.model, &b.facts, &b.model, sort))
    });
    found
}

/// A model's window, its price (or that a plan covers it, on a subscription) and whether it reasons.
pub fn about(model: &ModelInfo, plan: bool) -> String {
    let mut parts = Vec::new();
    if let Some(window) = model.context_window {
        parts.push(window_short(window));
    }
    if plan {
        parts.push(tr!(model_plan).to_owned());
    } else if let Some(prices) = model.prices {
        parts.push(format!(
            "{}/{}",
            glut::lang::usd(prices.input_per_m, 2),
            glut::lang::usd(prices.output_per_m, 2)
        ));
    }
    if model.reasoning == Some(true) {
        parts.push(tr!(model_reasons).into());
    }
    parts.join(" · ")
}

/// A window as its maker names it: 131072 is 128k, 200000 is 200k, 1048576 and 1000000 are 1M.
fn window_short(tokens: u32) -> String {
    let thousand = if tokens.is_multiple_of(1024) {
        1024
    } else {
        1000
    };
    let count = tokens / thousand;
    if count >= thousand && count.is_multiple_of(thousand) {
        format!("{}M", count / thousand)
    } else {
        format!("{count}k")
    }
}

/// The models by provider: each provider's own, then the ones the owner's sessions used lately, the one in use always
/// among them — any other by `/model <provider> <model>`. Reads files: not for a thread that draws.
pub fn at_hand(home: &Path, engine: &Engine) -> BTreeMap<String, Vec<String>> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // Whether the model joined the list, not there already.
    let add = |groups: &mut BTreeMap<String, Vec<String>>, provider: &str, model: &str| {
        let models = groups.entry(provider.to_owned()).or_default();
        let new = !models.iter().any(|known| known == model);
        if new {
            models.push(model.to_owned());
        }
        new
    };
    add(&mut groups, &engine.provider, engine.model_name());
    let providers = Providers::load(home).ok();
    if let Some(list) = &providers {
        for (id, entry) in &list.providers {
            if let Some(model) = &entry.model {
                add(&mut groups, id, model);
            }
        }
    }
    let mut heads = Session::heads(home);
    heads.sort_by_key(|head| std::cmp::Reverse(head.updated));
    let mut recent = 0;
    for head in heads {
        if recent == MOST_RECENT {
            break;
        }
        let (Some(provider), Some(model)) = (head.provider, head.model) else {
            continue;
        };
        // Only a provider still set up: a model of one removed would fail to start.
        let known = providers
            .as_ref()
            .is_some_and(|list| list.providers.contains_key(&provider));
        if known && add(&mut groups, &provider, &model) {
            recent += 1;
        }
    }
    groups
}

/// Whether the model in use can think harder or less: not where the provider's list says it does not reason.
pub fn reasons(home: &Path, engine: &Engine) -> bool {
    let listed = Providers::load(home).ok().and_then(|list| {
        let entry = list.providers.get(&engine.provider)?.clone();
        models::cached(home, &engine.provider, entry.root().trim_end_matches('/'))
    });
    listed
        .and_then(|list| {
            list.models
                .iter()
                .find(|model| model.id == engine.model_name())
                .and_then(|model| model.reasoning)
        })
        .unwrap_or(true)
}

/// The provider and the model `words` name after `/model`: `<provider> <model>` where the first is one of the owner's
/// providers, else a model of the one in use.
pub fn named(home: &Path, in_use: &str, words: &str) -> (String, String) {
    let known = |id: &str| Providers::load(home).is_ok_and(|list| list.providers.contains_key(id));
    match words.split_once(char::is_whitespace) {
        Some((provider, model)) if known(provider) => {
            (provider.to_owned(), model.trim().to_owned())
        }
        _ => (in_use.to_owned(), words.to_owned()),
    }
}

/// Every model of every provider set up, by its provider: those of the lists kept of them, and the one an entry names
/// itself. Reads files: not for a thread that draws.
pub fn all(home: &Path) -> Vec<(String, String)> {
    let Ok(list) = Providers::load(home) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (id, entry) in &list.providers {
        let listed = models::cached(home, id, entry.root().trim_end_matches('/'))
            .map(|list| list.models)
            .unwrap_or_default();
        let own = entry
            .model
            .iter()
            .filter(|own| !listed.iter().any(|model| model.id == **own));
        found.extend(own.map(|model| (id.clone(), model.clone())));
        found.extend(listed.iter().map(|model| (id.clone(), model.id.clone())));
    }
    found
}

/// What the model list kept of `provider` says to `word`: nothing where one is named just so, where none holds it or
/// there is no list — then the word is taken as the owner wrote it —, else the first `most` that hold it. An empty
/// word: the first of all. Reads a file: not for a thread that draws.
pub fn fitting(home: &Path, provider: &str, word: &str, most: usize) -> Vec<String> {
    let listed = Providers::load(home).ok().and_then(|list| {
        let entry = list.providers.get(provider)?.clone();
        models::cached(home, provider, entry.root().trim_end_matches('/'))
    });
    let ids: Vec<String> = listed
        .map(|list| list.models.into_iter().map(|model| model.id).collect())
        .unwrap_or_default();
    held_by(&ids, word, most)
}

fn held_by(ids: &[String], word: &str, most: usize) -> Vec<String> {
    if ids.iter().any(|id| id == word) {
        return Vec::new();
    }
    let word = word.to_lowercase();
    ids.iter()
        .filter(|id| id.to_lowercase().contains(&word))
        .take(most)
        .cloned()
        .collect()
}

/// The level `word` names after `/effort`: `None` for the default.
///
/// # Errors
///
/// Which levels there are, where it is none.
pub fn level(word: &str) -> Result<Option<Effort>, String> {
    match word {
        DEFAULT_EFFORT => Ok(None),
        level => Effort::parse_or_explain(level).map(Some),
    }
}

/// What a number typed after a command picks of `listed`, counted from 1.
pub fn picked<'a, T>(listed: &'a [T], word: &str) -> Option<&'a T> {
    let at = word.parse::<usize>().ok()?.checked_sub(1)?;
    listed.get(at)
}

/// `names` as a numbered list, the one at `current` marked, with `how` to pick at its end.
pub fn numbered(names: &[String], current: Option<usize>, how: &str) -> String {
    let mut lines: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(at, name)| {
            let mark = if current == Some(at) { "●" } else { " " };
            format!("{mark} {}. {name}", at + 1)
        })
        .collect();
    lines.push(how.to_owned());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::for_tests;

    #[test]
    fn a_window_reads_as_its_maker_names_it() {
        for (tokens, said) in [
            (131_072, "128k"),
            (200_000, "200k"),
            (1_048_576, "1M"),
            (1_000_000, "1M"),
            (1_050_000, "1050k"),
            (8_192, "8k"),
        ] {
            assert_eq!(window_short(tokens), said);
        }
    }

    #[test]
    fn models_are_found_by_every_word_and_stand_in_the_order_asked_for() {
        let offer = |model: &str, created, price: f64, usable| Offer {
            provider: "openrouter".into(),
            model: model.into(),
            about: "128k".into(),
            facts: Facts {
                created: Some(created),
                price: Some(price),
                window: Some(created as u32),
                free: price == 0.,
            },
            usable,
        };
        let offers = [
            offer("b/large", 3, 4., true),
            offer("a/small", 1, 0., true),
            offer("c/newest", 9, 1., false),
        ];
        let names = |words: &str, sort, free| -> Vec<&str> {
            picked_out(&offers, words, sort, free)
                .into_iter()
                .map(|offer| offer.model.as_str())
                .collect()
        };
        // One the account may not use never stands before one it may.
        assert_eq!(
            names("", Sort::Newest, false),
            ["b/large", "a/small", "c/newest"]
        );
        assert_eq!(
            names("", Sort::Cheapest, false),
            ["a/small", "b/large", "c/newest"]
        );
        assert_eq!(names("", Sort::Name, true), ["a/small"]);
        assert_eq!(names("ROUTER lar 128", Sort::Name, false), ["b/large"]);
        assert!(names("nothing", Sort::Name, false).is_empty());
    }

    #[test]
    fn the_model_in_use_is_always_at_hand_and_a_known_provider_may_stand_before_a_model() {
        let (parts, engine) = for_tests();
        let groups = at_hand(&parts.home, &engine);
        assert!(groups[&engine.provider].contains(&engine.model_name().to_owned()));
        let home = std::env::temp_dir().join(format!("glut-app-models-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        std::fs::write(
            home.join(".glut/providers.json"),
            r#"{"default":"or","providers":{"or":{"kind":"openrouter","model":"a/b"},"ol":{"kind":"ollama"}}}"#,
        )
        .unwrap();
        assert_eq!(named(&home, "or", "ol qwen"), ("ol".into(), "qwen".into()));
        assert_eq!(named(&home, "or", "c/d"), ("or".into(), "c/d".into()));
        assert_eq!(
            named(&home, "or", "no such"),
            ("or".into(), "no such".into()),
            "an unknown first word is part of the name"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_number_picks_from_the_list_it_was_shown_in() {
        let names = ["low".to_owned(), "high".to_owned()];
        assert_eq!(
            numbered(&names, Some(1), "/effort <n>"),
            "  1. low\n● 2. high\n/effort <n>"
        );
        assert_eq!(picked(&names, "2"), Some(&names[1]));
        assert_eq!(picked(&names, "0"), None);
        assert_eq!(picked(&names, "3"), None);
        assert_eq!(level("default"), Ok(None));
        assert_eq!(level("high"), Ok(Some(Effort::High)));
        assert!(level("much").is_err());
    }

    #[test]
    fn a_part_of_a_name_finds_the_models_and_a_whole_one_is_taken_as_it_is() {
        let ids = ["a/sonnet-5", "a/sonnet-5.6", "b/opus-5.6"].map(str::to_owned);
        assert_eq!(
            held_by(&ids, "Sonnet", 9),
            ["a/sonnet-5", "a/sonnet-5.6"],
            "whatever its case"
        );
        assert!(held_by(&ids, "a/sonnet-5", 9).is_empty(), "named just so");
        assert!(held_by(&ids, "c/new", 9).is_empty(), "not listed yet");
        assert_eq!(held_by(&ids, "", 2).len(), 2, "bounded");
    }
}
