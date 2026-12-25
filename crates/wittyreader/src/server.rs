// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The person's own WittyMediaServer, when they connect one: signing in with a code, its books, copies of them
//! on this device, and the place in each, which goes both ways when the server can be reached.
//!
//! The app talks to no server until the person types its address. The token is in the system's store for
//! secrets only, and copies go when the server says so, when they run out, or when the person signs out.

use crate::{kept::Copy, library::Library};
use jiff::Timestamp;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::sync::Notify;
use witty_app::server::{Claim, Keys, Known, Reached, Remote, Renewed, Server, ServerError, find};

/// The app's name in the system's store for secrets.
const SERVICE: &str = "com.wittywilla.wittyreader";
/// How often the server is asked whether a code was approved.
const ASK: Duration = Duration::from_secs(3);
/// How often it is asked for a copy it has to get ready, and how many times.
const READY: (Duration, usize) = (Duration::from_secs(4), 300);

/// The most servers the app keeps.
pub const MOST_SERVERS: usize = 8;

/// A code to approve at the server, as a page shows it: without what the app proves itself with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Code {
    /// The code.
    pub code: String,
    /// The PIN beside it, when the server wants one.
    pub pin: Option<String>,
}

/// How the app and the server stand.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Step {
    /// There is no server.
    #[default]
    Out,
    /// One was found, and the person says whether it is theirs.
    Found(Known),
    /// A code waits to be approved there.
    Code(Known, Code),
    /// The person is signed in.
    In(Known),
    /// They were, and have to connect again.
    Lost(Known),
}

/// The server as the app's pages show it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Far {
    /// How it stands.
    pub step: Step,
    /// Something is asked of it now.
    pub busy: bool,
    /// What went wrong last.
    pub problem: String,
    /// The books that were asked for: `book` or `comic`.
    pub kind: String,
    /// The words that were looked for.
    pub words: String,
    /// The books that came.
    pub books: Vec<Remote>,
    /// How many there are in all.
    pub total: u64,
    /// Another server is being added beside the one there is.
    pub adding: bool,
    /// There are more: what asks for them.
    pub next: Option<String>,
    /// The copies on their way, and how much of each is here, in percent.
    pub getting: BTreeMap<String, u64>,
    /// Counts what was asked, so that a late answer to something older is let go.
    round: u64,
}

/// What the library keeps of the server while it runs.
#[derive(Default)]
pub(crate) struct Link {
    far: Mutex<Far>,
    server: Mutex<Option<Server>>,
    changed: Arc<Notify>,
    syncing: tokio::sync::Mutex<()>,
}

/// What to do about the place in a book, when it was read here, there, or both.
#[derive(Debug, PartialEq, Eq)]
enum Settle {
    Nothing,
    Tell(Reached),
    Take(Reached),
}

/// The server doesn't say when a place was kept. So the side that changed since both agreed is right, and when
/// both did, the one that is further.
fn settle(c: &Copy, there: Reached) -> Settle {
    let here = Reached { at: c.at, done: c.done };
    let far = |r: Reached| (r.done, r.at);
    match (here != c.ours, there != c.theirs) {
        (false, false) => Settle::Nothing,
        (true, false) => Settle::Tell(here),
        (false, true) => Settle::Take(there),
        (true, true) if here == there => Settle::Take(there),
        (true, true) if far(here) > far(there) => Settle::Tell(here),
        (true, true) => Settle::Take(there),
    }
}

/// Deletes a file. One that isn't there is as good.
fn delete(file: &Path) -> Result<(), String> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{} can't be deleted: {e}", file.display())),
        _ => Ok(()),
    }
}

/// Does what may wait for the system's store of secrets, which may ask the person first.
async fn secret<T: Send + 'static>(what: impl FnOnce(Keys) -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(move || what(Keys::of(SERVICE))).await.ok()
}

impl Library {
    fn far_locked(&self) -> MutexGuard<'_, Far> {
        self.link().far.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The server as it is now.
    pub fn far(&self) -> Far {
        self.far_locked().clone()
    }

