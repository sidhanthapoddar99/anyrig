//! The one queue that the screen's thread sleeps on. Keys, numbers and answers each come from a thread of
//! their own, so a slow read never holds up a key.

pub(crate) mod source;
mod threads;

use std::{
    io::{self, IsTerminal},
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::Duration,
};

use anyrig_pages::SECTIONS;
use anyrig_types::cause::{Cause, Refusal};
use jiff::{Timestamp, tz::TimeZone};

use self::{
    source::Source,
    threads::{Links, Mail},
};
use crate::{
    app::{
        App,
        msg::{Effect, Msg},
    },
    terminal::{Owned, Screen},
};

/// How long the first picture waits for the first numbers. They nearly always come sooner, and then no
/// empty page flashes up.
const FIRST: Duration = Duration::from_millis(250);

/// The numbers of the section and of its page.
pub(crate) fn place(address: &str) -> Option<(usize, usize)> {
    let (section, page) = anyrig_pages::find(address)?;
    let at = SECTIONS.iter().position(|one| one.id == section.id)?;
    let tab = section.pages.iter().position(|one| one.id == page.id)?;
    Some((at, tab))
}

/// `changed` hears of every change of the work, and `seed` is what the keys of this screen's requests begin
/// with.
pub(crate) fn run(
    source: Arc<impl Source>,
    changed: Receiver<()>,
    seed: String,
    place: (usize, usize),
) -> Result<(), Refusal> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Refusal::new(
            Cause::Usage,
            "The terminal UI needs a terminal",
            "Run it without a pipe, or use anyrig status or anyrig serve",
        ));
    }
    let failed = |e: io::Error| {
        Refusal::new(
            Cause::Internal,
            format!("The terminal UI stopped: {e}"),
            "Open it again. If it happens again, report it at \
             https://github.com/sidhanthapoddar99/anyrig/issues",
        )
    };
    let (mut screen, terminal) = Owned::enter().map_err(failed)?;
    let (mut links, inbox) = Links::start(source, changed).map_err(failed)?;
    let mut app = App::new(terminal, TimeZone::system(), Timestamp::now(), place, seed);
    let ended = turn(&mut app, &mut screen, &mut links, &inbox);
    // The terminal is given back before anything is said about the end.
    drop(screen);
    ended.map_err(failed)
}

/// Takes what waits, changes the state and draws, until the person leaves. It sleeps in between.
fn turn(
    app: &mut App,
    screen: &mut impl Screen,
    links: &mut Links,
    inbox: &Receiver<Mail>,
) -> io::Result<()> {
    let mut wait = FIRST;
    loop {
        let first = match inbox.recv_timeout(wait) {
            Ok(mail) => Some(mail),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(io::Error::other("nothing reads the keys any more"));
            }
        };
        let now = Timestamp::now();
        // Every message meets the time it came at.
        let asked = app.take(Msg::Tick(now));
        if carry_out(asked, app, screen, links)? {
            return Ok(());
        }
        let mails = first.into_iter().chain(inbox.try_iter()).collect();
        if deal_with(mails, app, screen, links)? {
            return Ok(());
        }
        if app.take_changed() {
            screen.draw(app)?;
        }
        wait = to_next_second(now);
    }
}

/// True when the person leaves.
fn deal_with(
    mails: Vec<Mail>,
    app: &mut App,
    screen: &mut impl Screen,
    links: &mut Links,
) -> io::Result<bool> {
    // The person pressed the key while the old numbers were on the screen, so it acts on them.
    let (keys, rest): (Vec<_>, Vec<_>) = mails.into_iter().partition(Mail::is_from_the_person);
    for mail in keys.into_iter().chain(rest) {
        let msg = match mail {
            Mail::Said(msg) => msg,
            Mail::Numbers => match links.numbers() {
                Some(read) => {
                    let asked = app.take(Msg::Zone(TimeZone::system()));
                    if carry_out(asked, app, screen, links)? {
                        return Ok(true);
                    }
                    Msg::Read(read)
                }
                None => continue,
            },
            Mail::GoOn => {
                screen.take_again()?;
                screen.draw(app)?;
                continue;
            }
            Mail::ReadAgain => {
                links.read_now();
                continue;
            }
            Mail::End => return Ok(true),
            Mail::Failed(why) => return Err(io::Error::other(why)),
        };
        let asked = app.take(msg);
        if carry_out(asked, app, screen, links)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Does what a message asked for. One that is dropped is never asked for again, because the app waits for it.
/// True when the program has to end.
fn carry_out(
    effects: Vec<Effect>,
    app: &App,
    screen: &mut impl Screen,
    links: &mut Links,
) -> io::Result<bool> {
    for effect in effects {
        match effect {
            Effect::Quit => return Ok(true),
            Effect::Pause => {
                screen.pause()?;
                screen.draw(app)?;
            }
            Effect::Mouse(on) => screen.mouse(on)?,
            Effect::Read => links.read_now(),
            Effect::Change { key, value } => links.change(key, value),
            Effect::Ask { number, ask } => links.ask(number, *ask),
        }
    }
    Ok(false)
}

/// Shortly after the clock's next second, so that one picture shows the new time.
fn to_next_second(now: Timestamp) -> Duration {
    let past = now.subsec_millisecond().unsigned_abs();
    Duration::from_millis(u64::from(1005 - past.min(999)))
}

#[cfg(test)]
mod tests;
