//! A start that takes a Spot server when there is one, and one on demand otherwise.

use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
};

use crate::{Lifecycle, Request, Size, StartedGroup, Stop, key};

/// One request with both capacities. Each has the room that the account has for it, because a provider counts the two
/// under different quotas.
#[derive(Clone, Debug)]
pub struct Both {
    /// What is tried first.
    pub spot: Request,
    /// What is taken otherwise.
    pub on_demand: Request,
}

impl Both {
    pub fn of(request: &Request) -> Self {
        let with = |capacity| Request {
            capacity,
            room: None,
            ..request.clone()
        };
        Self {
            spot: with(Capacity::Spot),
            on_demand: with(Capacity::OnDemand),
        }
    }
}

/// What came of such a start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedAny {
    pub started: StartedGroup,
    /// Why it is no Spot server. Nobody gets one on demand without being told.
    pub fell_back: Option<Refusal>,
}

impl From<StartedGroup> for StartedAny {
    fn from(started: StartedGroup) -> Self {
        Self {
            started,
            fell_back: None,
        }
    }
}

impl Lifecycle<'_> {
    /// Tries Spot first. It takes one on demand only when the provider said that it has no Spot left, or none
    /// within the account's quota. Then nothing of the first try runs, because its record closed with that answer.
    /// Every other refusal stands, because a server may be running.
    pub async fn start_any(
        &self,
        both: &Both,
        size: Option<Size>,
        stop: &Stop,
    ) -> Result<StartedAny, Refusal> {
        // Asking again with the same key gives the server back that it has, whichever of the two that became.
        let first = self.capacity_of(&both.spot)?;
        let mut fell_back = None;
        if first != Some(Capacity::OnDemand) {
            match self.start_group(&both.spot, size, stop).await {
                Ok(started) => return Ok(started.into()),
                Err(why) if is_none_left(why.cause) && !stop.is_asked() => fell_back = Some(why),
                Err(why) => return Err(why),
            }
        }
        Ok(StartedAny {
            started: self.start_group(&both.on_demand, size, stop).await?,
            fell_back,
        })
    }

    /// How the server is paid for that has the key of this request already.
    pub fn capacity_of(&self, request: &Request) -> Result<Option<Capacity>, Refusal> {
        let Some(key) = &request.key else {
            return Ok(None);
        };
        Ok(key::capacity(&self.store.list(true)?, self.node, key))
    }
}

/// Whether the provider said that it started nothing because it has none for this account. A type that it never
/// lists as Spot in that region is the same to a person who would take either.
pub const fn is_none_left(cause: Cause) -> bool {
    matches!(
        cause,
        Cause::NoCapacity | Cause::QuotaFull | Cause::WrongRegion
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lost answer may hide a server that runs, and a second one would then cost twice.
    #[test]
    fn only_a_clear_no_leads_to_the_dearer_server() {
        for cause in Cause::ALL {
            let falls_back = is_none_left(*cause);
            let is_clear = ["no-capacity", "quota-full", "wrong-region"].contains(&cause.name());
            assert_eq!(falls_back, is_clear, "{}", cause.name());
        }
    }
}
