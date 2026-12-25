//! Closing a deployment, and being certain that it is closed.

use anyrig_provider_contract::{Failure, FailureKind, WhyGone};
use serde::Deserialize;

use crate::{
    console::{call::Caller, paths, refused::unreadable},
    seen::ids::{Dseq, Id},
};

/// How often a close is asked for while the Console is busy.
const TRIES: u32 = 4;

#[derive(Deserialize)]
struct Closed {
    success: bool,
}

impl Caller {
    /// Asks for the close, again while the Console did not take the question. It names one deployment, so
    /// closing it twice does the same as once.
    pub(crate) async fn close(&self, dseq: &Dseq) -> Result<(), Failure> {
        for _ in 1..TRIES {
            match self.close_once(dseq).await {
                Err(why) if is_busy(&why) => self.rest(5).await,
                other => return other,
            }
        }
        self.close_once(dseq).await
    }

    /// What was not used of the deposit goes back to the credits.
    async fn close_once(&self, dseq: &Dseq) -> Result<(), Failure> {
        // Without `async`, because that answers before anything is closed.
        let said: Closed = self
            .change("DELETE", &paths::deployment(dseq), None)
            .await?;
        if said.success {
            Ok(())
        } else {
            Err(unreadable("a close", "it does not say that it is done"))
        }
    }

    /// Closes exactly this deployment of exactly this owner.
    pub(crate) async fn end(&self, id: &Id, parts: &[String]) -> Result<(), Failure> {
        if !parts.is_empty() {
            return Err(Failure::new(
                FailureKind::Unsupported,
                format!("A server on Akash has no parts, so {parts:?} are none of anyrig's"),
            ));
        }
        // It looks at the owner first, and closes nothing that belongs to somebody else.
        if self.known(id).await?.is_over() {
            return Ok(());
        }
        let Err(why) = self.close(&id.dseq).await else {
            return Ok(());
        };
        // It may have closed by itself a moment before, and then the Console refuses.
        match self.known(id).await {
            Ok(now) if now.is_over() => Ok(()),
            _ => Err(why),
        }
    }

    /// Only the network's own word counts, and never the Console's note beside it.
    pub(crate) async fn is_gone(&self, id: &Id, parts: &[String]) -> Result<bool, Failure> {
        Ok(self.known(id).await?.is_over() && parts.is_empty())
    }

    pub(crate) async fn why_gone(&self, id: &Id) -> Result<WhyGone, Failure> {
        let one = self.known(id).await?;
        let limit = self.limit(&id.dseq).await?;
        let lease = one.leases.iter().find_map(|lease| lease.reason.clone());
        Ok(why(limit.console_close_reason, lease))
    }
}

fn is_busy(why: &Failure) -> bool {
    matches!(
        why.kind,
        FailureKind::RateLimited | FailureKind::Unreachable
    )
}

/// The Console's own word comes first, because it closes a lease in the owner's name. The network's word for a
/// lease says which side closed it.
fn why(console: Option<String>, lease: Option<String>) -> WhyGone {
    if let Some(console) = console {
        return match console.as_str() {
            "runtime_limit_reached" => WhyGone::Ended,
            _ => WhyGone::CannotTell(Some(console)),
        };
    }
    match lease.as_deref() {
        Some("lease_closed_reason_owner") => WhyGone::Ended,
        Some("lease_closed_reason_unstable" | "lease_closed_reason_decommission") => {
            WhyGone::TakenBack
        }
        _ => WhyGone::CannotTell(lease),
    }
}