    /// Waits until something about the server changed.
    pub async fn far_changed(&self) {
        self.link().changed.notified().await;
    }

    fn far_change<T>(&self, how: impl FnOnce(&mut Far) -> T) -> T {
        let out = how(&mut self.far_locked());
        self.link().changed.notify_one();
        out
    }

    /// Something new is asked: its number.
    fn far_ask(&self) -> u64 {
        self.far_change(|f| {
            (f.busy, f.round) = (true, f.round + 1);
            f.problem.clear();
            f.round
        })
    }

    /// Whether an answer is to what was asked last.
    fn far_answers(&self, round: u64) -> bool {
        self.far_locked().round == round
    }

    fn server(&self) -> Result<Server, String> {
        let server = self.link().server.lock().unwrap_or_else(|p| p.into_inner()).clone();
        server.ok_or_else(|| "The app isn't connected to a server.".to_owned())
    }

    fn set_server(&self, server: Option<Server>) {
        *self.link().server.lock().unwrap_or_else(|p| p.into_inner()) = server;
    }

    /// What went wrong, in words. A sign-in that ended is over here too.
    async fn far_wrong(&self, e: ServerError) -> String {
        if e == ServerError::SignedOut
            && let Some(known) = self.kept().server
        {
            self.set_server(None);
            let id = known.id.clone();
            if let Some(Err(e)) = secret(move |keys| keys.remove(&id)).await {
                log::warn!("The old sign-in stays in the system's store: {e}");
            }
            self.far_change(|f| f.step = Step::Lost(known));
        }
        e.to_string()
    }

    /// The servers the person connected, the one in use first.
    pub fn servers(&self) -> Vec<Known> {
        let kept = self.kept();
        kept.server.into_iter().chain(kept.others).collect()
    }

    /// Connects another server beside this one.
    pub fn far_add(&self) {
        if self.servers().len() >= MOST_SERVERS {
            return self.far_change(|f| f.problem = format!("The app keeps {MOST_SERVERS} servers at most. Sign out of one first."));
        }
        self.far_change(|f| *f = Far { adding: true, round: f.round + 1, ..Far::default() });
    }

    /// Changes to another of the servers.
    pub async fn far_use(&self, id: &str) {
        let Some(known) = self.kept().others.into_iter().find(|k| k.id == id) else { return };
        let kept = self.change(|k| {
            k.others.retain(|o| o.id != known.id);
            k.others.extend(k.server.replace(known.clone()));
        });
        self.set_server(None);
        self.far_change(|f| *f = Far { round: f.round + 1, ..Far::default() });
        self.far_start().await;
        if let Err(e) = kept {
            self.far_change(|f| f.problem = e);
        }
    }

    /// The server of an id, signed in as it was kept. None: it has to be connected again.
    async fn signed_in(&self, known: Known) -> Option<Server> {
        if let Ok(server) = self.server()
            && server.known().id == known.id
        {
            return Some(server);
        }
        let id = known.id.clone();
        let token = secret(move |keys| keys.get(&id)).await.flatten()?;
        Some(Server::of(known, token))
    }

    /// Goes on with the server the person connected before.
    pub async fn far_start(&self) {
        let Some(known) = self.kept().server else { return };
        let id = known.id.clone();
        let step = match secret(move |keys| keys.get(&id)).await.flatten() {
            Some(token) => {
                self.set_server(Some(Server::of(known.clone(), token)));
                Step::In(known)
            }
            None => Step::Lost(known),
        };
        self.far_change(|f| f.step = step);
    }

    /// Looks for a server at the address the person typed.
    pub async fn far_find(&self, typed: &str) {
        let round = self.far_ask();
        let found = find(typed).await;
        if self.far_answers(round) {
            self.far_change(|f| {
                f.busy = false;
                match found {
                    Ok(known) => f.step = Step::Found(known),
                    Err(e) => f.problem = e.to_string(),
                }
            });
        }
    }

