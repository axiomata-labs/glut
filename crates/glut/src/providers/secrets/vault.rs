//! Windows' Credential Manager as a place for secrets: what the owner sees there under "Windows Credentials", kept for
//! their account on this machine alone.

use std::ffi::OsStr;
use std::io;
use std::marker::PhantomData;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};

use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredEnumerateW, CredFree, CredReadW, CredWriteW,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

use super::SecretStore;
use crate::error::HarnessError;
use crate::win::wide;

/// As much as one entry holds. A sign-in's tokens are longer: they lie in several, named by the account's own entry.
const MOST: usize = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;
/// What an entry begins with that names the parts of its secret; no secret begins so.
const IN_PARTS: &str = "\0in-parts ";
/// How often a secret is read again whose parts another program was just replacing.
const TRIES: usize = 5;

/// What every Glut of the owner's takes before it turns to the Credential Manager, by the name they share.
const TURN: &str = r"Local\glut-credential-manager";
/// How long a call waits for its turn before it goes without: nobody holds it for long, unless something is wrong.
const PATIENCE_MS: u32 = 5_000;

/// The only one of the owner's Gluts at the Credential Manager, until dropped. What two do there at once is not safe
/// from each other: an entry deleted by one comes back with what the other writes, and one just written goes (seen on
/// Windows 11, 2026-12-29: two threads with names of their own, in most of their runs).
struct Turn {
    mutex: OwnedHandle,
    /// It is the thread's that took it.
    _here: PhantomData<*const ()>,
}

impl Turn {
    /// Waits for it; `None` where there is none to have. The store works as it did without.
    fn take() -> Option<Self> {
        let name = wide(OsStr::new(TURN));
        // SAFETY: the name ends with a zero; the handle is ours alone.
        let mutex = unsafe {
            let made = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            (!made.is_null()).then(|| OwnedHandle::from_raw_handle(made))?
        };
        // SAFETY: the handle is open. One whose program ended while it had its turn is as good.
        let waited = unsafe { WaitForSingleObject(mutex.as_raw_handle(), PATIENCE_MS) };
        matches!(waited, WAIT_OBJECT_0 | WAIT_ABANDONED).then_some(Turn {
            mutex,
            _here: PhantomData,
        })
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // SAFETY: this thread has it, as `_here` keeps it from any other.
        unsafe { ReleaseMutex(self.mutex.as_raw_handle()) };
    }
}

/// The Credential Manager's entries `<service>:<account>`.
pub(super) struct Vault {
    service: String,
}

/// The parts one secret lies in: how many, and the mark that tells them from those of the one before.
struct Parts {
    mark: String,
    count: usize,
}

impl Parts {
    /// The parts `kept`, an account's own entry, names; `None` where it is the secret itself.
    fn named_in(kept: &str) -> Option<Self> {
        let (mark, count) = kept.strip_prefix(IN_PARTS)?.split_once(' ')?;
        Some(Parts {
            mark: mark.to_owned(),
            count: count.parse().ok()?,
        })
    }
}

/// What the system gave out and takes back.
struct Given<T>(*mut T);

impl<T> Drop for Given<T> {
    fn drop(&mut self) {
        // SAFETY: a call that gives credentials out made it, and nobody else frees it.
        unsafe { CredFree(self.0.cast()) };
    }
}

/// The text at `place`, empty where there is none.
///
/// # Safety
///
/// It ends with a zero, or `place` is null.
unsafe fn text(place: *const u16) -> String {
    if place.is_null() {
        return String::new();
    }
    // SAFETY: the caller's word.
    unsafe {
        let len = (0..).take_while(|&at| *place.add(at) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(place, len))
    }
}

/// `None` for "there is none", which the system tells as an error.
fn unless_missing() -> io::Result<()> {
    let err = io::Error::last_os_error();
    if err.raw_os_error() == Some(ERROR_NOT_FOUND.cast_signed()) {
        Ok(())
    } else {
        Err(err)
    }
}

