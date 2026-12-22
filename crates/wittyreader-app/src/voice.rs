// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The voices of the person's own system, which read books aloud a sentence at a time: SAPI's successor on
//! Windows, AVSpeech on macOS and Speech Dispatcher on Linux. Words go to the system and nowhere else.
//! A test never has one: what it gets makes no sound.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use wittyreader::library::{Voice, language};

/// Something to say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    /// Its number, which comes back when it was said.
    pub n: u64,
    /// The words.
    pub text: String,
    /// The language they are in, as BCP 47 names it.
    pub language: String,
    /// The voice the person chose for it, by the system's name.
    pub voice: Option<String>,
    /// How fast. 1 is usual.
    pub speed: f32,
}

/// Hears that a line was said to its end, or why it couldn't be. One that was stopped isn't heard of again.
pub type Told = Arc<dyn Fn(u64, Result<(), String>) + Send + Sync>;

/// A system's voices.
pub trait Speaker {
    /// The voices there are.
    fn voices(&mut self) -> Vec<Voice>;
    /// Says something now. What is being said stops.
    fn say(&mut self, line: Line) -> Result<(), String>;
    /// Says nothing more.
    fn hush(&mut self);
}

/// A number no other line has.
pub fn number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// The voices of this system.
pub fn speaker(told: Told) -> Result<Box<dyn Speaker>, String> {
    if cfg!(test) { Ok(Box::new(Silent(told))) } else { system::speaker(told) }
}

/// Says nothing, and is done at once.
struct Silent(Told);

impl Speaker for Silent {
    fn voices(&mut self) -> Vec<Voice> {
        Vec::new()
    }

    fn say(&mut self, line: Line) -> Result<(), String> {
        (self.0)(line.n, Ok(()));
        Ok(())
    }

    fn hush(&mut self) {}
}

/// How good a voice is to listen to for hours. Systems list toys and old ones among the others.
fn rank(v: &Voice) -> u8 {
    let id = v.id.to_lowercase();
    match () {
        () if id.contains("premium") => 0,
        () if id.contains("enhanced") || id.contains("natural") => 1,
        () if id.contains("eloquence") => 4,
        () if id.contains("speech.synthesis.voice") => 5,
        () if id.contains("super-compact") => 3,
        () => 2,
    }
}

/// The voice for a line: the one that was chosen, else the best of its language, those of the same country
/// first. None: the system has none for it.
fn best<'a>(voices: &'a [Voice], line: &Line) -> Option<&'a Voice> {
    let chosen = line.voice.as_ref().and_then(|id| voices.iter().find(|v| v.id == *id));
    chosen.or_else(|| {
        let tag = |t: &str| t.replace('_', "-").to_lowercase();
        let (whole, of) = (tag(&line.language), language(&line.language));
        voices.iter().filter(|v| language(&v.language) == of).min_by_key(|v| (rank(v), tag(&v.language) != whole))
    })
}

#[cfg(any(windows, target_os = "macos"))]
mod system {
    use super::{Line, Speaker, Told, Voice, best};
    use std::sync::{Arc, Mutex};
    use tts::Tts;

    struct Own {
        tts: Tts,
        /// What is being said: the system's name for it, and its number.
        now: Arc<Mutex<Option<(String, u64)>>>,
        voices: Vec<(Voice, tts::Voice)>,
    }

    /// The system's rate for a speed.
    fn rate(speed: f32) -> f32 {
        if !cfg!(target_os = "macos") {
            // Windows counts as the person does.
            return speed.clamp(0.5, 6.0);
        }
        // AVSpeech has its usual speed at 0.5, and gets fast soon after it.
        if speed <= 1.0 { speed * 0.5 } else { 0.5 + (speed - 1.0) * 0.1 }.clamp(0.1, 0.7)
    }

    pub fn speaker(told: Told) -> Result<Box<dyn Speaker>, String> {
        let tts = Tts::default().map_err(|e| format!("This system's voice can't be used: {e}"))?;
        let now: Arc<Mutex<Option<(String, u64)>>> = Arc::default();
        let saying = now.clone();
        let ended = move |id: tts::UtteranceId| {
            let mut saying = saying.lock().unwrap_or_else(|p| p.into_inner());
            // One that was stopped may end a moment after the next has begun.
            if let Some((_, n)) = saying.take_if(|(own, _)| *own == format!("{id:?}")) {
                drop(saying);
                told(n, Ok(()));
            }
        };
        tts.on_utterance_end(Some(Box::new(ended))).map_err(|e| format!("This system's voice can't be used: {e}"))?;
        Ok(Box::new(Own { tts, now, voices: Vec::new() }))
    }