    /// Asks the server that was found for a code, and waits until somebody approves it there.
    pub async fn far_pair(&self) {
        let adding = self.far_locked().adding;
        let known = match self.far().step {
            Step::Found(known) | Step::Lost(known) | Step::Code(known, _) => known,
            Step::Out | Step::In(_) => return,
        };
        let round = self.far_ask();
        let device = format!(
            "WittyReader on {}",
            match std::env::consts::OS {
                "macos" => "a Mac",
                "windows" => "Windows",
                "linux" => "Linux",
                other => other,
            }
        );
        let mut pairing = match known.pair(&device, std::env::consts::OS).await {
            Ok(p) => p,
            Err(e) if self.far_answers(round) => {
                return self.far_change(|f| (f.busy, f.problem) = (false, e.to_string()));
            }
            Err(_) => return,
        };
        let mut away = 0;
        while self.far_answers(round) {
            let shown = Code { code: pairing.code.clone(), pin: pairing.pin.clone() };
            self.far_change(|f| (f.busy, f.step) = (false, Step::Code(known.clone(), shown)));
            tokio::time::sleep(ASK).await;
            let how = known.claim(&pairing).await;
            if !self.far_answers(round) {
                // The person went back. A sign-in that was approved just then isn't kept, and is ended.
                if let Ok(Claim::In(known, token)) = how {
                    drop(Server::of(known, token).sign_out().await);
                }
                return;
            }
            let over = match how {
                Ok(Claim::Waiting(pin)) => {
                    (pairing.pin, away) = (pin, 0);
                    continue;
                }
                Ok(Claim::In(known, token)) => {
                    let (id, kept) = (known.id.clone(), token.clone());
                    let store = secret(move |keys| keys.set(&id, &kept)).await.unwrap_or_else(|| Err("it didn't answer".into()));
                    self.set_server(Some(Server::of(known.clone(), token)));
                    // Copies another account of this server made aren't this one's.
                    let before = self.servers().into_iter().find(|b| b.id == known.id && b.account != known.account);
                    let mut wrong = Vec::new();
                    if before.is_some() {
                        wrong.extend(self.drop_copies(&known.id));
                    }
                    wrong.extend(
                        self.change(|k| {
                            k.others.retain(|o| o.id != known.id);
                            let old = k.server.replace(known.clone());
                            k.others.extend(old.filter(|o| o.id != known.id));
                            k.others.truncate(MOST_SERVERS - 1);
                        })
                        .err(),
                    );
                    self.far_change(|f| {
                        *f = Far { step: Step::In(known), round: f.round, ..Far::default() };
                        if let Err(e) = store {
                            wrong.push(format!(
                                "This device's store for secrets can't keep the sign-in ({e}), so it ends when the app closes."
                            ));
                        }
                        f.problem = wrong.join(" ");
                    });
                    return;
                }
                Ok(Claim::Gone) => "The code ran out, or it was refused at the server. Ask for a new one.".to_owned(),
                // A moment without the network doesn't throw the code away.
                Err(ServerError::Away) if away < 10 => {
                    away += 1;
                    continue;
                }
                Err(e) => e.to_string(),
            };
            return self.far_change(|f| (f.step, f.problem, f.adding) = (Step::Found(known.clone()), over, adding));
        }
    }

    /// Lets go of a server that was found, or of its code.
    pub fn far_cancel(&self) {
        let known = self.kept().server;
        let signed_in = self.server().is_ok();
        self.far_change(|f| {
            if !matches!(f.step, Step::In(_)) {
                let before = match known {
                    Some(known) if signed_in => Step::In(known),
                    Some(known) => Step::Lost(known),
                    None => Step::Out,
                };
                *f = Far { step: before, round: f.round + 1, ..Far::default() };
            }
        });
    }

    /// Deletes the copies of one server. It says what couldn't be deleted.
    fn drop_copies(&self, server: &str) -> Vec<String> {
        let copies = self.kept().copies.into_iter().filter(|c| c.server == server);
        copies.filter_map(|c| self.drop_one(&c).err()).collect()
    }

