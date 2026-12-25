//! What goes into a script: its input, in parts that each stand in a file of their own.
//!
//! A part that got no answer is sent again as it was, and that changes nothing. So a connection that breaks never
//! leaves a hole and never brings anything twice.

use std::{
    io,
    time::{Duration, Instant},
};

use anyrig_provider_contract::link::Part;
use tokio::{net::unix::pipe, sync::mpsc, time};

use super::{super::Over, follow::WAITS};

/// How much goes in one part.
const PART: usize = 1024 * 1024;
/// How much is read at once, and how many of these wait while a part is on its way.
const PIECE: usize = 64 * 1024;
const WAITING: usize = 64;
/// So many parts may lie there before the script has read them. More would fill the disk there, and a copy that is told
/// to stop would come to its end all the same.
const AHEAD: u64 = 8;
/// How long a part waits for more, because each one is a request.
const MORE: Duration = Duration::from_millis(20);

/// Sends all of it. The script gets each part as soon as it is there. A part is sent again for this long when nobody
/// answers.
pub(super) async fn feed(
    over: &Over,
    there: &str,
    from: pipe::Receiver,
    lost: Duration,
) -> Result<(), String> {
    let (send, take) = mpsc::channel(WAITING);
    let (read, sent) = tokio::join!(read(from, send), send_all(over, there, take, lost));
    sent.and(read.map_err(|e| format!("the input cannot be read: {e}")))
}

async fn read(from: pipe::Receiver, to: mpsc::Sender<Vec<u8>>) -> io::Result<()> {
    let mut piece = vec![0; PIECE];
    loop {
        from.readable().await?;
        match from.try_read(&mut piece) {
            Ok(0) => return Ok(()),
            Ok(size) => {
                if to.send(piece[..size].to_vec()).await.is_err() {
                    return Ok(());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
}

async fn send_all(
    over: &Over,
    there: &str,
    mut from: mpsc::Receiver<Vec<u8>>,
    lost: Duration,
) -> Result<(), String> {
    for at in 0_u64.. {
        let (mut part, mut is_last) = (Vec::new(), false);
        while part.len() < PART {
            let more = if part.is_empty() {
                Ok(from.recv().await)
            } else {
                time::timeout(MORE, from.recv()).await
            };
            match more {
                Ok(Some(piece)) => part.extend(piece),
                Ok(None) => {
                    is_last = true;
                    break;
                }
                Err(_) => break,
            }
        }
        if at >= AHEAD && at.is_multiple_of(AHEAD / 2) {
            is_taken(over, &format!("{there}/in.{}", at - AHEAD), lost).await?;
        }
        // The first line says how long the part is, so the machine leaves one alone that is still being written.
        let word = if is_last { "last" } else { "more" };
        let mut whole = format!("{word} {}\n", part.len()).into_bytes();
        whole.append(&mut part);
        put(over, &format!("{there}/in.{at}"), &whole, lost).await?;
        if is_last {
            break;
        }
    }
    Ok(())
}

/// Waits until the script has read this part.
async fn is_taken(over: &Over, path: &str, lost: Duration) -> Result<(), String> {
    let mut since = Instant::now();
    loop {
        match over.link.size(path).await {
            Ok(None) => return Ok(()),
            // A script may take its time. Only silence counts.
            Ok(Some(_)) => since = Instant::now(),
            Err(failure) if since.elapsed() > lost => return Err(failure.message),
            Err(_) => {}
        }
        time::sleep(Duration::from_millis(500)).await;
    }
}

async fn put(over: &Over, path: &str, bytes: &[u8], lost: Duration) -> Result<(), String> {
    let since = Instant::now();
    let mut waits = WAITS.into_iter().cycle();
    loop {
        match over.link.put(path, Part::Whole, bytes).await {
            Ok(()) => return Ok(()),
            Err(failure) if since.elapsed() > lost => return Err(failure.message),
            Err(_) => time::sleep(waits.next().unwrap_or(lost)).await,
        }
    }
}