/// `account` as an entry's name: a capital has a `^` before it, since the system tells no two names apart by their
/// letters' case, and a server's address (`…/a`, `…/A`) does.
fn marked(account: &str) -> String {
    let mut name = String::with_capacity(account.len());
    for c in account.chars() {
        if c == '^' || c.is_uppercase() {
            name.push('^');
        }
        name.push(c);
    }
    name
}

/// The account whose name is `marked`.
fn unmarked(name: &str) -> String {
    let mut account = String::with_capacity(name.len());
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        account.push(if c == '^' {
            chars.next().unwrap_or(c)
        } else {
            c
        });
    }
    account
}

/// The secret of the entry `target`, if it is `account`'s.
fn read(target: &str, account: &str) -> io::Result<Option<String>> {
    let target = wide(OsStr::new(target));
    let mut found: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: the name ends with a zero; what is found is freed when it is dropped.
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut found) } == 0 {
        return unless_missing().map(|()| None);
    }
    let found = Given(found);
    // SAFETY: the call succeeded, so the entry is there; its texts end with a zero, or are none.
    let whose = unsafe { text((*found.0).UserName) };
    if whose != account {
        return Ok(None);
    }
    // SAFETY: as above, with as many bytes as the entry says — none perhaps, and no place.
    let bytes = unsafe {
        let entry = &*found.0;
        match entry.CredentialBlobSize as usize {
            0 => &[][..],
            len => std::slice::from_raw_parts(entry.CredentialBlob, len),
        }
    };
    String::from_utf8(bytes.to_vec())
        .map(Some)
        .map_err(|_| io::Error::other("the secret is no text"))
}