    /// Signs out of the server in use: at the server, in the system's store, and with its copies deleted. What it
    /// answers is in plain words.
    pub async fn far_leave(&self) -> Result<String, String> {
        let Some(known) = self.kept().server else { return Ok(String::new()) };
        // Downloads stop by themselves once they aren't in the list any more.
        self.far_change(|f| f.getting.clear());
        let told = match self.server() {
            Ok(server) => server.sign_out().await.is_ok(),
            Err(_) => false,
        };
        self.set_server(None);
        let mut wrong = self.drop_copies(&known.id);
        let id = known.id.clone();
        if let Some(Err(e)) = secret(move |keys| keys.remove(&id)).await {
            wrong.push(format!("The sign-in can't be taken out of this device's store for secrets: {e}"));
        }
        wrong.extend(
            self.change(|k| {
                k.server = None;
                if !k.others.is_empty() {
                    k.server = Some(k.others.remove(0));
                }
            })
            .err(),
        );
        self.far_change(|f| *f = Far { round: f.round + 1, ..Far::default() });
        self.far_start().await;
        if !wrong.is_empty() {
            return Err(wrong.join(" "));
        }
        Ok(if told {
            "You are signed out, and its copies are deleted. Your notes stay."
        } else {
            "The app is signed out, and its copies are deleted. The server couldn't be told, so end this device's sign-in there too."
        }
        .into())
    }

    /// Asks for the server's books of a kind, with some words in them.
    pub async fn far_look(&self, kind: &str, words: &str) {
        let Ok(server) = self.server() else { return };
        let kind = if kind == "comic" { "comic" } else { "book" };
        let round = self.far_ask();
        let found = server.books(kind, words, None).await;
        if !self.far_answers(round) {
            return;
        }
        let found = match found {
            Ok(found) => Ok(found),
            Err(e) => Err(self.far_wrong(e).await),
        };
        self.far_change(|f| {
            (f.busy, f.kind, f.words) = (false, kind.to_owned(), words.to_owned());
            match found {
                Ok(b) => (f.books, f.total, f.next) = (b.books, b.total, b.next),
                Err(e) => f.problem = e,
            }
        });
    }

    /// Asks for the books after those.
    pub async fn far_more(&self) {
        let (Ok(server), Far { kind, words, next: Some(next), busy: false, .. }) = (self.server(), self.far()) else { return };
        let round = self.far_ask();
        let found = server.books(&kind, &words, Some(&next)).await;
        if !self.far_answers(round) {
            return;
        }
        let found = match found {
            Ok(found) => Ok(found),
            Err(e) => Err(self.far_wrong(e).await),
        };
        self.far_change(|f| {
            f.busy = false;
            match found {
                Ok(b) => {
                    f.books.extend(b.books);
                    (f.total, f.next) = (b.total, b.next);
                }
                Err(e) => f.problem = e,
            }
        });
    }

    /// A cover of the server's, no wider than this.
    pub async fn far_picture(&self, id: &str, wide: u32) -> Result<Vec<u8>, String> {
        match self.server()?.picture(id, wide).await {
            Ok(bytes) => Ok(bytes),
            Err(e) => Err(self.far_wrong(e).await),
        }
    }

    /// Brings a book here, and says where its file is. One that is here already isn't brought again.
    pub async fn far_get(&self, id: &str) -> Result<PathBuf, String> {
        let server = self.server()?;
        let from = server.known().id.clone();
        if let Some(c) = self.kept().copies.into_iter().find(|c| c.id == id && c.server == from && c.file.is_file()) {
            return Ok(c.file);
        }
        if !self.far_change(|f| f.getting.insert(id.to_owned(), 0).is_none()) {
            return Err("That book is on its way already.".into());
        }
        let how = self.bring(&server, id).await;
        self.far_change(|f| f.getting.remove(id));
        match how {
            Ok(file) => Ok(file),
            Err(e) => Err(self.far_wrong(e).await),
        }
    }

