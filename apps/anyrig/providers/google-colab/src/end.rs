//! Ending a session, and being certain that it is gone.

use std::{
    collections::HashSet,
    sync::{Mutex, PoisonError},
};

use anyrig_provider_contract::{Failure, FailureKind, Inside};
use jiff::{SignedDuration, Timestamp};

use crate::{
    Colab,
    google::call::{Again, Call, Caller},
    google::refused::{Refused, What},
    google::runtime::Runtime,
    look::known,
};

/// How a session ends itself. Google's own function asks the machine around the session for that and needs no
/// login. After that it tells the notebook's page, which fails where nobody has one open, so an error of the
/// second text says nothing.
pub(crate) const INSIDE: Inside = Inside {
    test: "test -n \"$TBE_RUNTIME_ADDR\" && python3 -c 'from google.colab import runtime; runtime.unassign'",
    end: "python3 -c 'from google.colab import runtime; runtime.unassign()'",
};

/// The pauses in seconds before the end is asked for again when no answer came.
const PAUSES: [i64; 3] = [2, 5, 10];
/// The same after Google said that there were too many requests. A session uses units until it ends, so anyrig does
/// not give up at once, and it asks seldom, because asking on and on can get an account blocked.
const SLOW: [i64; 2] = [30, 60];
/// How often the end of a session that just started is asked for, each time with the pauses above.
const ASKS: u32 = 3;
/// How often a session that was just ended is looked for, and the time between.
const LOOKS: u32 = 12;
const BETWEEN: SignedDuration = SignedDuration::from_secs(10);

/// What Google has said about sessions while this program runs.
#[derive(Default)]
pub(crate) struct Said {
    /// It has shown these, so its "there is none" is about their end and no longer about their start.
    shown: Mutex<HashSet<String>>,
    /// It has agreed to end these after it had shown them.
    ended: Mutex<HashSet<String>>,
}

fn is_in(all: &Mutex<HashSet<String>>, id: &str) -> bool {
    all.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(id)
}

fn add(all: &Mutex<HashSet<String>>, id: &str) {
    all.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id.to_owned());
}

impl Caller {
    pub(crate) fn has_shown(&self, runtime: &Runtime) {
        add(&self.said.shown, &runtime.id);
    }

    /// Asks Google to end the session. One that Google does not know counts as ended here, and asking twice does the
    /// same as asking once.
    ///
    /// Google can be told to say yes to the end of a session that it does not know. That is left out, because the
    /// request should say what is so.
    async fn delete(&self, id: &str) -> Result<(), Refused> {
        known(id)?;
        let path = format!("/v1beta/runtimes/{id}");
        let call = Call {
            name: "runtimes.delete",
            method: "DELETE",
            path: &path,
            body: None,
            again: Again::Never,
            is_start: false,
        };
        let mut tries = 0;
        loop {
            let refused = match self.colab(&call).await {
                Ok(_) => return Ok(()),
                Err(refused) if refused.what == What::Missing => return Ok(()),
                Err(refused) => refused,
            };
            let pause = match refused.failure.kind {
                FailureKind::NoAnswer | FailureKind::Unreachable => PAUSES.get(tries),
                FailureKind::RateLimited => SLOW.get(tries),
                // Google has said no. It says the same the next time, and after a sign of a block each further
                // request makes that worse.
                _ => None,
            };
            let Some(pause) = pause else {
                return Err(refused);
            };
            self.clock.sleep(SignedDuration::from_secs(*pause)).await;
            tries += 1;
        }
    }
}

impl Colab {
    pub(crate) async fn end_session(&self, id: &str) -> Result<(), Failure> {
        known(id)?;
        if !is_in(&self.caller.said.shown, id) {
            // Only of a session that Google has shown does "there is none" prove the end. Whatever comes of this
            // question, the end is asked for, because a session that runs uses units.
            let _ = self.caller.runtime(id).await;
        }
        self.caller.delete(id).await?;
        if is_in(&self.caller.said.shown, id) {
            add(&self.caller.said.ended, id);
        }
        Ok(())
    }

    /// Ends a session that just started, and waits until Google shows it nowhere. False says that nobody knows. The
    /// end is asked for again only while Google gives no clear answer or has not shown the session yet, and not for
    /// long.
    pub(crate) async fn end_and_see(&self, id: &str) -> bool {
        let mut asked = 0;
        for _ in 0..LOOKS {
            let is_ended = is_in(&self.caller.said.ended, id);
            if !is_ended && asked < ASKS {
                asked += 1;
                if let Err(failure) = self.end_session(id).await
                    && !matches!(
                        failure.kind,
                        FailureKind::NoAnswer | FailureKind::Unreachable
                    )
                {
                    return false;
                }
            }
            if is_in(&self.caller.said.ended, id) {
                match self.caller.anywhere(id).await {
                    Ok(None) => return true,
                    Err(refused) if refused.what == What::Block => return false,
                    _ => {}
                }
            }
            self.caller.clock.sleep(BETWEEN).await;
        }
        false
    }

    /// Only Google's own word counts, in both of its forms. Soon after a start it says nothing, unless Google had
    /// the session and agreed to end it.
    pub(crate) async fn is_over(&self, id: &str, since: Timestamp) -> Result<bool, Failure> {
        known(id)?;
        let has_note = self.caller.notes.start(id)?.is_some();
        let may_come = if is_in(&self.caller.said.ended, id) {
            false
        } else if has_note {
            self.may_come(id, since).await?
        } else {
            // Its start was finished, so its request is over.
            self.is_recent(since)
        };
        if may_come || self.caller.anywhere(id).await?.is_some() {
            return Ok(false);
        }
        if has_note {
            self.caller.notes.forget_start(id)?;
        }
        Ok(true)
    }
}
