//! The owner's choices of how Glut shows things, as `prefs.json` keeps them: plain values every surface reads; how
//! one is drawn is the surface's own.

use serde::{Deserialize, Serialize};

/// Powerline's branch glyph (U+E0A0); the plain footer has Unicode's own branch sign.
pub const BRANCH_POWERLINE: &str = "\u{e0a0}";

pub const BRANCH_PLAIN: &str = "⎇";

/// How the segments are joined (`/footer`, kept in `prefs.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Separators {
    Powerline,
    Plain,
}

impl Separators {
    pub fn label(self) -> &'static str {
        match self {
            Separators::Powerline => "powerline",
            Separators::Plain => "plain",
        }
    }

    pub fn branch_sign(self) -> &'static str {
        match self {
            Separators::Powerline => BRANCH_POWERLINE,
            Separators::Plain => BRANCH_PLAIN,
        }
    }
}

/// A kept choice as `prefs.json` holds it, leniently: a value this Glut does not know (a hand's typo, a later Glut's
/// word) is no choice, rather than a file whose every other pref is lost.
///
/// # Errors
///
/// Never for a value; only what the reader itself fails at.
pub fn lenient<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Option<Separators>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(reader)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

/// How images are drawn (T46, `/images`, kept in `prefs.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Drawing {
    /// The real image, where the terminal speaks a graphics protocol; half blocks elsewhere.
    Inline,
    /// True-colour half blocks, everywhere.
    Blocks,
    /// The image's line alone.
    Off,
}

impl Drawing {
    pub fn parse(word: &str) -> Option<Drawing> {
        match word {
            "inline" => Some(Drawing::Inline),
            "blocks" => Some(Drawing::Blocks),
            "off" => Some(Drawing::Off),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Drawing::Inline => "inline",
            Drawing::Blocks => "blocks",
            Drawing::Off => "off",
        }
    }
}

/// How links are shown (`/links`, kept in `prefs.json`); none kept: clickable where the terminal is known to speak
/// OSC 8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Links {
    /// The text is the link (OSC 8).
    Clickable,
    /// The URL after the text, as before.
    Plain,
}

impl Links {
    pub fn parse(word: &str) -> Option<Links> {
        match word {
            "clickable" | "osc8" => Some(Links::Clickable),
            "plain" => Some(Links::Plain),
            _ => None,
        }
    }
}

/// How much the screen moves (`/motion`, kept in `prefs.json`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    Full,
    Calm,
    Off,
}

impl Motion {
    pub fn parse(word: &str) -> Option<Motion> {
        match word {
            "full" => Some(Motion::Full),
            "calm" => Some(Motion::Calm),
            "off" => Some(Motion::Off),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Motion::Full => "full",
            Motion::Calm => "calm",
            Motion::Off => "off",
        }
    }
}