    async fn bring(&self, server: &Server, id: &str) -> Result<PathBuf, ServerError> {
        let about = server.about(id).await?;
        let format = about.format.trim_start_matches('.').to_lowercase();
        if !self.reader().endings().contains(&format) {
            return Err(ServerError::Refused(415, format!("Nothing here reads {} files.", format.to_uppercase())));
        }
        let mut ready = None;
        for _ in 0..READY.1 {
            ready = server.copy(id).await?;
            if ready.is_some() || !self.far_locked().getting.contains_key(id) {
                break;
            }
            tokio::time::sleep(READY.0).await;
        }
        let ready = ready.ok_or_else(|| ServerError::Disk("The server isn't ready with this book yet. Try again later.".into()))?;
        let name = crate::library::key(Path::new(&format!("{}/{id}", server.known().id)));
        let file = self.reader().data().join("server").join(format!("{name}.{format}"));
        let (me, of, bytes) = (self.clone(), id.to_owned(), ready.bytes.max(1));
        let told = move |here: u64| {
            let now = (here * 100 / bytes).min(100);
            let before = me.far_locked().getting.get(&of).copied();
            match before {
                None => return false,
                Some(before) if before != now => me.far_change(|f| f.getting.get_mut(&of).map(|p| *p = now)).unwrap_or_default(),
                Some(_) => {}
            }
            true
        };
        server.fetch(id, &ready, &file, told).await?;
        let from = server.known().id.clone();
        let copy = Copy {
            server: from.clone(),
            id: id.to_owned(),
            title: about.title.clone(),
            author: about.author.clone(),
            file: file.clone(),
            renewed: Some(Timestamp::now()),
            ends: Some(ready.ends),
            ..Copy::default()
        };
        let kept = self.change(|k| {
            k.copies.retain(|c| c.id != id || c.server != from);
            k.copies.push(copy);
        });
        if let Err(e) = kept {
            // A copy the app doesn't know of would never run out.
            drop(delete(&file));
            return Err(ServerError::Disk(e));
        }
        let added = self.add(std::slice::from_ref(&file)).await;
        if let Some(why) = added.refused.first() {
            let why = why.clone();
            drop(self.drop_copy(id));
            return Err(ServerError::Disk(why));
        }
        drop(self.change(|k| {
            let f = k.at(&file);
            if f.title.is_empty() {
                (f.title, f.author) = (about.title, about.author);
            }
        }));
        // Without the place there the book opens at its start, and the next time both agree.
        drop(self.agree(server, id).await);
        Ok(file)
    }

    /// Stops bringing a book here.
    pub fn far_stop(&self, id: &str) {
        self.far_change(|f| f.getting.remove(id));
    }

    /// Deletes a copy. The notes on it stay, for when it comes back.
    pub fn drop_copy(&self, id: &str) -> Result<(), String> {
        let server = self.kept().server.map(|k| k.id).unwrap_or_default();
        let found = self.kept().copies.into_iter().find(|c| c.id == id && c.server == server);
        found.map_or(Ok(()), |c| self.drop_one(&c))
    }

    pub(crate) fn drop_one(&self, copy: &Copy) -> Result<(), String> {
        // What can't be deleted stays known, so that it still runs out.
        delete(&copy.file)?;
        self.change(|k| {
            k.copies.retain(|c| c.file != copy.file);
            k.files.retain(|f| f.path != copy.file);
        })
    }

    /// Deletes every copy from every server. The notes on them stay.
    pub fn drop_every_copy(&self) -> Result<(), String> {
        self.far_change(|f| f.getting.clear());
        let wrong: Vec<String> = self.kept().copies.iter().filter_map(|c| self.drop_one(c).err()).collect();
        if wrong.is_empty() { Ok(()) } else { Err(wrong.join(" ")) }
    }

    /// The copy a file is, if it is one.
    pub fn copy_at(&self, file: &Path) -> Option<Copy> {
        self.kept().copies.into_iter().find(|c| c.file == file)
    }

