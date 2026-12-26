//! What Glut spent, month by month: every answer of a model is one line of `~/.glut/spending/<year>-<month>.jsonl`,
//! written where the answer comes in ([`Books`], kept by the [`crate::Model`] itself). So nothing is left out — a
//! turn, a subagent, a summary, a plan's run at night — and nothing counted twice. A model on this machine or
//! in its network costs nothing and is in no books, unless the owner gave it a price; nor is an answer called off
//! before its end, whose usage no provider tells, nor the one short answer of `glut providers test`.
//!
//! Every Glut process appends to the same file, and a [`Reader`] reads on from where it was. Like the count of what
//! Glut lean saves, the books are best-effort: a line that cannot be written is left out, never a reason for a call
//! to fail. They tell and warn; what stops a session is its budget.

use std::collections::BTreeMap;
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};

use crate::config::Prices;
use crate::model::Usage;

/// The folder's name in `~/.glut`.
pub const FOLDER: &str = "spending";

/// The most a [`Reader`] takes of a file at once: more than a month of answers without a pause.
const MOST_BYTES: u64 = 256 * 1024 * 1024;

/// One answer of a model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub at: DateTime<Utc>,
    /// The provider's id in `providers.json`, or the host of a one-off `--base-url`.
    pub provider: String,
    pub model: String,
    /// What it cost; `None` where the model has no known price, or a subscription pays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd: Option<f64>,
    /// Its tokens as a token budget counts them (cache reads excluded).
    pub tokens: u64,
}

/// Where a model writes down what its answers cost.
#[derive(Debug, Clone)]
pub struct Books {
    folder: PathBuf,
    provider: String,
    prices: Option<Prices>,
}

impl Books {
    /// The books below `home` for a model of `provider` at `prices` (`None`: unknown, or a subscription pays).
    pub fn new(home: &Path, provider: impl Into<String>, prices: Option<Prices>) -> Self {
        Self {
            folder: folder(home),
            provider: provider.into(),
            prices,
        }
    }

    /// Whether an answer counted here has a price.
    pub(crate) fn priced(&self) -> bool {
        self.prices.is_some()
    }

    /// Writes down an answer of `model` that used `usage`. One that used nothing is none.
    pub fn count(&self, model: &str, usage: &Usage) {
        if *usage == Usage::default() {
            return;
        }
        let entry = Entry {
            at: Utc::now(),
            provider: self.provider.clone(),
            model: model.to_owned(),
            usd: self.prices.map(|prices| prices.cost_usd(usage)),
            tokens: usage.budgeted_tokens(),
        };
        let _ = record(&self.folder, &entry);
    }
}

fn folder(home: &Path) -> PathBuf {
    home.join(crate::providers::DIR).join(FOLDER)
}

fn file(folder: &Path, month: &str) -> PathBuf {
    folder.join(format!("{month}.jsonl"))
}

/// The month `at` falls in where the owner is, as its file is named (`2026-12`).
pub fn month(at: DateTime<Utc>) -> String {
    at.with_timezone(&Local).format("%Y-%m").to_string()
}

fn record(folder: &Path, entry: &Entry) -> io::Result<()> {
    let mut line = serde_json::to_string(entry).map_err(io::Error::other)?;
    line.push('\n');
    crate::own::make_dir_all(folder)?;
    let path = file(folder, &month(entry.at));
    // One write of one short line: what several processes append does not mix.
    crate::lean::open_own(&path, crate::own::options().create(true).append(true))?
        .write_all(line.as_bytes())
}

/// What some answers came to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Sum {
    pub usd: f64,
    pub answers: u64,
    pub tokens: u64,
    /// The tokens among them nobody knows a price for: a subscription's, a local model's.
    pub unpriced: u64,
}

impl Sum {
    fn add(&mut self, entry: &Entry) {
        self.answers += 1;
        self.tokens = self.tokens.saturating_add(entry.tokens);
        // A sum a broken line made "not a number" would stay one for the month.
        match entry.usd.filter(|usd| usd.is_finite() && *usd >= 0.0) {
            Some(usd) => self.usd += usd,
            None => self.unpriced = self.unpriced.saturating_add(entry.tokens),
        }
    }
}

/// What was spent in a month.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spent {
    pub all: Sum,
    /// By provider and model.
    pub models: BTreeMap<(String, String), Sum>,
}

