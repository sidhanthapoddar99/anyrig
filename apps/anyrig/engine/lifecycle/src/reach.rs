//! Waiting until a server that has just been made can be worked on.

use std::time::Instant;

use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    words::span,
};
use jiff::SignedDuration;

use crate::{Lifecycle, Stop, linked::mark, stop::nothing_started};

/// How far a start is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The provider has made the server. Now it has to boot and to answer.
    Made,
    /// It can be worked on. Now it has to prove its end.
    Answered,
}

impl Lifecycle<'_> {
    /// Returns once a login over ssh has worked, the server has shown the host key that it was given, and it has
    /// made itself another one. The one it was given is deleted here, and known nowhere from then on, because
    /// it may be read from the data of the start later.
    ///
    /// A server that shows another one is refused at once. Everything else may be a server that still boots,
    /// so it is tried again until the limit.
    ///
    /// Where the provider has no ssh, the first contact over its own connection takes the place of all this. A
    /// machine that has the mark of another record already is refused at once too.
    pub(crate) async fn reach(
        &self,
        record: &Record,
        provider_id: &str,
        stop: &Stop,
    ) -> Result<(), Refusal> {
        let access = self.access(&record.id);
        let mark = if self.is_linked() {
            Some(mark(record)?)
        } else {
            None
        };
        let (from, began) = (self.clock.now(), Instant::now());
        loop {
            let tried = async {
                if let Some(mark) = &mark {
                    return self.first_contact(mark, provider_id).await;
                }
                match self.provider.address(provider_id).await? {
                    None => Err(Refusal::new(
                        Cause::NoConnection,
                        "The provider gives no address for it yet",
                        "Try again",
                    )),
                    Some(address) => {
                        access.point_at(&address)?;
                        access.answers().await
                    }
                }
            };
            let tried = tokio::select! {
                tried = tried => tried,
                () = stop.comes() => return Err(nothing_started()),
            };
            let why = match tried {
                Ok(()) if mark.is_some() => return Ok(()),
                Ok(()) => {
                    access.drop_host_key()?;
                    return access.renew_host_key().await;
                }
                Err(why) if matches!(why.cause, Cause::HostKey | Cause::NotOurs) => {
                    return Err(why);
                }
                Err(why) => why,
            };
            // A test's clock stands still while the computer works, and the computer's own may be set.
            let real = SignedDuration::try_from(began.elapsed()).unwrap_or(SignedDuration::MAX);
            let waited = self.clock.now().duration_since(from).max(real);
            if waited >= self.limits.boot {
                return Err(Refusal::new(
                    Cause::NoConnection,
                    format!(
                        "{} on the new server within {}: {}",
                        if mark.is_some() {
                            "Nothing ran"
                        } else {
                            "ssh did not work"
                        },
                        span(self.limits.boot),
                        why.message
                    ),
                    "Try again. If it stays, try another type or region",
                ));
            }
            tokio::select! {
                () = self.clock.sleep(self.limits.pause) => {}
                () = stop.comes() => return Err(nothing_started()),
            }
        }
    }
}
