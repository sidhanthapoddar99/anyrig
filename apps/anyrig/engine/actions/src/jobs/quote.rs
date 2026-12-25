//! What a start, an extension or an end would do, for a screen that asks a person whether they mean it.
//! Nothing here changes anything.

use anyrig_config::Project;
use anyrig_lifecycle::Size;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    words::clean,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::{Fact, Jobs, Search, Shared};
use crate::{
    CapLeft, Engine, beforehand, end,
    extend::{Extended, later},
    find,
    form::{Field, Form, Wrong, read},
    given,
    kept::find::of_project,
    run,
    share::Heard,
    start::Rental,
    types::{self, Offered, sort},
};

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct StartQuote {
    pub plan: Rental,
    /// The price, the end and what is left of each cap, in words.
    pub facts: Vec<Fact>,
    /// The question whether to start it.
    pub asks: String,
    /// Everything about it, for that question.
    pub all: Vec<Fact>,
    /// What the start has to carry, so that it is refused when it could cost more by then.
    pub most: Usd,
    /// The project file that is in force. The start has to carry this too.
    pub project: Option<Project>,
    /// What to know besides: another open server has the same name, or there is no room for all.
    pub note: Option<String>,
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

/// A limit that several servers pass is no matter of their time alone: fewer of them may have room.
fn told(why: Refusal, size: Option<Size>) -> Wrong {
    let is_too_many = match why.cause {
        Cause::CapReached => size.is_some(),
        // One alone finds no place either, and then the number is right.
        Cause::QuotaFull => size.is_some_and(|size| size.count > 1),
        _ => false,
    };
    let mut wrong = Wrong::told(why);
    if is_too_many {
        wrong.field = Some(Field::Count);
    }
    wrong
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
        let wanted = form.wanted(&config)?;
        let ((account, mut request), size) = (wanted.request(&config)?, wanted.size);
        let login = &config.accounts[&account];
        let provider = self.0.providers.of(login, &self.0.home);
        let provider = provider.map_err(Wrong::told)?;
        let engine = Engine::open(self.0.providers, self.0.home.clone(), config)?;
        request.from = of_project(&engine)?.map(|image| image.id);
        run(async {
            let life = engine.life(&*provider);
            let (quote, said) = match beforehand::quote(&life, &mut request, size).await {
                Ok(both) => both,
                Err(why) if why.cause == Cause::CapReached && request.max_usd.is_some() => {
                    // Without the person's own limit the same refusal comes again when a cap is the reason.
                    let mut unlimited = request.clone();
                    unlimited.max_usd = None;
                    let is_a_cap =
                        life.quote_group(&unlimited, size).await.err().as_ref() == Some(&why);
                    let mut wrong = told(why, size);
                    if !is_a_cap {
                        wrong.field = Some(Field::MaxUsd);
                    }
                    return Err(wrong);
                }
                Err(why) => return Err(told(why, size)),
            };
            let most = quote
                .most
                .ok_or_else(|| Refusal::internal("Nobody can tell what this start costs"))?;
            let plan = Rental::planned(quote, said, size, &account, &engine)?;
            Ok(StartQuote {
                facts: Fact::all(plan.numbers(CapLeft::short)),
                asks: plan.asks(),
                all: Fact::all(plan.all(CapLeft::short)),
                note: plan.note(),
                project: engine.config.project.clone(),
                most,
                plan,
            })
        })
    }

    /// The types that a start from here could have with this account and region, cheapest first. What nobody knows
    /// of a type never fits a need.
    pub fn offers(&self, search: &Search) -> Result<Vec<Offered>, Wrong> {
        let need = search.filter()?.need;
        let config = self.0.config()?;
        let named = Form {
            // The type is what this helps to find, so an empty one is no mistake here.
            server_type: "any".to_owned(),
            account: search.account.clone(),
            region: search.region.clone(),
            ..Form::default()
        };
        let (account, request) = named.wanted(&config)?.request(&config)?;
        let login = &config.accounts[&account];
        let (providers, whose) = (self.0.providers, (&self.0.home, &config));
        let heard = types::offers(providers, whose, login, &request.region, types::LIMIT);
        let Heard { answer, old } = heard.map_err(Wrong::told)?;
        if let Some(why) = old {
            // There is no place here to say how old it is, and a price stands beside each type.
            let fix = "Wait a minute, then look again, or type the type yourself";
            return Err(Wrong::told(Refusal::new(Cause::RateLimited, why, fix)));
        }
        let its = answer.into_iter();
        let its = its.map(|offer| Offered::of(&account, &login.provider, offer));
        let fits = |one: &Offered| {
            let need = need.as_ref();
            need.is_none_or(|need| need.fits(&one.specs, one.price_per_hour))
        };
        let mut offers: Vec<_> = its.filter(fits).collect();
        sort(&mut offers);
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
