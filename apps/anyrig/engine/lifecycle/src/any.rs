//! A start that takes a Spot server when there is one, and one on demand otherwise.

use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
};

use crate::{Lifecycle, Quote, Request, Started, Stop, key};

/// What a start with either capacity would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Any {
    /// What is tried first. Nothing where the provider lists none, with the reason beside it.
    pub spot: Result<Quote, Refusal>,
    /// What is taken otherwise.
    pub on_demand: Quote,
}

/// A server from such a start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedAny {
    pub started: Started,
    /// Why it is not a Spot server. Nobody gets one on demand without being told.
    pub fell_back: Option<FellBack>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FellBack(pub Refusal);

impl From<Started> for StartedAny {
    fn from(started: Started) -> Self {
        Self {
            started,
            fell_back: None,
        }
    }
}

impl Lifecycle<'_> {
    /// Says what both would cost. Money has to be there for the dearer one, because that is what may start.
    pub async fn quote_any(&self, request: &Request) -> Result<Any, Refusal> {
        if let Some(first) = self.first_with(request)? {
            // The server that has the key is the whole answer, whichever of the two it became.
            let quote = self.quote(&with(request, first)).await?;
            return Ok(Any {
                spot: Ok(quote.clone()),
                on_demand: quote,
            });
        }
        let on_demand = self.quote(&with(request, Capacity::OnDemand)).await?;
        let spot = match self.quote(&with(request, Capacity::Spot)).await {
            Err(why) if why.cause != Cause::WrongRegion => return Err(why),
            spot => spot,
        };
        Ok(Any { spot, on_demand })
    }

    /// Tries Spot first. It takes one on demand only when the provider said that it has no Spot left, or none
    /// within the account's quota. Then nothing of the first try runs, because its record closed with that answer.
    /// Every other refusal stands, because a server may be running.
    pub async fn start_any(&self, request: &Request, stop: &Stop) -> Result<StartedAny, Refusal> {
        // Asking again with the same key gives the server back that it has, whichever of the two that became.
        let first = self.first_with(request)?;
        let request = with(request, first.unwrap_or(Capacity::Spot));
        let why = match request.capacity {
            Capacity::OnDemand => None,
            Capacity::Spot => match self.start_until(&request, stop).await {
                Ok(started) => {
                    return Ok(StartedAny {
                        started,
                        fell_back: None,
                    });
                }
                Err(why) if is_none_left(why.cause) && !stop.is_asked() => Some(FellBack(why)),
                Err(why) => return Err(why),
            },
        };
        let request = with(&request, Capacity::OnDemand);
        Ok(StartedAny {
            started: self.start_until(&request, stop).await?,
            fell_back: why,
        })
    }

    /// How the server is paid for that has the key of this request already.
    fn first_with(&self, request: &Request) -> Result<Option<Capacity>, Refusal> {
        let Some(key) = &request.key else {
            return Ok(None);
        };
        Ok(key::capacity(&self.store.list(true)?, self.node, key))
    }
}

fn with(request: &Request, capacity: Capacity) -> Request {
    Request {
        capacity,
        ..request.clone()
    }
}

/// Whether the provider said that it started nothing because it has none for this account. A type that it never
/// lists as Spot in that region is the same to a person who would take either.
const fn is_none_left(cause: Cause) -> bool {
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
