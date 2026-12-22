// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the app does beside its window: the modules are asked, files are read and pictures are made ready on
//! other threads, and what comes of it wakes the window.

use crate::artwork::{Decoded, decode};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};
use tokio::{runtime::Runtime, sync::Notify};
use witty_api::Problem;
use witty_app::{Event, Hit, Place};
use witty_shell::Waker;
use wittyreader::{
    library::{Added, Library, Shelf, picture},
    reader::Opened,
};

/// How long after something changed the library is looked at again: files are often found many at a time.
const SETTLE: Duration = Duration::from_millis(350);

/// Something came of the work.
pub enum Done {
    /// The modules run, or can't. With them come things to say.
    Started(Result<(Library, Vec<String>), String>),
    /// The library as it is now.
    Shelf(Box<Shelf>),
    /// Files and folders were added. The file is to be opened.
    Added(Added, Option<PathBuf>),
    /// A book is open, or can't be.
    Opened(PathBuf, Result<Box<Opened>, String>),
    /// A page of a module is there, for the entry of the trail with this number.
    Place(u64, Result<Place, String>),
    /// What a page of a module answered.
    Answer(u64, Box<witty_app::Done>),
    /// The open book turned to another page, or there was none.
    Turned(Result<bool, String>),
    /// What was looked for in the open book, and where it is.
    Found(String, Result<Vec<Hit>, String>),
    /// The person's marks changed. With words to say, or why it didn't work.
    Marked(Result<String, String>),
    /// A picture was read.
    Picture(String, Option<Decoded>),
    /// Something to say: how it went.
    Say(Result<String, String>),
    /// Something to keep in a file the person chooses, by this name.
    Save(String, Vec<u8>),
}

/// The threads that work, and where what they did arrives.
pub struct Work {
    runtime: Runtime,
    sender: Sender<Done>,
    arrived: Receiver<Done>,
    waker: Waker,
    /// The library changed.
    changed: Arc<Notify>,
}

/// A problem in plain words.
pub fn said(p: &Problem) -> String {
    if p.detail.is_empty() { p.title.clone() } else { format!("{}. {}", p.title.trim_end_matches('.'), p.detail) }
}

impl Work {
    /// The threads, which start the modules at once.
    pub fn new(modules: PathBuf, data: PathBuf, waker: Waker) -> std::io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(3).thread_name("reader").build()?;
        let (sender, arrived) = channel();
        let work = Self { runtime, sender, arrived, waker, changed: Arc::default() };
        let (tell, changed) = (work.teller(), work.changed.clone());
        work.runtime.spawn(async move {
            // Starting a module reads and writes files.
            let started = tokio::task::block_in_place(|| Library::start(&modules, &data));
            let library = match started {
                Ok((library, notes)) => {
                    tell(Done::Started(Ok((library.clone(), notes))));
                    library
                }
                Err(e) => return tell(Done::Started(Err(e))),
            };
            for m in library.reader().modules() {
                let (mut events, changed, tell) = (m.events(), changed.clone(), tell.clone());
                tokio::spawn(async move {
                    while let Some(e) = events.next().await {
                        match e {
                            Event::Changed => changed.notify_one(),
                            Event::Scan { running: false, .. } => changed.notify_one(),
                            Event::Note(n) => {
                                let words = if n.text.is_empty() { n.title } else { n.text };
                                tell(Done::Say(if matches!(n.tone.as_str(), "danger" | "error" | "warning") {
                                    Err(words)
                                } else {
                                    Ok(words)
                                }));
                            }
                            _ => {}
                        }
                    }
                });
            }
            tell(Done::Shelf(Box::new(library.shelf().await)));
            let (adopted, again) = (library.clone(), changed.clone());
            tokio::spawn(async move {
                adopted.adopt().await;
                again.notify_one();
            });
            loop {
                changed.notified().await;
                tokio::time::sleep(SETTLE).await;
                tell(Done::Shelf(Box::new(library.shelf().await)));
            }
        });
        Ok(work)
    }

    fn teller(&self) -> impl Fn(Done) + Clone + Send + Sync + 'static {
        let (sender, waker) = (self.sender.clone(), self.waker.clone());
        move |done| {
            // Nobody listens once the window has closed.
            if sender.send(done).is_ok() {
                waker.wake();
            }
        }
    }

    /// Does something, and wakes the window with what came of it.
    pub fn start(&self, what: impl Future<Output = Done> + Send + 'static) {
        let tell = self.teller();
        self.runtime.spawn(async move { tell(what.await) });
    }

    /// Does something to the library, says how it went, and has it looked at again.
    pub fn alter(&self, what: impl Future<Output = Result<String, String>> + Send + 'static) {
        let (tell, changed) = (self.teller(), self.changed.clone());
        self.runtime.spawn(async move {
            let how = what.await;
            changed.notify_one();
            if !matches!(&how, Ok(words) if words.is_empty()) {
                tell(Done::Say(how));
            }
        });
    }

    /// The library changed: it is looked at again.
    pub fn changed(&self) {
        self.changed.notify_one();
    }

    /// Reads a picture for the size it is shown at. `url` is its name on the page, and `address` where it is.
    pub fn picture(&self, library: &Library, url: String, address: String, size: (u32, u32)) {
        let library = library.clone();
        self.start(async move {
            let read = async {
                let (module, address) = if address.starts_with("data:") { (0, address.as_str()) } else { picture(&address)? };
                let bytes = library.reader().modules().get(module)?.read(address).await;
                let bytes = bytes.map_err(|p| log::warn!("A picture isn't there: {}", said(&p))).ok()?;
                tokio::task::spawn_blocking(move || decode(&bytes, size)).await.ok()?
            };
            let picture = read.await;
            Done::Picture(url, picture)
        });
    }

    /// What arrived since the last time.
    pub fn arrived(&self) -> Vec<Done> {
        self.arrived.try_iter().collect()
    }

    /// Waits until something is done: only as the app ends.
    pub fn finish(&self, what: impl Future<Output = ()>) {
        self.runtime.block_on(async { drop(tokio::time::timeout(Duration::from_secs(5), what).await) });
    }
}