    /// Whether a copy may be read now. The server is asked once more about one that ran out, and without its
    /// yes the answer is no.
    pub(crate) async fn may_read(&self, file: &Path) -> bool {
        let Some(copy) = self.copy_at(file) else {
            // A file in the folder of copies that the app has no licence for isn't read either.
            return !file.starts_with(self.reader().data().join("server"));
        };
        if copy.may_read(Timestamp::now()) {
            return true;
        }
        drop(self.far_sync(false).await);
        self.copy_at(file).is_some_and(|c| c.may_read(Timestamp::now()))
    }

    /// Makes the place in one copy the same here and there.
    async fn agree(&self, server: &Server, id: &str) -> Result<(), ServerError> {
        let there = server.reached(id).await?;
        let from = server.known().id.clone();
        let Some(copy) = self.kept().copies.into_iter().find(|c| c.id == id && c.server == from) else { return Ok(()) };
        let how = settle(&copy, there);
        let (ours, theirs) = match how {
            Settle::Nothing => return Ok(()),
            Settle::Tell(here) => {
                server.reach(id, here).await?;
                // The server may keep it in its own way, such as a finished book back at its start.
                (here, server.reached(id).await?)
            }
            Settle::Take(there) => (there, there),
        };
        let taken = matches!(how, Settle::Take(_));
        let kept = self.change(|k| {
            let Some(c) = k.copies.iter_mut().find(|c| c.id == id && c.server == from) else { return };
            (c.ours, c.theirs) = (ours, theirs);
            if taken {
                (c.at, c.done, c.moved) = (there.at, there.done, true);
                let file = c.file.clone();
                if there.done {
                    k.at(&file).reached = 1.0;
                }
            }
        });
        kept.map_err(ServerError::Disk)
    }

