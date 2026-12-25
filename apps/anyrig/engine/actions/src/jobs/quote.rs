//! What a start, an extension or an end would do, for a screen that asks a person whether they mean it.
//! Nothing here changes anything.

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    server::Capacity,
    words::{clean, price},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::{Fact, Jobs, Shared};
use crate::{
    CapLeft, Engine, end,
    extend::{Extended, later},
    find,
    form::{Field, Form, Wrong, read},
    given, run,
    start::Rented,
};

/// A type of server that an account can have in a region.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Offered {
    pub server_type: String,
    pub capacity: Capacity,
    pub price_per_hour: Usd,
    /// The price in words.
    pub price: String,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct StartQuote {
    pub plan: Rented,
    /// The price, the end and what is left of each cap, in words.
    pub facts: Vec<Fact>,
    /// Everything about it, for the question whether to start it.
    pub all: Vec<Fact>,
    /// What the start has to carry, so that it is refused when it could cost more by then.
    pub most: Usd,
    /// What to know when an open server has the same name.
    pub same_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ExtendQuote {
    pub plan: Extended,
    /// The old end and the new one, what it adds and what is left, in words.
    pub facts: Vec<Fact>,
    /// What the extension has to carry: the new end, and the most the server can cost until then.
    #[schemars(with = "String")]
    pub end: Timestamp,
    pub most: Usd,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct EndQuote {
    pub servers: Vec<EndRow>,
    /// A sentence that asks for the word.
    pub asks: String,
    /// What has to be typed before anything ends.
    pub word: String,
}

/// One server that would end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct EndRow {
    pub id: RecordId,
    pub name: String,
    pub server_type: String,
    pub provider: String,
    pub time_left: String,
}

impl Shared {
    pub(super) fn called(&self, id: &RecordId) -> Result<String, Refusal> {
        let engine = Engine::to_look(self.providers, self.home.clone())?;
        let name = find::one(&engine, id.as_str())?.name;
        Ok(name.map_or_else(|| id.to_string(), |name| clean(&name)))
    }
}

impl Jobs {
    /// What the start of this form would do. A refusal says which field is the reason.
    pub fn quote_start(&self, form: &Form) -> Result<StartQuote, Wrong> {
        let config = self.0.config()?;
        let (account, request) = form.wanted(&config)?.request(&config)?;
        let login = &config.accounts[&account];
        let provider = (self.0.providers.open)(&login.provider, &login.profile, self.0.home.root());
        let provider = provider.map_err(Wrong::told)?;
        let engine = Engine::open(self.0.providers, self.0.home.clone(), config)?;
        run(async {
            let life = engine.life(&*provider);
            let quote = match life.quote(&request).await {
                Ok(quote) => quote,
                Err(why) if why.cause == Cause::CapReached && request.max_usd.is_some() => {
                    // Without the person's own limit the same refusal comes again when a cap is the reason.
                    let mut unlimited = request.clone();
                    unlimited.max_usd = None;
                    let is_a_cap = life.quote(&unlimited).await.err().as_ref() == Some(&why);
                    let mut wrong = Wrong::told(why);
                    if !is_a_cap {
                        wrong.field = Some(Field::MaxUsd);
                    }
                    return Err(wrong);
                }
                Err(why) => return Err(Wrong::told(why)),
            };
            let most = quote
                .most
                .ok_or_else(|| Refusal::internal("Nobody can tell what this start costs"))?;
            let plan = Rented::planned(quote, account, &engine)?;
            Ok(StartQuote {
                facts: Fact::all(plan.numbers(CapLeft::short)),
                all: Fact::all(plan.all(CapLeft::short)),
                same_name: plan.same_name(),
                most,
                plan,
            })
        })
    }

    /// The types that this form's account can have in its region, cheapest first.
    pub fn offers(&self, form: &Form) -> Result<Vec<Offered>, Wrong> {
        let config = self.0.config()?;
        let named = Form {
            // The type is what this helps to find, so an empty one is no mistake here.
            server_type: "any".to_owned(),
            account: form.account.clone(),
            region: form.region.clone(),
            ..Form::default()
        };
        let (account, request) = named.wanted(&config)?.request(&config)?;
        let login = &config.accounts[&account];
        let provider = (self.0.providers.open)(&login.provider, &login.profile, self.0.home.root());
        let provider = provider.map_err(Wrong::told)?;
        let offers = run(async {
            let offers = provider.offers(&request.region).await;
            offers.map_err(|failure| Wrong::told(failure.into()))
        })?;
        let mut offers: Vec<_> = offers
            .into_iter()
            .map(|offer| Offered {
                price: price(offer.price_per_hour),
                server_type: offer.server_type,
                capacity: offer.capacity,
                price_per_hour: offer.price_per_hour,
            })
            .collect();
        offers.sort_by(|a, b| {
            let by_price = a.price_per_hour.cmp(&b.price_per_hour);
            by_price.then_with(|| a.server_type.cmp(&b.server_type))
        });
        Ok(offers)
    }

    /// What this much more time would do. `time` is as somebody typed it, such as `1h`.
    pub fn quote_extension(&self, id: &RecordId, time: &str) -> Result<ExtendQuote, Wrong> {
        let time = read(Field::Time, time, given::time)?.ok_or_else(|| {
            Wrong::at(
                Field::Time,
                "No time was given",
                "Say how much longer, such as 2h, 90m or 1h30m",
            )
        })?;
        let engine = Engine::open(self.0.providers, self.0.home.clone(), self.0.config()?)?;
        let server = find::one(&engine, id.as_str())?;
        let end = later(&engine, &server, time).map_err(Wrong::told)?;
        let provider = engine.provider(&server.provider, &server.profile)?;
        let longer = engine.life(&*provider).quote_extension(id, end);
        let longer = longer.map_err(Wrong::told)?;
        let most = longer.most;
        let plan = Extended::planned(longer, &engine)?;
        Ok(ExtendQuote {
            facts: Fact::all(plan.numbers(CapLeft::short)),
            plan,
            end,
            most,
        })
    }

    /// Which servers would end, and what has to be typed first.
    pub fn quote_end(&self, ids: &[RecordId]) -> Result<EndQuote, Refusal> {
        let (engine, _) = end::open(self.0.providers, self.0.home.clone(), ids)?;
        let picked = end::Picked::of(&engine, ids)?;
        if picked.servers.iter().all(|server| !server.open) {
            return Err(Refusal::new(
                Cause::NotFound,
                "It is gone already, so there is nothing to end",
                "See when it ended in the list of past servers",
            ));
        }
        let open = picked.servers.iter().filter(|server| server.open);
        let rows = open.zip(end::rows(&picked.servers, &engine));
        let rows = rows.map(
            |(server, [name, server_type, provider, time_left, _])| EndRow {
                id: server.id.clone(),
                name: clean(&name),
                server_type,
                provider,
                time_left,
            },
        );
        Ok(EndQuote {
            servers: rows.collect(),
            asks: picked.asks,
            word: picked.word,
        })
    }
}
