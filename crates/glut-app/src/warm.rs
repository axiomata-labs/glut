//! Keeping a resting session's prompt cache warm (T36e): while a session that has worked
//! rests, its last request goes out again about every four and a half minutes — answered as briefly as the provider
//! allows, read from its cache, which renews the entry — for at most half an hour. A new turn, a closed pane, another
//! session end it.
//!
//! Where the owner wants it (`/cache compact on`), the older part of a long conversation is summarised once the cache
//! ran out: the next turn would read all of it anew at full price. Not before, for until then going on is cheap, and
//! the summary's own call reads nothing from the cache. The summary waits, and the conversation stays whole until the
//! next turn begins. Off by default: it costs a call the owner may never use, and keeps less than what it stands for.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use glut::compact::Compacted;
use glut::{Ahead, ChatModel, Message, Model, ToolSpec};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::prefs::{self, Prefs};
use crate::said::Said;
use crate::session::{Engine, Parts, Report};

/// How often a resting session's cache is read again: inside the five minutes a provider keeps it, with room for the
/// call itself.
pub const EVERY: Duration = Duration::from_secs(270);
/// How many times at most: about half an hour of rest, past which a cold start costs less than keeping on.
pub const TIMES: u32 = 6;
/// How long a cache lives after it was last read, the providers' common default.
pub const LIFE: Duration = Duration::from_secs(5 * 60);
/// How long Anthropic keeps it when asked for its hour.
pub const HOUR: Duration = Duration::from_secs(60 * 60);

/// From how many tokens a conversation is summarised in a pause: a shorter one costs less to read anew than to
/// summarise. Half the compaction threshold where that is less.
const PAUSE_FROM: u64 = 100_000;

/// How a session keeps its cache (`/cache`, kept in `prefs.json`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheMode {
    /// Read it again while resting — every provider (the default).
    #[default]
    Ping,
    /// Anthropic's one-hour life (each turn's cache write costs twice the input price); elsewhere as `Ping`.
    #[serde(rename = "1h")]
    Hour,
    /// Neither: a pause past the provider's lifetime starts cold.
    Off,
}

impl CacheMode {
    pub const ALL: [Self; 3] = [Self::Ping, Self::Hour, Self::Off];

    pub fn parse(word: &str) -> Option<CacheMode> {
        match word {
            "ping" => Some(CacheMode::Ping),
            "1h" | "hour" => Some(CacheMode::Hour),
            "off" => Some(CacheMode::Off),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CacheMode::Ping => "ping",
            CacheMode::Hour => "1h",
            CacheMode::Off => "off",
        }
    }
}

/// A keeper at work; dropping it ends it.
pub struct Keeper(tokio::task::JoinHandle<()>);

