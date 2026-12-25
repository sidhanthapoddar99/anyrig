//! The threads beside the screen's own: one reads the numbers, one makes changes, one waits for keys and
//! one hears the system.

use std::{
    io,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

use anyrig_inventory::view::Snapshot;
use anyrig_types::cause::Refusal;
use crossterm::event::{Event, KeyEventKind, read};
use serde_json::Value;

use super::source::{self, Source};
use crate::{
    app::{msg::Msg, work::Ask},
    terminal::signals::{self, Told},
};

const BETWEEN_READS: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub(super) enum Mail {
    Said(Msg),
    /// New numbers lie in the slot.
    Numbers,
    /// The work has changed what there is to read.
    ReadAgain,
    /// The program goes on after a pause.
    GoOn,
    End,
    /// The screen cannot go on, and this is why.
    Failed(String),
}

impl Mail {
    pub(super) const fn is_from_the_person(&self) -> bool {
        matches!(
            self,
            Self::Said(Msg::Key(_) | Msg::Mouse(_) | Msg::Paste(_) | Msg::Resized(..))
        )
    }
}

type Read = Result<Box<Snapshot>, Refusal>;

/// It holds only the newest numbers, so a terminal that takes no output does not pile them up.
type Slot = Arc<Mutex<Option<Read>>>;

/// The ways from the screen's thread to the others.
pub(super) struct Links {
    slot: Slot,
    asks: Sender<()>,
    changes: Sender<(&'static str, Value)>,
    /// Prices, which wait until the person stops typing.
    quotes: Sender<(u64, Ask)>,
    /// Everything else for the engine.
    asked: Sender<(u64, Ask)>,
}

/// Tells the screen when its thread ends by a panic, because the screen would wait for it for ever.
struct Alarm(Sender<Mail>);

impl Drop for Alarm {
    fn drop(&mut self) {
        if thread::panicking() {
            let why = "a part of it failed, and the message above says where".to_owned();
            let _ = self.0.send(Mail::Failed(why));
        }
    }
}

pub(super) fn start(
    name: &str,
    mail: &Sender<Mail>,
    work: impl FnOnce(Sender<Mail>) + Send + 'static,
) -> io::Result<()> {
    let mail = mail.clone();
    thread::Builder::new()
        .name(format!("anyrig-tui-{name}"))
        .spawn(move || {
            let alarm = Alarm(mail.clone());
            work(mail);
            drop(alarm);
        })
        .map(drop)
}

impl Links {
    /// Starts every thread.
    pub(super) fn start(
        source: Arc<impl Source>,
        changed: Receiver<()>,
    ) -> io::Result<(Self, Receiver<Mail>)> {
        let (links, mail, inbox) = Self::with(source, changed)?;
        let told = mail.clone();
        signals::listen(move |what| {
            let _ = told.send(match what {
                Told::End => Mail::End,
                Told::GoOn => Mail::GoOn,
            });
        })?;
        start("keys", &mail, read_keys)?;
        Ok((links, inbox))
    }

    /// Those that need no terminal.
    pub(super) fn with(
        source: Arc<impl Source>,
        changed: Receiver<()>,
    ) -> io::Result<(Self, Sender<Mail>, Receiver<Mail>)> {
        let (mail, inbox) = channel();
        let (asks, asked) = channel();
        let (changes, wanted) = channel();
        let slot = Slot::default();
        let (its, reads) = (slot.clone(), source.clone());
        start("numbers", &mail, move |mail| {
            read_numbers(&*reads, &its, &asked, &mail);
        })?;
        let (its, works) = (source.clone(), source.clone());
        start("changes", &mail, move |mail| {
            make_changes(&*its, &wanted, &mail);
        })?;
        start("work", &mail, move |mail| {
            source::follow(&*works, &changed, &mail);
        })?;
        let (quotes, prices) = channel();
        let its = source.clone();
        start("prices", &mail, move |mail| {
            source::quotes(&its, &prices, &mail);
        })?;
        let (work, questions) = channel::<(u64, Ask)>();
        start("questions", &mail, move |mail| {
            for (number, ask) in questions {
                source::ask(&source, number, ask, &mail);
            }
        })?;
        let links = Self {
            slot,
            asks,
            changes,
            quotes,
            asked: work,
        };
        Ok((links, mail, inbox))
    }

    /// The newest numbers, once.
    pub(super) fn numbers(&self) -> Option<Read> {
        lock(&self.slot).take()
    }

    /// A thread that is gone has said so itself.
    pub(super) fn read_now(&self) {
        let _ = self.asks.send(());
    }

    pub(super) fn change(&self, key: &'static str, value: Value) {
        let _ = self.changes.send((key, value));
    }

    pub(super) fn ask(&self, number: u64, ask: Ask) {
        let way = match ask {
            Ask::QuoteStart(_) | Ask::QuoteLonger { .. } => &self.quotes,
            _ => &self.asked,
        };
        let _ = way.send((number, ask));
    }
}

fn lock(slot: &Mutex<Option<Read>>) -> std::sync::MutexGuard<'_, Option<Read>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read_numbers(source: &impl Source, slot: &Slot, asked: &Receiver<()>, mail: &Sender<Mail>) {
    loop {
        let read = source.read().map(Box::new);
        let had_one = lock(slot).replace(read).is_some();
        // One message is enough for all the numbers that nobody took.
        if !had_one && mail.send(Mail::Numbers).is_err() {
            return;
        }
        match asked.recv_timeout(BETWEEN_READS) {
            Ok(()) => while asked.try_recv().is_ok() {},
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn make_changes(
    source: &impl Source,
    wanted: &Receiver<(&'static str, Value)>,
    mail: &Sender<Mail>,
) {
    for (key, value) in wanted {
        let done = source.change(key, &value);
        // Read again at once, so that the person sees what they changed.
        let done = done.map(|()| source.read().map(Box::new));
        if mail.send(Mail::Said(Msg::Changed(done))).is_err() {
            return;
        }
    }
}

fn read_keys(mail: Sender<Mail>) {
    loop {
        let msg = match read() {
            Ok(Event::Key(key)) if key.kind != KeyEventKind::Release => Msg::Key(key),
            Ok(Event::Mouse(event)) => Msg::Mouse(event),
            Ok(Event::Paste(text)) => Msg::Paste(text),
            Ok(Event::Resize(width, height)) => Msg::Resized(width, height),
            Ok(_) => continue,
            Err(error) => {
                let _ = mail.send(Mail::Failed(format!("no key can be read: {error}")));
                return;
            }
        };
        if mail.send(Mail::Said(msg)).is_err() {
            return;
        }
    }
}