fn write(target: &str, account: &str, secret: &[u8]) -> io::Result<()> {
    let (mut target, mut account) = (wide(OsStr::new(target)), wide(OsStr::new(account)));
    let mut secret = secret.to_vec();
    let entry = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        UserName: account.as_mut_ptr(),
        CredentialBlobSize: u32::try_from(secret.len()).map_err(io::Error::other)?,
        CredentialBlob: secret.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..CREDENTIALW::default()
    };
    // SAFETY: every place the entry names outlives the call, which copies them.
    if unsafe { CredWriteW(&raw const entry, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn delete(target: &str) -> io::Result<()> {
    let target = wide(OsStr::new(target));
    // SAFETY: the name ends with a zero.
    if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        return unless_missing();
    }
    Ok(())
}

/// The names of the entries that begin with `begins`, without it.
fn names(begins: &str) -> io::Result<Vec<String>> {
    let filter = wide(OsStr::new(&format!("{begins}*")));
    let (mut count, mut found) = (0_u32, std::ptr::null_mut::<*mut CREDENTIALW>());
    // SAFETY: the filter ends with a zero; what is found is freed when it is dropped.
    if unsafe { CredEnumerateW(filter.as_ptr(), 0, &raw mut count, &raw mut found) } == 0 {
        return unless_missing().map(|()| Vec::new());
    }
    let found = Given(found);
    // SAFETY: the call succeeded: so many places, each of an entry whose name ends with a zero.
    let named = unsafe {
        std::slice::from_raw_parts(found.0, count as usize)
            .iter()
            .map(|entry| text((**entry).TargetName))
            .collect::<Vec<_>>()
    };
    let named = named
        .iter()
        .filter_map(|name| name.strip_prefix(begins))
        .map(str::to_owned);
    Ok(named.collect())
}

impl Vault {
    pub(super) fn new(service: &str) -> Self {
        Vault {
            service: service.to_owned(),
        }
    }

    fn fail(err: impl std::fmt::Display) -> HarnessError {
        HarnessError::Settings {
            path: "the Credential Manager".into(),
            reason: err.to_string(),
        }
    }

    /// The account's own entry.
    fn target(&self, account: &str) -> String {
        format!("{}:{}", self.service, marked(account))
    }

    /// How the entries begin that hold parts of the account's secret.
    fn parts_of(&self, account: &str) -> String {
        format!("{}-part:{}#", self.service, marked(account))
    }

    fn part(&self, account: &str, mark: &str, at: usize) -> String {
        format!("{}{mark}.{at}", self.parts_of(account))
    }

    /// The secret whose parts are `parts`; `None` where one of them is gone.
    fn joined(&self, account: &str, parts: &Parts) -> io::Result<Option<String>> {
        let mut secret = String::new();
        for at in 0..parts.count {
            match read(&self.part(account, &parts.mark, at), account)? {
                Some(part) => secret.push_str(&part),
                None => return Ok(None),
            }
        }
        Ok(Some(secret))
    }
}

/// `text` in pieces that each fit into an entry, none ending inside a character.
fn pieces(text: &str) -> Vec<&str> {
    let mut left = text;
    let mut out = Vec::new();
    while !left.is_empty() {
        let (piece, rest) = left.split_at(left.floor_char_boundary(MOST));
        out.push(piece);
        left = rest;
    }
    out
}

impl SecretStore for Vault {
    fn get(&self, account: &str) -> Result<Option<String>, HarnessError> {
        let _turn = Turn::take();
        for _ in 0..TRIES {
            let Some(kept) = read(&self.target(account), account).map_err(Self::fail)? else {
                return Ok(None);
            };
            let Some(parts) = Parts::named_in(&kept) else {
                return Ok(Some(kept));
            };
            if let Some(secret) = self.joined(account, &parts).map_err(Self::fail)? {
                return Ok(Some(secret));
            }
        }
        Err(Self::fail(format!("the secret of {account} is not whole")))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), HarnessError> {
        let _turn = Turn::take();
        let target = self.target(account);
        let before = read(&target, account).map_err(Self::fail)?;
        if secret.len() <= MOST && !secret.starts_with(IN_PARTS) {
            write(&target, account, secret.as_bytes()).map_err(Self::fail)?;
        } else {
            // The parts first, then the entry that names them: whoever reads meanwhile gets the one before whole.
            let mark = crate::oauth::random_text().map_err(Self::fail)?;
            let pieces = pieces(secret);
            for (at, piece) in pieces.iter().enumerate() {
                write(&self.part(account, &mark, at), account, piece.as_bytes())
                    .map_err(Self::fail)?;
            }
            let named = format!("{IN_PARTS}{mark} {}", pieces.len());
            write(&target, account, named.as_bytes()).map_err(Self::fail)?;
        }
        if let Some(parts) = before.as_deref().and_then(Parts::named_in) {
            for at in 0..parts.count {
                delete(&self.part(account, &parts.mark, at)).map_err(Self::fail)?;
            }
        }
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), HarnessError> {
        let _turn = Turn::take();
        let target = self.target(account);
        if read(&target, account).map_err(Self::fail)?.is_some() {
            delete(&target).map_err(Self::fail)?;
        }
        let begins = self.parts_of(account);
        for part in names(&begins).map_err(Self::fail)? {
            delete(&format!("{begins}{part}")).map_err(Self::fail)?;
        }
        Ok(())
    }

    fn place(&self) -> String {
        format!("the Credential Manager ({}:…)", self.service)
    }

    fn accounts(&self) -> Result<Vec<String>, HarnessError> {
        let _turn = Turn::take();
        let names = names(&self.target("")).map_err(Self::fail)?;
        let mut accounts: Vec<String> = names.iter().map(|name| unmarked(name)).collect();
        accounts.sort();
        Ok(accounts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A service of this test's own, its entries gone with it.
    struct Own(Vault);

    impl Own {
        fn new(tag: &str) -> Self {
            Own(Vault::new(&format!(
                "glut-test-{tag}-{}",
                std::process::id()
            )))
        }
    }

    impl Drop for Own {
        fn drop(&mut self) {
            for account in self.0.accounts().unwrap_or_default() {
                let _ = self.0.delete(&account);
            }
        }
    }

    /// The entries that hold parts of the account's secret.
    fn parts(store: &Vault, account: &str) -> Vec<String> {
        let _turn = Turn::take();
        names(&store.parts_of(account)).unwrap()
    }

    #[test]
    fn what_many_do_at_once_neither_comes_back_nor_goes() {
        let long = "x".repeat(2 * MOST);
        let mut at_once = Vec::new();
        for at in 0..4 {
            let long = long.clone();
            at_once.push(std::thread::spawn(move || {
                let own = Own::new(&format!("many-{at}"));
                let store = &own.0;
                store.set("stays", "here").unwrap();
                for _ in 0..12 {
                    store.set("goes", &long).unwrap();
                    assert_eq!(store.get("goes").unwrap().as_deref(), Some(&*long));
                    store.delete("goes").unwrap();
                    assert_eq!(store.get("stays").unwrap().as_deref(), Some("here"));
                }
                own
            }));
        }
        let all: Vec<Own> = at_once.into_iter().map(|one| one.join().unwrap()).collect();
        for own in &all {
            assert_eq!(own.0.accounts().unwrap(), ["stays"]);
            assert!(parts(&own.0, "goes").is_empty());
        }
    }

    #[test]
    fn a_secret_is_kept_replaced_and_forgotten_however_long_it_is() {
        let own = Own::new("keep");
        let store = &own.0;
        let account = "openrouter@openrouter.ai";
        assert_eq!(store.get(account).unwrap(), None);
        store.delete(account).unwrap();
        // The second is longer than one entry holds, with a character over the edge of the first.
        let long = format!("{}ä{}", "x".repeat(MOST - 1), "y".repeat(2 * MOST));
        for secret in ["sk-1", &long, "", &"z".repeat(MOST + 1), "sk-2"] {
            store.set(account, secret).unwrap();
            assert_eq!(store.get(account).unwrap().as_deref(), Some(secret));
        }
        assert!(parts(store, account).is_empty());
        store.set("other@host", &long).unwrap();
        assert_eq!(
            store.accounts().unwrap(),
            ["openrouter@openrouter.ai", "other@host"]
        );
        store.delete("other@host").unwrap();
        assert!(parts(store, "other@host").is_empty());
        assert_eq!(store.accounts().unwrap(), [account]);
    }

    #[test]
    fn two_names_that_differ_by_their_letters_case_keep_a_secret_each() {
        let own = Own::new("case");
        let store = &own.0;
        let (one, other) = ("mcp-oauth:a@https://host/a", "mcp-oauth:a@https://host/A");
        store.set(one, "of one").unwrap();
        assert_eq!(store.get(other).unwrap(), None);
        store.delete(other).unwrap();
        assert_eq!(store.get(one).unwrap().as_deref(), Some("of one"));
        let long = "x".repeat(MOST + 1);
        for secret in ["of the other", &long, "again"] {
            store.set(other, secret).unwrap();
            assert_eq!(store.get(one).unwrap().as_deref(), Some("of one"));
            assert_eq!(store.get(other).unwrap().as_deref(), Some(secret));
        }
        assert_eq!(store.accounts().unwrap(), [other, one]);
        for account in ["", "a", "A^", "^a", "^^Ä", other] {
            assert_eq!(unmarked(&marked(account)), account);
        }
        assert_ne!(marked("^a").to_lowercase(), marked("A").to_lowercase());
    }

    #[test]
    fn a_text_is_cut_into_pieces_that_fit() {
        for text in ["", "a", &"ä".repeat(MOST), &"€".repeat(MOST)] {
            let pieces = pieces(text);
            assert_eq!(pieces.concat(), text);
            assert!(
                pieces
                    .iter()
                    .all(|piece| !piece.is_empty() && piece.len() <= MOST)
            );
        }
    }
}