    impl Own {
        fn known(&mut self) {
            if self.voices.is_empty() {
                let all = self.tts.voices().map_err(|e| log::warn!("The voices can't be listed: {e}")).unwrap_or_default();
                let named = |v: tts::Voice| (Voice { id: v.id(), name: v.name(), language: v.language().to_string() }, v);
                self.voices = all.into_iter().map(named).collect();
            }
        }
    }

    impl Speaker for Own {
        fn voices(&mut self) -> Vec<Voice> {
            self.known();
            self.voices.iter().map(|(v, _)| v.clone()).collect()
        }

        fn say(&mut self, line: Line) -> Result<(), String> {
            self.hush();
            let all = self.voices();
            let voice = best(&all, &line).and_then(|b| self.voices.iter().find(|(v, _)| v.id == b.id)).map(|(_, v)| v.clone());
            let wrong = |e: tts::Error| format!("This system's voice can't read this: {e}");
            if let Some(voice) = voice {
                self.tts.set_voice(&voice).map_err(wrong)?;
            }
            self.tts.set_rate(rate(line.speed)).map_err(wrong)?;
            let mut now = self.now.lock().unwrap_or_else(|p| p.into_inner());
            let id = self.tts.speak(line.text, false).map_err(wrong)?;
            *now = id.map(|id| (format!("{id:?}"), line.n));
            Ok(())
        }

        fn hush(&mut self) {
            let was = self.now.lock().unwrap_or_else(|p| p.into_inner()).take();
            if was.is_some()
                && let Err(e) = self.tts.stop()
            {
                log::warn!("The voice can't be stopped: {e}");
            }
        }
    }

    #[test]
    fn a_speed_is_the_system_s_own() {
        assert!(rate(0.5) < rate(1.0) && rate(1.0) < rate(2.5));
        assert_eq!(rate(1.0), if cfg!(target_os = "macos") { 0.5 } else { 1.0 });
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::{Line, Speaker, Told, Voice, best};
    use ssip_client_async::{
        Client, ClientName, ClientResult, ClientScope, EventType, MessageScope, NotificationType,
        fifo::synchronous::{Builder, UnixStream},
    };
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{Sender, channel},
    };

    type Line_ = Client<UnixStream>;

    struct Own {
        orders: Sender<Line>,
        /// The number of the line that is wanted now. 0: none.
        wanted: Arc<AtomicU64>,
        /// A second connection, which stops what the first one says: the first waits for it to end.
        stops: Arc<Mutex<Line_>>,
        speaks: u32,
        voices: Vec<Voice>,
    }

    fn connect(part: &str) -> ClientResult<Line_> {
        let builder = Builder::new();
        let mut c = match builder.build() {
            Ok(c) => c,
            // It starts when it is first needed.
            Err(_) => builder.with_spawn()?.build()?,
        };
        c.set_client_name(ClientName::with_component("user", "wittyreader", part))?.check_client_name_set()?;
        Ok(c)
    }

    /// Speech Dispatcher's rate for a speed, from -100 to 100.
    fn rate(speed: f32) -> i8 {
        if speed <= 1.0 { (speed - 1.0) * 200.0 } else { (speed - 1.0) * 66.0 }.clamp(-100.0, 100.0) as i8
    }

    /// The words as the protocol takes them: in one line, which isn't the lone dot that ends a message.
    fn plain(text: &str) -> String {
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.starts_with('.') { format!(" {line}") } else { line }
    }

    fn stop(with: &Mutex<Line_>, who: u32) {
        let mut c = with.lock().unwrap_or_else(|p| p.into_inner());
        // A client's own number names everything it says.
        let how = c.cancel(MessageScope::Message(who)).and_then(|c| c.receive().map(|_| ()));
        if let Err(e) = how {
            log::warn!("The voice can't be stopped: {e}");
        }
    }

    /// Says a line, and waits until it is said. `false`: it was stopped.
    fn say(c: &mut Line_, line: &Line, voice: Option<&Voice>, still: impl Fn() -> bool) -> ClientResult<bool> {
        c.set_rate(ClientScope::Current, rate(line.speed))?.receive()?;
        if !line.language.is_empty() {
            c.set_language(ClientScope::Current, &line.language)?.receive()?;
        }
        if let Some(v) = voice {
            c.set_synthesis_voice(ClientScope::Current, &v.id)?.receive()?;
        }
        c.speak()?.check_receiving_data()?;
        let id = c.send_line(&plain(&line.text))?.receive_message_id()?.to_string();
        still();
        loop {
            let e = c.receive_event()?;
            if e.id.message == id {
                match e.ntype {
                    EventType::End => return Ok(true),
                    EventType::Cancel => return Ok(false),
                    _ => {}
                }
            }
        }
    }

