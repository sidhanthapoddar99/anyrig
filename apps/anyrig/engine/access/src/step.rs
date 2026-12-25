//! A step of anyrig's own on the server, such as a look at a folder there.

use std::{
    io::{self, Write},
    sync::{Arc, Mutex, PoisonError},
};

use anyrig_base::random;
use anyrig_types::cause::Refusal;

use crate::{
    Access, script,
    session::{Closed, Event, Session, Sink},
};

/// The most that a step may say. A list of a million files is shorter.
const MOST: usize = 256 * 1024 * 1024;
/// The most that is kept of its errors.
const ERRORS: usize = 64 * 1024;

/// What a step said until it ended.
#[derive(Debug, Default)]
pub(crate) struct Said {
    pub(crate) out: Vec<u8>,
    pub(crate) err: String,
}

/// Keeps what is written into it, up to a limit.
#[derive(Clone)]
pub(crate) struct Kept {
    text: Arc<Mutex<Vec<u8>>>,
    most: usize,
}

impl Kept {
    pub(crate) fn new(most: usize) -> Self {
        Self {
            text: Arc::default(),
            most,
        }
    }

    /// For what a step says about what went wrong.
    pub(crate) fn errors() -> Self {
        Self::new(ERRORS)
    }

    pub(crate) fn sink(&self) -> Sink {
        Sink {
            file: None,
            also: Some(Box::new(self.clone())),
        }
    }

    pub(crate) fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.text.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn take_text(&self) -> String {
        String::from_utf8_lossy(&self.take()).into_owned()
    }
}

impl Write for Kept {
    /// What goes beyond the limit is dropped, and the step still runs to its end.
    fn write(&mut self, piece: &[u8]) -> io::Result<usize> {
        let mut text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
        let room = self.most.saturating_sub(text.len()).min(piece.len());
        text.extend_from_slice(&piece[..room]);
        Ok(piece.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Access {
    /// Brings a step to the server, where it waits for the word to begin.
    pub(crate) async fn begin_step(&self, body: &str) -> Result<Session, Refusal> {
        let secret = random::bytes::<16>()?.map(|byte| format!("{byte:02x}"));
        let secret = secret.concat();
        let script = script::step(&secret, body);
        self.begin(&secret, &script, false)
            .await
            .map_err(|failed| self.refusal(failed))
    }

    /// Runs a step to its end. A broken connection is a refusal.
    pub(crate) async fn step(&self, body: &str) -> Result<Said, Refusal> {
        self.step_up_to(MOST, body).await
    }

    /// The same for one that has little to say. No more than `most` bytes of it are ever kept here, because a
    /// server can print without an end.
    pub(crate) async fn step_up_to(&self, most: usize, body: &str) -> Result<Said, Refusal> {
        let mut session = self.begin_step(body).await?;
        let (out, err) = (Kept::new(most), Kept::errors());
        session.go(None, out.sink(), err.sink());
        if !session.ends().await {
            return Err(self.why(&session.said()));
        }
        Ok(Said {
            out: out.take(),
            err: err.take_text(),
        })
    }

    /// Runs a script as root to its end, with these words. It gives what the script printed, or what it said
    /// went wrong. A broken connection is a refusal.
    pub(crate) async fn root_step(
        &self,
        script: &str,
        words: &[&str],
    ) -> Result<Result<String, String>, Refusal> {
        let said = self.step(&script::as_root(script, words)).await?;
        let out = String::from_utf8_lossy(&said.out).into_owned();
        Ok(match out.strip_suffix(script::DONE) {
            Some(out) => Ok(out.to_owned()),
            None => {
                let last = said.err.lines().rev().map(str::trim);
                let last = last.into_iter().find(|line| !line.is_empty());
                Err(last.unwrap_or("it did not say why").to_owned())
            }
        })
    }
}

impl Session {
    /// Waits until what carries it has ended and both streams have. It says whether the script came to its end and all
    /// that it printed is here. Without that the connection broke.
    pub(crate) async fn ends(&mut self) -> bool {
        let (mut has_code, mut is_whole) = (false, true);
        let (mut has_ended, mut open_streams) = (false, 2);
        while !has_ended || open_streams > 0 {
            tokio::select! {
                Some(event) = self.events.recv(), if open_streams > 0 => match event {
                    Event::Code(_) => has_code = true,
                    Event::Closed(closed) => {
                        open_streams -= 1;
                        is_whole &= closed == Closed::Whole;
                    }
                    _ => {}
                },
                code = self.carrier.ends(), if !has_ended => {
                    is_whole &= !self.carrier.has_lost(code);
                    has_ended = true;
                }
            }
        }
        has_code && is_whole
    }
}