impl Spent {
    fn add(&mut self, entry: Entry) {
        self.all.add(&entry);
        let model = (entry.provider.clone(), entry.model.clone());
        self.models.entry(model).or_default().add(&entry);
    }

    /// The models, the dearest first, those without a price by their tokens after them.
    pub fn dearest(&self) -> Vec<(&(String, String), &Sum)> {
        let mut models: Vec<_> = self.models.iter().collect();
        models.sort_by(|(_, one), (_, other)| {
            let money = other.usd.total_cmp(&one.usd);
            money.then(other.tokens.cmp(&one.tokens))
        });
        models
    }
}

/// Reads what this month came to, on from where it stopped: asked after every turn, it reads what is new.
#[derive(Debug)]
pub struct Reader {
    folder: PathBuf,
    month: String,
    read: u64,
    spent: Spent,
}

impl Reader {
    pub fn new(home: &Path) -> Self {
        Self {
            folder: folder(home),
            month: String::new(),
            read: 0,
            spent: Spent::default(),
        }
    }

    /// The month it stands in (`2026-12`).
    pub fn month(&self) -> &str {
        &self.month
    }

    /// What was spent this month so far, by every Glut on this machine.
    pub fn now(&mut self) -> &Spent {
        self.at(month(Utc::now()))
    }

    fn at(&mut self, month: String) -> &Spent {
        if month != self.month {
            (self.month, self.read, self.spent) = (month, 0, Spent::default());
        }
        let _ = self.read_on();
        &self.spent
    }

    fn read_on(&mut self) -> io::Result<()> {
        let path = file(&self.folder, &self.month);
        let mut file = crate::lean::open_own(&path, crate::own::options().read(true))?;
        // Shorter than what was read: another file, read from its start.
        if file.metadata()?.len() < self.read {
            (self.read, self.spent) = (0, Spent::default());
        }
        file.seek(SeekFrom::Start(self.read))?;
        let mut bytes = Vec::new();
        file.take(MOST_BYTES).read_to_end(&mut bytes)?;
        // The last line may still be on its way.
        let whole = bytes.iter().rposition(|byte| *byte == b'\n');
        let whole = &bytes[..whole.map_or(0, |at| at + 1)];
        self.read += whole.len() as u64;
        for line in whole.split(|byte| *byte == b'\n') {
            if let Ok(entry) = serde_json::from_slice(line) {
                self.spent.add(entry);
            }
        }
        Ok(())
    }
}

/// What was spent in `month` (`2026-12`).
pub fn read(home: &Path, month: &str) -> Spent {
    let mut reader = Reader::new(home);
    if is_month(month) {
        reader.at(month.to_owned());
    }
    reader.spent
}

/// Whether `name` is a month as [`month`] writes it: it becomes a file's name.
pub fn is_month(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && (bytes[..4].iter().chain(&bytes[5..])).all(u8::is_ascii_digit)
}

/// The months something was written down in, the newest first.
pub fn months(home: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder(home)).into_iter().flatten();
    let names = files.flatten().filter_map(|file| {
        let name = file.file_name().into_string().ok()?;
        let month = name.strip_suffix(".jsonl")?;
        is_month(month).then(|| month.to_owned())
    });
    let mut months: Vec<String> = names.collect();
    months.sort_unstable_by(|one, other| other.cmp(one));
    months
}

/// How many months are kept, the one under way among them.
const KEPT_MONTHS: usize = 24;

/// `glut clean`'s pass over the books: the months past [`KEPT_MONTHS`] go; `dry` only counts them.
pub fn clean(home: &Path, dry: bool) -> crate::clean::Tally {
    let mut tally = crate::clean::Tally::new("spending", None);
    for (at, month) in months(home).iter().enumerate() {
        let path = file(&folder(home), month);
        let size = crate::clean::size_of(&path);
        tally.count += 1;
        tally.bytes += size;
        if at >= KEPT_MONTHS && (dry || std::fs::remove_file(&path).is_ok()) {
            tally.freeable_count += 1;
            tally.freeable_bytes += size;
        }
    }
    tally
}

#[cfg(test)]
mod tests {
    use super::*;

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

    const PRICES: Prices = Prices {
        input_per_m: 1.0,
        cached_input_per_m: Some(0.1),
        output_per_m: 10.0,
    };

