//! Following a command until it has ended, and ending it when somebody asks for that.

use std::{future::pending, pin::Pin};

use anyrig_base::stop::Asked;
use anyrig_types::{id::RecordId, record::EndedBy};

use crate::{
    Access,
    left::Remains,
    samples::{Samples, Sampling},
    script::What,
    session::{Closed, Event, Session},
};

/// What is said of a command before the server has answered.
pub(super) const NOT_SAID: &str = "the server had not said yet that it is gone";

/// How a command went, as far as it can be told from here.
#[derive(Debug, Default)]
pub(super) struct Seen {
    pub(super) code: Option<u8>,
    /// Its limit has ended it.
    pub(super) is_late: bool,
    pub(super) is_whole: bool,
    /// What came of ending it, by somebody here or by its limit. Nothing when it ended by itself.
    pub(super) stopped: Option<Stopped>,
    /// What `ssh` said.
    pub(super) said: String,
    pub(super) samples: Option<Sampling>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stopped {
    /// The server says that nothing of it is left.
    AllGone,
    /// These are left, or nobody knows.
    Left(String),
}

impl Seen {
    /// Whether nothing of it is left. What the server said about the rest counts, and not only that the command
    /// itself has ended.
    pub(super) fn is_gone(&self) -> bool {
        match &self.stopped {
            Some(stopped) => *stopped == Stopped::AllGone,
            None => self.code.is_some(),
        }
    }

    /// Nothing when it ended by itself.
    pub(super) const fn ended_by(&self) -> Option<EndedBy> {
        match (self.is_late, &self.stopped) {
            (true, _) => Some(EndedBy::Limit),
            (false, Some(_)) => Some(EndedBy::Stop),
            (false, None) => None,
        }
    }
}

/// Follows a command until it has ended and everything that it printed is here.
pub(super) async fn watch(
    access: &Access,
    mut session: Session,
    run: &RecordId,
    mut samples: Option<Samples<'_>>,
    asked: &Asked,
) -> Seen {
    let mut seen = Seen {
        is_whole: true,
        ..Seen::default()
    };
    let (process, born) = (session.process, session.born.clone());
    let mut has_no_reader = false;
    let mut stopping: Option<Pin<Box<dyn Future<Output = Stopped> + '_>>> = None;
    let (mut ssh, mut open_streams) = (None, 2);
    let mut asks = 0;
    let mut most: Option<tokio::time::Instant> = None;
    while ssh.is_none() || open_streams > 0 || stopping.is_some() {
        let stop = async {
            match &mut stopping {
                Some(stop) => stop.await,
                None => pending().await,
            }
        };
        let too_long = async {
            match most {
                Some(most) => tokio::time::sleep_until(most).await,
                None => pending().await,
            }
        };
        tokio::select! {
            Some(event) = session.events.recv(), if open_streams > 0 => match event {
                Event::Code(code) => seen.code = Some(code),
                Event::Reading(word) => {
                    if let Some(samples) = &mut samples {
                        samples.take(&word);
                    }
                }
                Event::Late => seen.is_late = true,
                Event::Closed(closed) => {
                    open_streams -= 1;
                    seen.is_whole &= closed == Closed::Whole;
                    has_no_reader |= closed == Closed::NoReader;
                }
                _ => {}
            },
            status = session.child.wait(), if ssh.is_none() => ssh = Some(status.ok()),
            () = asked.reaches(asks + 1) => {
                asks += 1;
                if asks == 1 {
                    let what = What::End(access.limits.stop);
                    stopping = Some(Box::pin(access.stop(process, born.as_deref(), run, what)));
                    seen.stopped = Some(Stopped::Left(NOT_SAID.to_owned()));
                } else {
                    break;
                }
            }
            stopped = stop => {
                stopping = None;
                let is_gone = stopped == Stopped::AllGone;
                seen.stopped = Some(stopped);
                if !is_gone {
                    break;
                }
                // Its last words are on their way.
                most = Some(tokio::time::Instant::now() + access.limits.answer);
            }
            () = too_long => break,
        }
    }
    if has_no_reader && seen.code.is_none() {
        // The mark with the code had nobody to go to either. `ssh` still ends with the same code, and with
        // 255 when the connection broke.
        let code = ssh.flatten().and_then(|status| status.code());
        let code = code.and_then(|code| u8::try_from(code).ok());
        seen.code = code.filter(|code| *code != 255);
    }
    seen.said = session.said();
    seen.samples = samples.map(Samples::end);
    seen
}

impl Access {
    /// Ends a command that this program follows, or waits for its limit to do it. The connection to it stands, so
    /// its number is still its own.
    pub(super) async fn stop(
        &self,
        process: u32,
        born: Option<&str>,
        run: &RecordId,
        what: What,
    ) -> Stopped {
        match self.left_of(process, born, run, what).await {
            Remains::Nothing | Remains::Restarted => Stopped::AllGone,
            Remains::These(left) => {
                Stopped::Left(format!("these of its processes are left: {left}"))
            }
            Remains::NotKnown(why) => Stopped::Left(why),
        }
    }
}
