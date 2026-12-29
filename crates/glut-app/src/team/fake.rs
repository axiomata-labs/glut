//! A session a test answers for, for the tests of whoever goes through [`Agent`].

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::mpsc;

use super::Agent;
use crate::budget::{Budget, Spent};
use crate::mail::{Delivered, Mail, Stands, Why};
use crate::session::{Engine, Parts, Report};
use crate::text::Tone;

/// A session a test answers for: what it was begun on, and what it was told.
pub struct Fake {
    pub id: u64,
    pub name: Option<String>,
    pub role: Option<String>,
    pub parts: Arc<Parts>,
    pub engine: Engine,
    pub mail: Mail,
    pub reports: mpsc::UnboundedSender<Report>,
    pub began: Vec<String>,
    pub said: Vec<String>,
    pub works: bool,
    /// Something of the owner's is open in it, and what waits behind that.
    pub open: bool,
    pub held: Vec<String>,
    /// Words of the owner's that wait in it.
    pub written: usize,
    /// The mark of its conversation, its limit and what it spent.
    pub session: String,
    pub budget: Option<Budget>,
    pub spent: Spent,
}

impl Fake {
    pub fn new(
        id: u64,
        parts: Parts,
        engine: Engine,
        reports: mpsc::UnboundedSender<Report>,
    ) -> Self {
        Fake {
            id,
            name: None,
            role: None,
            parts: Arc::new(parts),
            engine,
            mail: Mail::default(),
            reports,
            began: Vec::new(),
            said: Vec::new(),
            works: false,
            open: false,
            held: Vec::new(),
            written: 0,
            session: format!("s{id}"),
            budget: None,
            spent: Spent::default(),
        }
    }
}

impl Agent for Fake {
    fn id(&self) -> u64 {
        self.id
    }
    fn number(&self) -> u8 {
        self.id as u8
    }
    fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    fn in_background(&self) -> bool {
        self.name.is_some()
    }
    fn shown(&self) -> String {
        self.label()
    }
    fn role(&self) -> Option<&str> {
        self.role.as_deref()
    }
    fn plays(&mut self, role: Option<String>) {
        self.role = role;
    }
    fn parts(&self) -> &Arc<Parts> {
        &self.parts
    }
    fn engine(&self) -> &Engine {
        &self.engine
    }
    fn folder(&self) -> String {
        String::new()
    }
    fn project(&self) -> PathBuf {
        self.parts.config.cwd.clone()
    }
    fn place(&mut self) -> (Option<String>, Option<PathBuf>) {
        (None, None)
    }
    fn mail(&self) -> &Mail {
        &self.mail
    }
    fn mail_mut(&mut self) -> &mut Mail {
        &mut self.mail
    }
    fn stands(&self) -> Stands {
        Stands {
            turn: self.works,
            works: self.works,
            open: self.open,
        }
    }
    fn waits_for_owner(&self) -> bool {
        false
    }
    fn owners_waiting(&self) -> usize {
        self.written
    }
    fn reports(&self) -> mpsc::UnboundedSender<Report> {
        self.reports.clone()
    }
    fn begin(&mut self, message: String) {
        self.mail.begins(&message);
        self.began.push(message);
        self.works = true;
    }
    fn hold(&mut self, message: String, _why: Why) {
        assert!(self.open, "held: {message}");
        self.held.push(message);
    }
    fn deliver(&mut self, _text: String) -> Delivered {
        Delivered::Now
    }
    fn says(&mut self, said: String, _tone: Tone) {
        self.said.push(said);
    }
    fn session(&self) -> &str {
        &self.session
    }
    fn budget(&self) -> Option<Budget> {
        self.budget
    }
    fn set_budget(&mut self, limit: Option<Budget>) {
        self.budget = limit;
    }
    fn used(&self) -> Spent {
        self.spent
    }
}