impl Drop for Keeper {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Only Anthropic lets the hour be asked for: elsewhere it is kept by reading, as with [`CacheMode::Ping`].
fn takes_hour(engine: &Engine) -> bool {
    matches!(*engine.model, Model::Anthropic(_))
}

/// How long the cache holds after a turn on `engine`; `None`: a plan has no call that only renews it (PV4), so nothing
/// is kept there and no countdown shown.
pub fn life(mode: CacheMode, engine: &Engine) -> Option<Duration> {
    let hour = mode == CacheMode::Hour && takes_hour(engine);
    (!engine.signed_in).then_some(if hour { HOUR } else { LIFE })
}

/// Whether the owner wants a long conversation summarised once its cache ran out.
pub fn compacts(home: &Path) -> bool {
    Prefs::load(home).cache_compacts.unwrap_or(false)
}

/// `/cache compact on|off`: [`compacts`], kept.
pub fn set_compacts(home: &Path, on: bool) -> Said {
    prefs::set_cache_compacts(home, on)?;
    let said = if on {
        tr!(cache_compact_on)
    } else {
        tr!(cache_compact_off)
    };
    Ok(said.to_owned())
}

/// A conversation to summarise once its cache ran out: all but its newest `keep` tokens.
struct Pause {
    home: PathBuf,
    conversation: Vec<Message>,
    keep: u64,
}

impl Pause {
    /// Of a conversation whose last call held `used` tokens. `None`: the owner wants none, it is too short or compacts
    /// itself never, its model runs on this machine, where a pause costs nothing, or it is an arena's, which is
    /// compared as it stands.
    fn of(parts: &Parts, engine: &Engine, conversation: &[Message], used: u64) -> Option<Self> {
        let (window, _) = engine.window.filter(|_| parts.config.compaction.auto)?;
        let at = glut::compact_from(window, parts.config.max_output_tokens);
        let long = used >= PAUSE_FROM.min(at / 2) && !engine.model.one_at_a_time();
        let wanted = long && !parts.pane_link.is_contained() && compacts(&parts.home);
        wanted.then(|| Self {
            home: parts.home.clone(),
            conversation: conversation.to_vec(),
            keep: glut::compact::KEEP_RECENT_TOKENS.min(at / 2),
        })
    }
}

/// A summary made in a pause of a conversation's first `base` messages, for the next turn to go on with; `None` where
/// `conversation` is another by now.
pub fn rested(made: Compacted, base: usize, conversation: &[Message]) -> Option<Ahead> {
    let newest = made.conversation.last()?;
    let same = base.checked_sub(1).and_then(|at| conversation.get(at)) == Some(newest);
    same.then_some(Ahead {
        replaced: made.replaced,
        conversation: made.conversation,
        base,
    })
}

/// Keeps what an answered turn left of `conversation` in the provider's cache while the session rests; a call that
/// failed or was stopped may have cached nothing. A read is a paid call outside a turn: the host's budget has its word
/// first. A long conversation — its last call held `used` tokens — is summarised once the cache ran out, reported as
/// [`Report::Rested`]. `None`: there is nothing to do on `engine`, or it may not be paid. Inside a runtime.
pub fn rest(
    mode: CacheMode,
    parts: &Parts,
    engine: &Engine,
    warm: &glut::Warm,
    conversation: &[Message],
    used: u64,
    reports: mpsc::UnboundedSender<Report>,
) -> Option<Keeper> {
    let reads = match mode {
        CacheMode::Ping => true,
        CacheMode::Hour => !takes_hour(engine),
        CacheMode::Off => false,
    };
    let head = conversation.get(..warm.length)?;
    let life = life(mode, engine)?;
    let pause = Pause::of(parts, engine, conversation, used);
    if !reads && pause.is_none() || parts.host.may_spend().is_err() {
        return None;
    }
    let pace = Pace {
        every: EVERY,
        times: if reads { TIMES } else { 0 },
        last: life,
    };
    Some(keep(
        Arc::clone(&engine.model),
        (head.to_vec(), warm.tools.clone()),
        pause,
        pace,
        Arc::clone(&parts.host),
        reports,
    ))
}

/// How a session's rest goes: read again so often, then what is left of the cache's life.
struct Pace {
    every: Duration,
    times: u32,
    last: Duration,
}

/// Keeps the cache of the messages and tools of `head` on `model` warm while the session rests, each read's usage — or
/// why it stopped — reported as [`Report::Warmed`]; `pause` is summarised at the end, if the owner still wants it then.
fn keep(
    model: Arc<Model>,
    head: (Vec<Message>, Vec<ToolSpec>),
    pause: Option<Pause>,
    pace: Pace,
    host: Arc<dyn crate::host::Host>,
    reports: mpsc::UnboundedSender<Report>,
) -> Keeper {
    let (messages, tools) = head;
    Keeper(tokio::spawn(async move {
        for _ in 0..pace.times {
            tokio::time::sleep(pace.every).await;
            // Each ping is a paid call: the host's budget has its word before every one.
            if let Err(reason) = host.may_spend() {
                let _ = reports.send(Report::Warmed(Err(reason)));
                return;
            }
            let warmed = model
                .warm(&messages, &tools)
                .await
                .map_err(|err| err.to_string());
            let failed = warmed.is_err();
            if reports.send(Report::Warmed(warmed)).is_err() || failed {
                return;
            }
        }
        let Some(pause) = pause else {
            return;
        };
        tokio::time::sleep(pace.last).await;
        if !compacts(&pause.home) || host.may_spend().is_err() {
            return;
        }
        let base = pause.conversation.len();
        // One that could not be made says nothing: the next turn reads the conversation as ever.
        let summary = glut::compact::compact_older(&*model, &pause.conversation, pause.keep);
        if let Ok(made) = summary.await {
            let _ = reports.send(Report::Rested(made, base));
        }
    }))
}

/// A choice in `prefs.json` this Glut does not know is no choice, rather than a prefs file whose other choices are
/// lost.
///
/// # Errors
///
/// Only what the reader itself fails at.
pub fn lenient<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Option<CacheMode>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(reader)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_modes_read_as_typed_and_as_kept() {
        assert_eq!(CacheMode::parse("1h"), Some(CacheMode::Hour));
        assert_eq!(CacheMode::parse("ping"), Some(CacheMode::Ping));
        assert_eq!(CacheMode::parse("soon"), None);
        assert_eq!(serde_json::to_string(&CacheMode::Hour).unwrap(), "\"1h\"");
        assert_eq!(
            serde_json::from_str::<CacheMode>("\"off\"").unwrap(),
            CacheMode::Off
        );
    }