    fn used(input: u64, cached: u64, output: u64) -> Usage {
        Usage {
            input_tokens: input,
            cached_input_tokens: cached,
            output_tokens: output,
        }
    }

    #[test]
    fn a_month_is_summed_by_model_and_read_on_from_where_it_was() {
        let home = Home::new("sum");
        let mut reader = Reader::new(home.path());
        assert_eq!(reader.now(), &Spent::default(), "nothing written yet");

        let paid = Books::new(home.path(), "openrouter", Some(PRICES));
        let plan = Books::new(home.path(), "chatgpt", None);
        paid.count("big", &used(1_000_000, 0, 100_000));
        paid.count("small", &used(1_000_000, 1_000_000, 0));
        paid.count("small", &Usage::default());
        plan.count("gpt", &used(500, 0, 500));
        let spent = reader.now().clone();
        assert!((spent.all.usd - 2.1).abs() < 1e-9, "{spent:?}");
        assert_eq!((spent.all.answers, spent.all.unpriced), (3, 1_000));
        let dearest: Vec<&str> = spent
            .dearest()
            .iter()
            .map(|((_, model), _)| &**model)
            .collect();
        assert_eq!(dearest, ["big", "small", "gpt"]);

        // Another Glut writes on, a line of it still on its way.
        paid.count("big", &used(1_000_000, 0, 0));
        let path = file(&folder(home.path()), reader.month());
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        let half = r#"{"at":"2026-12-25T10:00:00Z","provider":"p","model":"m","usd":4.0,"#;
        log.write_all(half.as_bytes()).unwrap();
        assert!((reader.now().all.usd - 3.1).abs() < 1e-9);
        log.write_all(b"\"tokens\":1}\nno line\n").unwrap();
        assert!((reader.now().all.usd - 7.1).abs() < 1e-9);
        assert_eq!(reader.now().all.answers, 5);
        assert_eq!(&read(home.path(), &month(Utc::now())), reader.now());
    }

    #[test]
    fn months_are_files_of_their_own() {
        let home = Home::new("months");
        let entry = |at: &str, usd: f64| Entry {
            at: at.parse().unwrap(),
            provider: "p".into(),
            model: "m".into(),
            usd: Some(usd),
            tokens: 1,
        };
        let books = folder(home.path());
        record(&books, &entry("2026-11-15T12:00:00Z", 1.0)).unwrap();
        record(&books, &entry("2026-12-15T12:00:00Z", 2.0)).unwrap();
        std::fs::write(books.join("notes.txt"), "mine").unwrap();
        assert_eq!(months(home.path()), ["2026-12", "2026-11"]);
        assert_eq!(read(home.path(), "2026-11").all.usd, 1.0);
        assert_eq!(read(home.path(), "../../x"), Spent::default());
        let mut reader = Reader::new(home.path());
        assert_eq!(reader.at("2026-11".into()).all.usd, 1.0);
        assert_eq!(reader.at("2026-12".into()).all.usd, 2.0);

        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file(&books, "2026-12")), 0o600);
        assert_eq!(mode(&books), 0o700);
    }

    #[test]
    fn two_years_are_kept() {
        let home = Home::new("years");
        let books = folder(home.path());
        std::fs::create_dir_all(&books).unwrap();
        for month in 1..=12 {
            for year in 2024..=2026 {
                std::fs::write(file(&books, &format!("{year}-{month:02}")), "x\n").unwrap();
            }
        }
        assert_eq!(clean(home.path(), true).freeable_count, 12);
        assert_eq!(months(home.path()).len(), 36);
        let tally = clean(home.path(), false);
        assert_eq!((tally.count, tally.freeable_bytes), (36, 24));
        let left = months(home.path());
        assert_eq!((left.len(), left[23].as_str()), (24, "2025-01"));
    }

    #[test]
    fn a_line_without_a_real_price_spoils_no_sum() {
        let mut spent = Spent::default();
        for usd in [Some(1.5), Some(-3.0), Some(f64::INFINITY), None] {
            spent.add(Entry {
                at: Utc::now(),
                provider: "p".into(),
                model: "m".into(),
                usd,
                tokens: 10,
            });
        }
        assert_eq!((spent.all.usd, spent.all.unpriced), (1.5, 30));
    }
}