    /// Renews the copies of every server, deletes those a server took back, and makes the places the same. It says
    /// what the person has to know. A server that is away is no problem: the copies are there for that. Only when
    /// the person asked (`asked`) are they told that one couldn't be reached.
    pub async fn far_sync(&self, asked: bool) -> Result<String, String> {
        let _one = self.link().syncing.lock().await;
        let (mut gone, mut wrong, mut away) = (Vec::new(), Vec::new(), Vec::new());
        let active = self.kept().server.map(|k| k.id);
        for known in self.servers() {
            let mine: Vec<Copy> = self.kept().copies.into_iter().filter(|c| c.server == known.id).collect();
            let used = Some(&known.id) == active.as_ref();
            if mine.is_empty() && !(asked && used) {
                continue;
            }
            let name = if known.name.is_empty() { known.address.clone() } else { known.name.clone() };
            let Some(server) = self.signed_in(known).await else {
                wrong.push(format!("Connect to {name} again: the sign-in there has ended."));
                continue;
            };
            let ids: Vec<String> = mine.iter().map(|c| c.id.clone()).collect();
            let renewed = match server.renew(&ids).await {
                Ok(renewed) => renewed,
                Err(ServerError::Away) => {
                    away.push(name);
                    continue;
                }
                Err(e) if used => {
                    wrong.push(self.far_wrong(e).await);
                    continue;
                }
                Err(e) => {
                    wrong.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let from = server.known().id.clone();
            for (id, how) in renewed {
                match how {
                    Renewed::Until(ends) => wrong.extend(
                        self.change(|k| {
                            if let Some(c) = k.copies.iter_mut().find(|c| c.id == id && c.server == from) {
                                (c.ends, c.renewed) = (Some(ends), Some(Timestamp::now()));
                            }
                        })
                        .err(),
                    ),
                    Renewed::Gone => {
                        // It can't be read from now on, even if its file can't be deleted.
                        let that = |c: &&mut Copy| c.id == id && c.server == from;
                        wrong.extend(self.change(|k| k.copies.iter_mut().filter(that).for_each(|c| c.ends = None)).err());
                        if let Some(c) = mine.iter().find(|c| c.id == id) {
                            match self.drop_one(c) {
                                Ok(()) => gone.push(c.title.clone()),
                                Err(e) => wrong.push(e),
                            }
                        }
                    }
                }
            }
            for c in self.kept().copies.into_iter().filter(|c| c.server == from) {
                match self.agree(&server, &c.id).await {
                    Ok(()) => {}
                    Err(ServerError::Away) => {
                        away.push(name.clone());
                        break;
                    }
                    Err(e) => {
                        wrong.push(format!("{name}: {e}"));
                        break;
                    }
                }
            }
        }
        if asked {
            wrong.extend(away.iter().map(|name| {
                format!(
                    "{name} can't be reached. Check that it is on and that this device has a network. Copies that are here can be read."
                )
            }));
        }
        if !wrong.is_empty() {
            return Err(wrong.join(" "));
        }
        Ok(match gone.len() {
            0 => String::new(),
            1 => format!("The server took back {}. Your notes on it stay.", gone[0]),
            n => format!("The server took back {n} books. Your notes on them stay."),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use witty_app::Look;

    fn at(at: u64, done: bool) -> Reached {
        Reached { at, done }
    }

    #[test]
    fn the_side_that_moved_is_right_and_of_two_the_further() {
        let copy = |now: Reached| Copy { at: now.at, done: now.done, ours: at(2000, false), theirs: at(2000, false), ..Copy::default() };
        assert_eq!(settle(&copy(at(2000, false)), at(2000, false)), Settle::Nothing);
        assert_eq!(settle(&copy(at(1000, false)), at(2000, false)), Settle::Tell(at(1000, false)), "going back is moving too");
        assert_eq!(settle(&copy(at(2000, false)), at(500, false)), Settle::Take(at(500, false)));
        assert_eq!(settle(&copy(at(3000, false)), at(4000, false)), Settle::Take(at(4000, false)));
        assert_eq!(settle(&copy(at(5000, false)), at(4000, false)), Settle::Tell(at(5000, false)));
        assert_eq!(settle(&copy(at(9000, true)), at(9500, false)), Settle::Tell(at(9000, true)), "finished is furthest");
    }

    #[test]
    fn deleting_what_is_gone_is_no_problem() {
        assert_eq!(delete(&std::env::temp_dir().join("wittyreader-was-never-there")), Ok(()));
        assert!(delete(&std::env::temp_dir()).is_err(), "a folder isn't a copy");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a folder of modules: WITTYREADER_MODULES"]
    async fn signing_out_of_one_server_deletes_only_its_copies() {
        let modules = std::env::var("WITTYREADER_MODULES").expect("WITTYREADER_MODULES=<folder>");
        let data = std::env::temp_dir().join(format!("wittyreader-servers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let (library, _) = Library::start(Path::new(&modules), &data).expect("the modules start");
        let copies: Vec<Copy> = ["a", "b"]
            .into_iter()
            .map(|server| {
                let file = data.join(format!("{server}.pdf"));
                std::fs::write(&file, b"made up").expect("a copy");
                Copy { server: server.into(), id: "1".into(), file, ..Copy::default() }
            })
            .collect();
        library.change(|k| k.copies.clone_from(&copies)).expect("kept");
        assert!(library.drop_copies("a").is_empty());
        assert!(!copies[0].file.exists() && copies[1].file.exists());
        assert_eq!(library.kept().copies, copies[1..]);
        // Windows holds a running module's files a while longer: what stays is in the temporary folder.
        drop(std::fs::remove_dir_all(data));
    }

    /// Against a server of its own that has some books. Whoever runs it approves the code it prints, and stops
    /// the server when it says so.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a running server: WITTYREADER_SERVER, and WITTYREADER_MODULES"]
    async fn a_real_server_is_connected_read_from_and_left() {
        use std::io::Write as _;
        let modules = std::env::var("WITTYREADER_MODULES").expect("WITTYREADER_MODULES=<folder>");
        let address = std::env::var("WITTYREADER_SERVER").expect("WITTYREADER_SERVER=<address>");
        let data = std::env::temp_dir().join(format!("wittyreader-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let (library, _) = Library::start(Path::new(&modules), &data).expect("the modules start");
        let say = |words: String| {
            println!("{words}");
            std::io::stdout().flush().expect("told");
        };

        library.far_find(&address).await;
        assert!(matches!(library.far().step, Step::Found(_)), "not found: {}", library.far().problem);
        let me = library.clone();
        let pairing = tokio::spawn(async move { me.far_pair().await });
        let mut shown = None;
        for n in 0.. {
            match library.far().step {
                Step::In(_) => break,
                Step::Code(_, p) if shown.as_ref() != Some(&(p.code.clone(), p.pin.clone())) => {
                    say(format!("CODE {} {}", p.code, p.pin.as_deref().unwrap_or("-")));
                    shown = Some((p.code.clone(), p.pin.clone()));
                }
                _ => {}
            }
            assert!(n < 600, "never signed in: {}", library.far().problem);
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        pairing.await.expect("pairing ends");
        say(format!("signed in; {}", library.far().problem));

        let mut ids = Vec::new();
        for kind in ["book", "comic"] {
            for n in 0.. {
                library.far_look(kind, "").await;
                if !library.far().books.is_empty() || n > 60 {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            let far = library.far();
            say(format!("{kind}: {} listed of {}; {}", far.books.len(), far.total, far.problem));
            ids.extend(far.books.iter().take(2).map(|b| b.id.clone()));
        }
        assert!(ids.len() >= 2, "books are listed");

        let mut files = Vec::new();
        for id in &ids {
            match library.far_get(id).await {
                Ok(file) => {
                    assert!(file.starts_with(library.reader().data().join("server")) && file.is_file());
                    say(format!("here: {}", file.extension().unwrap_or_default().to_string_lossy()));
                    files.push((id.clone(), file));
                }
                Err(e) => panic!("a book can't be brought: {e}"),
            }
        }
        let server = library.server().expect("signed in");
        let copy = |id: &str| library.kept().copies.into_iter().find(|c| c.id == id).expect("a copy");

        // Read here: the server is told.
        let (id, file) = files[0].clone();
        let look = Look { width: 900.0, height: 700.0, text_scale: 1.0, locale: "en".into(), ..Look::default() };
        let opened = library.open(&file, &look).await.expect("a copy opens");
        let to = (opened.book.len() as f64 - 1.0).min(1.0);
        opened.book.go(to).await.expect("a place");
        library.reached(&file, &opened.book);
        library.change(|_| {}).expect("kept");
        let here = copy(&id);
        library.far_sync(true).await.expect("in step");
        let there = server.reached(&id).await.expect("the server's place");
        say(format!("read here to {}, the server has {}", here.at, there.at));
        assert_eq!(there.at, here.at);

        // Read there: it comes back.
        let further = Reached { at: here.at + 1000, done: false };
        server.reach(&id, further).await.expect("the server takes a place");
        let kept = server.reached(&id).await.expect("the server's place");
        library.far_sync(true).await.expect("in step");
        say(format!("read there to {}, here is {}", kept.at, copy(&id).at));
        assert_eq!((copy(&id).at, copy(&id).moved), (kept.at, true));
        let opened = library.open(&file, &look).await.expect("a copy opens again");
        say(format!("opens at {:?}", opened.book.place()));
        assert!((opened.book.place().0 - kept.at as f64 / 1000.0).abs() < 1.0);

        let (gone, its_file) = files[1].clone();
        library.drop_copy(&gone).expect("deleted");
        assert!(!its_file.exists() && !library.kept().copies.iter().any(|c| c.id == gone));

        say("STOP".into());
        tokio::time::sleep(Duration::from_secs(15)).await;
        let away = library.far_sync(true).await;
        say(format!("with the server away: {away:?}"));
        assert!(away.is_err_and(|e| e.contains("can't be reached")));
        assert!(library.far_sync(false).await.is_ok(), "nothing is said when nobody asked");
        assert!(library.open(&file, &look).await.is_ok(), "a copy is read without the server");
        let left = library.far_leave().await;
        say(format!("left: {left:?}"));
        assert!(library.kept().copies.is_empty() && files.iter().all(|(_, f)| !f.exists()));
        assert_eq!(library.far().step, Step::Out);
        // Windows holds a running module's files a while longer: what stays is in the temporary folder.
        drop(std::fs::remove_dir_all(data));
    }
}