    pub fn speaker(told: Told) -> Result<Box<dyn Speaker>, String> {
        let none = |e| format!("This system has no voice that answers. Its speech service is called Speech Dispatcher: {e}");
        let mut speaks = connect("book").map_err(none)?;
        let mut stops = connect("stop").map_err(none)?;
        let number = speaks.history_get_client_id().and_then(|c| c.receive_client_id()).map_err(none)?;
        for what in [NotificationType::End, NotificationType::Cancel] {
            speaks.set_notification(what, true).and_then(|c| c.receive()).map_err(none)?;
        }
        let listed = stops.list_synthesis_voices().and_then(|c| c.receive_synthesis_voices());
        let voices = listed.map_err(|e| log::warn!("The voices can't be listed: {e}")).unwrap_or_default();
        let voices: Vec<Voice> =
            voices.into_iter().map(|v| Voice { id: v.name.clone(), name: v.name, language: v.language.unwrap_or_default() }).collect();
        let (wanted, stops) = (Arc::new(AtomicU64::new(0)), Arc::new(Mutex::new(stops)));
        let (orders, waiting) = channel::<Line>();
        let (want, halt, all) = (wanted.clone(), stops.clone(), voices.clone());
        let run = move || {
            for line in waiting {
                let still = || want.load(Ordering::SeqCst) == line.n;
                if !still() {
                    continue;
                }
                // One that was stopped just as it was sent is stopped again, now that it is there to be stopped.
                let check = || {
                    let on = still();
                    if !on {
                        stop(&halt, number);
                    }
                    on
                };
                let voice = line.voice.as_ref().and_then(|_| best(&all, &line));
                match say(&mut speaks, &line, voice, check) {
                    Ok(true) if still() => told(line.n, Ok(())),
                    Ok(_) => {}
                    Err(e) => {
                        told(line.n, Err(format!("This system's voice stopped answering: {e}")));
                        match connect("book") {
                            Ok(c) => speaks = c,
                            Err(_) => return,
                        }
                    }
                }
            }
        };
        std::thread::Builder::new().name("voice".into()).spawn(run).map_err(|e| format!("The voice can't start: {e}"))?;
        Ok(Box::new(Own { orders, wanted, stops, speaks: number, voices }))
    }

    impl Speaker for Own {
        fn voices(&mut self) -> Vec<Voice> {
            self.voices.clone()
        }

        fn say(&mut self, line: Line) -> Result<(), String> {
            self.hush();
            self.wanted.store(line.n, Ordering::SeqCst);
            self.orders.send(line).map_err(|_| "This system's voice stopped answering. Start the app again to use it.".to_owned())
        }

        fn hush(&mut self) {
            if self.wanted.swap(0, Ordering::SeqCst) != 0 {
                stop(&self.stops, self.speaks);
            }
        }
    }

    #[test]
    fn words_never_end_the_message_they_are_in() {
        assert_eq!(plain("One\r\n.\r\ntwo"), "One . two");
        assert_eq!(plain(". . ."), " . . .");
        assert_eq!((rate(0.5), rate(1.0), rate(2.5)), (-100, 0, 99));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(id: &str, language: &str) -> Voice {
        Voice { id: id.into(), name: id.into(), language: language.into() }
    }

    #[test]
    fn a_test_is_silent() {
        let (tell, heard) = std::sync::mpsc::channel();
        let mut s = speaker(Arc::new(move |n, how| tell.send((n, how)).unwrap())).unwrap();
        s.say(Line { n: 7, text: "Nobody hears this.".into(), ..Line::default() }).unwrap();
        assert_eq!(heard.recv().unwrap(), (7, Ok(())));
        assert!(s.voices().is_empty(), "it isn't the system's");
    }

    #[test]
    fn a_book_is_read_in_its_own_language_by_the_best_voice() {
        let all = [
            voice("com.apple.speech.synthesis.voice.Bells", "en-US"),
            voice("com.apple.voice.compact.en-US.A", "en-US"),
            voice("com.apple.voice.compact.en-GB.B", "en-GB"),
            voice("com.apple.voice.enhanced.fr-FR.C", "fr-FR"),
        ];
        let id = |language: &str, chosen: Option<&str>| {
            let line = Line { language: language.into(), voice: chosen.map(Into::into), ..Line::default() };
            best(&all, &line).map(|v| v.name.rsplit('.').next().unwrap().to_owned())
        };
        assert_eq!(id("en_GB", None).as_deref(), Some("B"));
        assert_eq!(id("en", None).as_deref(), Some("A"));
        assert_eq!(id("fr", None).as_deref(), Some("C"));
        assert_eq!(id("en", Some("com.apple.speech.synthesis.voice.Bells")).as_deref(), Some("Bells"));
        assert_eq!(id("en", Some("one that was taken off")).as_deref(), Some("A"));
        assert_eq!(id("ja", None), None);
    }
}
