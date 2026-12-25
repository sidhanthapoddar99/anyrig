//! One call that follows a script, and its two streams from there into the pipes of whoever reads them here.

use std::{io, time::Duration};

use tokio::{
    net::unix::pipe,
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender},
        watch,
    },
    time::{Instant, sleep_until},
};

use super::{
    super::{Over, call::told},
    lines::{Item, Lines, Places, Stopped},
};

/// How long to wait before the next try, one after another.
pub(super) const WAITS: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];
/// The machine says something at least every five seconds. After this long without a word the connection is dead.
const SILENT: Duration = Duration::from_mins(1);

/// Runs one call that follows a script, and hands on what comes. `places` says afterwards how far it came, also
/// when it broke.
pub(super) async fn follow(
    over: &Over,
    code: &str,
    places: &mut Places,
    to: &UnboundedSender<Item>,
) -> Result<Stopped, String> {
    let mut lines = Lines::new(places, to);
    let (heard, last) = watch::channel((Instant::now(), None));
    let outcome = {
        let mut take = |piece: &[u8]| {
            let bad = heard.borrow().1.or_else(|| lines.take(piece).err());
            heard.send_replace((Instant::now(), bad));
        };
        let silent = async {
            let mut last = last;
            loop {
                let (at, bad) = *last.borrow_and_update();
                if let Some(bad) = bad {
                    return format!("its answer makes no sense: {bad}");
                }
                tokio::select! {
                    () = sleep_until(at + SILENT) => return "the connection went silent".to_owned(),
                    changed = last.changed() => if changed.is_err() { std::future::pending::<()>().await },
                }
            }
        };
        tokio::select! {
            outcome = over.link.code(code, &mut take) => outcome,
            why = silent => return Err(why),
        }
    };
    if let Some(bad) = heard.borrow().1 {
        return Err(format!("its answer makes no sense: {bad}"));
    }
    match (outcome, lines.end.take()) {
        (_, Some(end)) => Ok(end),
        (Err(failure), None) => Err(failure.message),
        (Ok(outcome), None) => Err(told(&outcome)),
    }
}

/// Writes both streams into their pipes. When nobody reads one of them any more it says so once, and drops the rest.
pub(super) async fn hand_on(
    mut from: UnboundedReceiver<Item>,
    mut pipes: [Option<pipe::Sender>; 2],
    left: &watch::Sender<bool>,
) {
    while let Some(item) = from.recv().await {
        match item {
            Item::Text(which, text) => {
                if let Some(pipe) = &mut pipes[which]
                    && write_all(pipe, &text).await.is_err()
                {
                    pipes[which] = None;
                    left.send_replace(true);
                }
            }
            Item::Taken(done) => {
                let _ = done.send(());
            }
        }
    }
}

async fn write_all(to: &pipe::Sender, mut text: &[u8]) -> io::Result<()> {
    while !text.is_empty() {
        to.writable().await?;
        match to.try_write(text) {
            Ok(size) => text = &text[size..],
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