    #[tokio::test]
    async fn a_long_conversation_is_summarised_once_its_cache_ran_out_where_the_owner_wants_it() {
        use crate::beside::testing::{says, session};
        let script = [("Summarise", vec![(0, says("In short."))])];
        let (parts, mut engine, reports, mut heard) = session(script.into()).await;
        let conversation: Vec<Message> = (0..4)
            .map(|n| Message::user(format!("{n} {}", "word ".repeat(400))))
            .collect();
        let of = |engine: &Engine, used| Pause::of(&parts, engine, &conversation, used);
        engine.window = Some((1_000_000, "test"));
        assert!(of(&engine, 500_000).is_none(), "off by default");
        set_compacts(&parts.home, true).unwrap();
        engine.window = None;
        assert!(of(&engine, 500_000).is_none(), "no window known");
        engine.window = Some((1_000_000, "test"));
        assert!(of(&engine, 99_000).is_none() && of(&engine, 100_000).is_some());
        engine.window = Some((100_000, "test"));
        assert!(of(&engine, 30_000).is_none() && of(&engine, 40_000).is_some());
        set_compacts(&parts.home, false).unwrap();
        let rests = |home: &Path| {
            let pause = Pause {
                keep: 600,
                home: home.to_owned(),
                conversation: conversation.clone(),
            };
            let pace = Pace {
                every: Duration::from_millis(5),
                times: 2,
                last: Duration::from_millis(5),
            };
            let head = (conversation[..1].to_vec(), Vec::new());
            let host = Arc::clone(&parts.host);
            let model = Arc::clone(&engine.model);
            keep(model, head, Some(pause), pace, host, reports.clone())
        };
        let mut off = rests(&parts.home);
        let ended = tokio::time::timeout(Duration::from_secs(10), &mut off.0).await;
        assert!(
            ended.is_ok(),
            "switched off meanwhile: it ends without a summary"
        );
        set_compacts(&parts.home, true).unwrap();
        let _on = rests(&parts.home);
        let mut reads = 0;
        let (made, base) = loop {
            let report = tokio::time::timeout(Duration::from_secs(10), heard.recv()).await;
            match report.expect("in time") {
                Some(Report::Warmed(Ok(_))) => reads += 1,
                Some(Report::Rested(made, base)) => break (made, base),
                _ => panic!("something else"),
            }
        };
        assert_eq!((reads, base), (4, conversation.len()));
        let mut later = conversation.clone();
        later.push(Message::user("what came since"));
        let again = |made: &Compacted| Compacted {
            conversation: made.conversation.clone(),
            usage: made.usage,
            replaced: made.replaced,
            older: Vec::new(),
        };
        let ahead = rested(again(&made), base, &later).expect("still the same");
        assert!(ahead.replaced > 0 && ahead.base == base);
        assert!(rested(made, base, &later[..2]).is_none(), "another by now");
        let _ = std::fs::remove_dir_all(&parts.home);
    }

    #[test]
    fn half_an_hour_of_rest_at_most_inside_the_caches_life() {
        assert!(EVERY < LIFE);
        assert!(EVERY * TIMES <= Duration::from_secs(30 * 60));
    }
}
