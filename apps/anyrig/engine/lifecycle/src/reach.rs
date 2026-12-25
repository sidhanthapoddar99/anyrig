//! Waiting until a server that has just been made can be worked on.

use std::time::Instant;

use anyrig_provider_contract::Boot;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    words::span,
};
use jiff::SignedDuration;

use crate::{
    Lifecycle,
    linked::mark,
    stop::{Halt, nothing_started},
};

/// How much longer than a machine a container may take, as a part of the limit: it has to fetch its image and
/// often ssh itself first. All of it stays below the time after which nobody counts as at work on a server.
const MORE_FOR_CONTAINER: i32 = 2;

/// How far a start is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The provider has made the server. Now it has to boot and to answer.
    Made,
    /// It can be worked on. Now it has to prove its end.
    Answered,
}

impl Lifecycle<'_> {
    /// Asks the provider again where ssh answers on a server that runs, and writes it down. Only where that can
    /// change, and only while no connection is open, because each question takes a moment. An address that is
    /// wrong leads to no other server, because the host key has to be the right one.
    pub async fn find_again(&self, id: &RecordId, provider_id: &str) -> Result<(), Refusal> {
        let access = self.access(id);
        if !self.provider.address_moves() || access.is_connected().await {
            return Ok(());
        }
        match self.provider.address(provider_id).await? {
            Some(address) => access.point_at(&address),
            None => Ok(()),
        }
    }

    /// Returns once a login over ssh has worked, the server has shown the host key that it was given, and it has
    /// made itself another one. The one it was given is deleted here, and known nowhere from then on, because
    /// it may be read from the data of the start later.
    ///
    /// A server that shows another one is refused at once, and so is one of which the provider says that it
    /// will never run. Everything else may be a server that still boots, so it is tried again until the limit.
    ///
    /// Where the provider has no ssh, the first contact over its own connection takes the place of all this. A
    /// machine that has the mark of another record already is refused at once too.
    pub(crate) async fn reach(
        &self,
        record: &Record,
        provider_id: &str,
        stop: &Halt<'_>,
    ) -> Result<(), Refusal> {
        let access = self.access(&record.id);
        let mark = if self.is_linked() {
            Some(mark(record)?)
        } else {
            None
        };
        let (from, began) = (self.clock.now(), Instant::now());
        let limit = match self.provider.boots_with() {
            Boot::CloudConfig => self.limits.boot,
            Boot::Shell => self.limits.boot + self.limits.boot / MORE_FOR_CONTAINER,
        };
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
                Err(why)
                    if [Cause::HostKey, Cause::NotOurs, Cause::NoCapacity].contains(&why.cause) =>
                {
                    return Err(why);
                }
                Err(why) => why,
            };
            // A test's clock stands still while the computer works, and the computer's own may be set.
            let real = SignedDuration::try_from(began.elapsed()).unwrap_or(SignedDuration::MAX);
            let waited = self.clock.now().duration_since(from).max(real);
            if waited >= limit {
                return Err(Refusal::new(
                    Cause::NoConnection,
                    format!(
                        "{} on the new server within {}: {}",
                        if mark.is_some() {
                            "Nothing ran"
                        } else {
                            "ssh did not work"
                        },
                        span(limit),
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
