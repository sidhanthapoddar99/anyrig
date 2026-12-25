//! How the servers of a start are paid for, and what somebody saw of it before they agreed. With `any` that is a Spot
//! server while there is one, and one on demand otherwise.

use anyrig_catalog::choosing::Allowed;
use anyrig_lifecycle::{
    Both, GroupQuote, Lifecycle, Request, Size, StartedAny, Stop, is_none_left,
};
use anyrig_types::{
    cause::Refusal,
    money::Usd,
    server::{Capacity, Sends, Server},
    words::{clean, price},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Rental, agreed};
use crate::{
    Engine,
    beforehand::{self, Beforehand},
};

/// Which servers will do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum How {
    #[default]
    OnDemand,
    Spot,
    /// Spot while there is one, and on demand otherwise.
    Any,
}

impl How {
    /// What a start counts with. With either it is the dearer one, because that is the most that can start.
    pub const fn capacity(self) -> Capacity {
        match self {
            Self::OnDemand | Self::Any => Capacity::OnDemand,
            Self::Spot => Capacity::Spot,
        }
    }

    pub const fn of(capacity: Capacity) -> Self {
        match capacity {
            Capacity::OnDemand => Self::OnDemand,
            Capacity::Spot => Self::Spot,
        }
    }

    /// What a choice may take.
    pub const fn allowed(self) -> Allowed {
        match self {
            Self::Any => Allowed::Any,
            one => Allowed::Only(one.capacity()),
        }
    }
}

/// What became of the wish for a spot server where one on demand would do too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SpotFirst {
    /// What an hour of one costs right now.
    pub now_per_hour: Option<Usd>,
    /// Why there is none.
    pub why_not: Option<Refusal>,
}

impl SpotFirst {
    /// What a person reads before they agree.
    pub(super) fn says(&self) -> String {
        match (&self.why_not, self.now_per_hour) {
            (Some(why), _) => format!("no: {}", clean(why.message.trim_end_matches('.'))),
            (None, Some(now)) => format!(
                "yes, for {} now. The provider may take that one back at any time. What follows is for one on demand",
                price(now)
            ),
            (None, None) => "yes. What follows is for one on demand".to_owned(),
        }
    }
}

/// A start as it was looked at, and what it goes by once somebody agreed to it.
#[derive(Clone, Debug)]
pub struct Seen {
    /// It counts with the price on demand when either will do.
    pub quote: GroupQuote,
    said: Beforehand,
    /// What was asked for, with the room that the account has for it.
    request: Request,
    size: Option<Size>,
    /// The spot server that is tried first, or why it is not one. Nothing when only one of the two will do.
    spot: Option<Result<Box<Tried>, Refusal>>,
}

#[derive(Clone, Debug)]
struct Tried {
    request: Request,
    now_per_hour: Option<Usd>,
}

/// Looks at a start: its price, the caps and the quotas of the account. It starts nothing.
pub async fn look_at(
    life: &Lifecycle<'_>,
    request: &Request,
    size: Option<Size>,
    how: How,
) -> Result<Seen, Refusal> {
    // Asking again with a key gives back what it has, whichever of the two that became.
    let has = life.capacity_of(request)?;
    let with = |capacity| Request {
        capacity,
        ..request.clone()
    };
    if how != How::Any || has.is_some() {
        let one = with(has.filter(|_| how == How::Any).unwrap_or(how.capacity()));
        return alone(life, one, size).await;
    }
    let spot = alone(life, with(Capacity::Spot), size).await;
    match (alone(life, with(Capacity::OnDemand), size).await, spot) {
        (Ok(on_demand), spot) => Ok(Seen {
            spot: Some(spot.map(|its| {
                let first = its.quote.servers.first();
                let first = first.and_then(|record| record.server());
                Box::new(Tried {
                    now_per_hour: first.map(Server::hour_so_far),
                    request: its.request,
                })
            })),
            ..on_demand
        }),
        // There is room for a spot server only.
        (Err(why), Ok(spot)) if is_none_left(why.cause) => Ok(spot),
        (Err(why), _) => Err(why),
    }
}

async fn alone(
    life: &Lifecycle<'_>,
    mut request: Request,
    size: Option<Size>,
) -> Result<Seen, Refusal> {
    let (quote, said) = beforehand::quote(life, &mut request, size).await?;
    Ok(Seen {
        quote,
        said,
        request,
        size,
        spot: None,
    })
}

impl Seen {
    /// What the start would do, for a person who has to agree to it.
    pub fn plan(&self, account: &str, engine: &Engine) -> Result<Rental, Refusal> {
        let (quote, said) = (self.quote.clone(), self.said.clone());
        let mut plan = Rental::planned(quote, said, self.size, account, engine)?;
        if let Rental::One(one) = &mut plan {
            one.saves_unpriced = self.has_unpriced_saves();
        }
        Ok(plan.tries_spot(self.spot.as_ref().map(|spot| match spot {
            Ok(tried) => SpotFirst {
                now_per_hour: tried.now_per_hour,
                why_not: None,
            },
            Err(why) => SpotFirst {
                now_per_hour: None,
                why_not: Some(why.clone()),
            },
        })))
    }

    /// Whether the saves of its job leave at a price that nobody knows.
    fn has_unpriced_saves(&self) -> bool {
        let first = self.quote.servers.first();
        let its = first.and_then(|record| Some((record, record.server()?)));
        let sends = self.request.sends.as_ref();
        sends.zip(its).is_some_and(|(sends, (record, server))| {
            let from = (record.account.provider.as_str(), server.region.as_str());
            Sends::cost(&sends.to, from, server.beside.traffic_each).is_none()
        })
    }

    /// The start that a person agreed to when they saw this. Neither of the two may cost more than they saw.
    pub async fn start(&self, life: &Lifecycle<'_>, stop: &Stop) -> Result<StartedAny, Refusal> {
        if let Some(Ok(_)) = &self.spot {
            let limits = [self.quote.most, self.request.max_usd];
            return self
                .go(life, limits.into_iter().flatten().min(), stop)
                .await;
        }
        let its = agreed(life, self.request.clone(), self.size, &self.quote, stop).await?;
        Ok(self.told(its.into()))
    }

    async fn go(
        &self,
        life: &Lifecycle<'_>,
        max_usd: Option<Usd>,
        stop: &Stop,
    ) -> Result<StartedAny, Refusal> {
        let held = |request: &Request| Request {
            max_usd,
            ..request.clone()
        };
        let Some(Ok(spot)) = &self.spot else {
            let its = life
                .start_group(&held(&self.request), self.size, stop)
                .await?;
            return Ok(self.told(its.into()));
        };
        let both = Both {
            spot: held(&spot.request),
            on_demand: held(&self.request),
        };
        life.start_any(&both, self.size, stop).await
    }

    /// Nobody gets a server on demand in place of a spot one without being told.
    fn told(&self, started: StartedAny) -> StartedAny {
        StartedAny {
            fell_back: self
                .spot
                .as_ref()
                .and_then(|spot| spot.as_ref().err().cloned()),
            ..started
        }
    }
}

/// A start that nobody looked at first, as a program or a job asks for one. What has no room under a quota is refused
/// before the provider is asked for a server.
pub async fn unseen(
    life: &Lifecycle<'_>,
    request: &Request,
    size: Option<Size>,
    how: How,
    stop: &Stop,
) -> Result<StartedAny, Refusal> {
    let seen = look_at(life, request, size, how).await?;
    seen.go(life, request.max_usd, stop).await
}
