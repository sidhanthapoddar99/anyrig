//! What a person agreed to for the servers of a fleet, a pool or a model, and the one way in which any of them starts.
//! It is the frame that the next server of a job goes by too.

use std::{collections::BTreeMap, path::Path, pin::pin};

use anyrig_actions::{
    ANY, Engine, Login,
    choose::{self, Chosen, Kind, Pays, Wish},
    frame::{self, Frame, Next, Whose, is_a_no},
    start::{How, Rental, Wanted, look_at},
    strangers::nobody_agreed,
};
use anyrig_base::stop::Asked;
use anyrig_caps::{Book, Sum};
use anyrig_lifecycle::{Request, Size, StartedGroup, Stop};
use anyrig_provider_contract::link::Identity;
use anyrig_store::{Records, Shared};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::Group,
};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};

/// What every one of its servers is started with. A person said yes to it once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agreed {
    pub description: String,
    pub project: Option<String>,
    /// The project file that was in force. It is read again before each start, because it may allow less now.
    pub project_file: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub paid: How,
    /// The image or snapshot that each of them starts from.
    pub from: Option<RecordId>,
    pub traffic_out_gib: Option<u64>,
    pub frame: Frame,
}

/// One start inside of what was agreed to.
pub(crate) struct Order<'o> {
    /// Such as `fleet bench`.
    pub(crate) what: &'o str,
    /// The command that gives it up.
    pub(crate) stop: String,
    pub(crate) name: &'o str,
    /// New for each start, and the only thing that says whose server it is.
    pub(crate) key: String,
    pub(crate) time: SignedDuration,
    pub(crate) max_usd: Option<Usd>,
    pub(crate) size: Option<Size>,
    /// Its place among servers that started before.
    pub(crate) place: Option<Group>,
    pub(crate) shared: Option<Shared>,
    /// Where it starts, when somebody saw that place and its price already.
    pub(crate) there: Option<(Kind, Option<String>)>,
    /// Where the last starts gave none.
    pub(crate) but: &'o [Kind],
}

/// A start that gave no server.
#[derive(Debug)]
pub(crate) struct NotUp {
    pub(crate) why: Refusal,
    /// Where it was tried, when the provider was asked at all.
    pub(crate) there: Option<Box<Kind>>,
}

impl NotUp {
    /// Whether it counts as a failed start: the provider said no, or what it gave could not be used.
    pub(crate) fn is_a_no(&self) -> bool {
        is_a_no(self.why.cause)
    }
}

impl From<Refusal> for NotUp {
    fn from(why: Refusal) -> Self {
        Self { why, there: None }
    }
}

/// The first servers, as a person saw them before they said yes: chosen by the one choice and looked at by the one
/// look that every start takes.
#[derive(Clone, Debug)]
pub struct Looked {
    pub agreed: Agreed,
    pub first: Kind,
    /// Why there, when anyrig chose the place.
    pub reason: Option<String>,
    pub time: SignedDuration,
    pub plan: Rental,
}

impl Looked {
    /// `wish` is what was left open, and nothing when a person named the type and the place. `is_named` says whether
    /// they named the account.
    pub fn of(
        engine: &Engine,
        request: &Request,
        paid: How,
        (wish, is_named): (Option<&Wish>, bool),
        (chosen, plan): (Option<&Chosen>, Rental),
    ) -> Result<Self, Refusal> {
        let seen = plan.first();
        let seen = seen.ok_or_else(|| Refusal::internal("A plan of a start has no server"))?;
        let pays = Pays {
            provider: seen.provider.clone(),
            profile: request.profile.clone(),
        };
        let mut frame = match wish {
            Some(wish) => Frame::of(wish, choose::agreed(engine, engine.providers(), wish)?),
            None => Frame {
                need: None,
                server_type: Some(request.server_type.clone()),
                region: None,
                near: None,
                pays: vec![pays.clone()],
                is_named,
                most_per_hour: None,
            },
        };
        if frame.near.is_none() && frame.region.is_none() && frame.pays.len() == 1 {
            // The region that the account has now, whatever config.toml says later.
            frame.region = Some(request.region.clone());
        }
        // Nothing dearer than what they saw ever starts without another question.
        frame.most_per_hour = Some(seen.price_per_hour);
        let agreed = Agreed {
            description: request.description.clone(),
            project: request.project.clone(),
            project_file: seen.project_file.clone(),
            labels: request.labels.clone(),
            paid,
            from: request.from.clone(),
            traffic_out_gib: request.traffic_out_gib,
            frame,
        };
        let mut looked = Self {
            agreed,
            first: Kind {
                pays,
                region: request.region.clone(),
                server_type: request.server_type.clone(),
                paid,
            },
            reason: chosen.map(|chosen| chosen.reason.clone()),
            time: request.time,
            plan,
        };
        looked.agreed.only_servers_that_stay(engine)?;
        if !looked.agreed.frame.pays.contains(&looked.first.pays) {
            return Err(Refusal::new(
                Cause::Unsupported,
                "The best place now is an account whose servers end when nobody is in contact with them, so nothing \
                 can be kept there",
                "Name an account of another provider with --account",
            ));
        }
        Ok(looked)
    }

    /// Chooses the place and looks at the start there, as a start does. It writes nothing and starts nothing.
    pub(crate) async fn find(
        engine: &Engine,
        wish: Wish,
        mut wanted: Wanted,
    ) -> Result<Self, Refusal> {
        let is_named = wish.account.as_ref().is_some_and(|name| name != ANY);
        let providers = engine.providers();
        let again = engine.under(engine.config.clone())?;
        let chosen = choose::choose_apart(again, providers, wish.clone()).await?;
        chosen.put_into(&mut wanted);
        let (account, request) = wanted.request(&engine.config).map_err(|its| its.refusal)?;
        let login = engine.login(&account);
        let provider = engine.provider(login.provider, login.profile)?;
        let life = engine.life(&*provider);
        let seen = look_at(&life, &request, wanted.size, wanted.how).await?;
        let plan = seen.plan(&account, engine)?.because(Some(&chosen));
        let from = (Some(&wish), is_named);
        Self::of(engine, &request, wanted.how, from, (Some(&chosen), plan))
    }

    /// The most that the first ones can cost until their end. Without that number no limit could hold.
    pub(crate) fn most(&self) -> Result<Usd, Refusal> {
        self.plan.most().ok_or_else(|| {
            Refusal::new(
                Cause::CannotTell,
                "Nobody can tell what these servers would cost, so no limit in dollars could hold for them",
                "Choose another type or another account",
            )
        })
    }
}

impl Agreed {
    /// Refuses logins whose servers end once nobody is in contact with them, and leaves them out where others will do
    /// too. Nothing here could keep such a server.
    pub(crate) fn only_servers_that_stay(&mut self, engine: &Engine) -> Result<(), Refusal> {
        let mut stay = Vec::new();
        for pays in &self.frame.pays {
            let provider = engine.provider(&pays.provider, &pays.profile)?;
            if provider.identity() != Identity::ByProvider {
                stay.push(pays.clone());
            }
        }
        if stay.is_empty() {
            return Err(Refusal::new(
                Cause::Unsupported,
                "Servers of this account end when nobody is in contact with them, so nothing can be kept there",
                "Name an account of another provider with --account",
            ));
        }
        self.frame.pays = stay;
        Ok(())
    }

    /// Starts what the order says, by the one choice and the one start that every way in uses: under the config, the
    /// project file, the prices, the caps and the quotas of now. Told to stop, it ends what it had started.
    pub(crate) async fn start(
        &self,
        engine: &Engine,
        order: Order<'_>,
        asked: &Asked,
    ) -> Result<StartedGroup, NotUp> {
        let whose = Whose {
            what: order.what,
            stop: &order.stop,
        };
        let engine = &frame::under_now(engine, whose, self.project_file.as_deref())?;
        let (there, reason) = match order.there.clone() {
            Some(there) => there,
            None => {
                let next = Next {
                    time: order.time,
                    max_usd: order.max_usd,
                    paid: self.paid,
                    size: order.size,
                    traffic_out_gib: self.traffic_out_gib,
                    sends: &[],
                    from: self.from.as_ref(),
                    but: order.but,
                };
                let (there, reason) = self.frame.place(engine, whose, next).await?;
                (there, Some(reason))
            }
        };
        // What runs at this login has to be known before money is spent there.
        frame::look_there(engine, &there.pays).await?;
        let mut request = frame::request(engine, whose, &there, self.wanted(&order))?;
        request.shared = order.shared;
        request.place = order.place;
        request.most_per_hour = self.frame.most_per_hour;
        let stop = Stop::default();
        let started = {
            let mut start = pin!(frame::start(
                engine,
                &there,
                &request,
                order.size,
                reason.as_deref(),
                &stop
            ));
            tokio::select! {
                started = &mut start => started,
                () = asked.reaches(1) => {
                    stop.ask();
                    start.await
                }
            }
        };
        match started {
            Ok(started) => Ok(started.started),
            Err(why) => Err(NotUp {
                why,
                there: Some(Box::new(there)),
            }),
        }
    }

    /// Refuses a folder that nobody agreed to send to a stranger's machine, for every login where a server may start.
    pub(crate) fn may_send(&self, engine: &Engine, folder: &Path) -> Result<(), Refusal> {
        for pays in &self.frame.pays {
            let login = Login {
                provider: &pays.provider,
                profile: &pays.profile,
            };
            if engine.before_copy(login, folder)?.is_some() {
                return Err(nobody_agreed(
                    "nothing was started",
                    "the same command in a terminal, without --yes and --json",
                ));
            }
        }
        Ok(())
    }

    fn wanted(&self, order: &Order<'_>) -> Wanted {
        Wanted {
            time: Some(order.time),
            traffic_out_gib: self.traffic_out_gib,
            max_usd: order.max_usd,
            key: Some(order.key.clone()),
            name: Some(order.name.to_owned()),
            description: Some(self.description.clone()),
            project: self.project.clone(),
            labels: self.labels.clone().into_iter().collect(),
            from: self.from.clone(),
            ..Wanted::default()
        }
    }
}

/// What the config calls this login now, or the name of the login itself when no account has it any more.
pub(crate) fn account_of(engine: &Engine, pays: &Pays) -> String {
    let its = engine.config.account_of(&pays.provider, &pays.profile);
    its.map_or_else(|| pays.profile.clone(), |(name, _)| name.to_owned())
}

/// What the servers under this limit did cost, and what is set aside for them. The caps add it up, and this only asks
/// them.
pub(crate) fn sum(engine: &Engine, shared: &Shared) -> Result<Sum, Refusal> {
    let mut lost = engine.home.proofs()?;
    let records = engine.store.list(false)?;
    lost.retain(|id| !records.know(id));
    let book = Book::open(&records, &lost, &engine.config, engine.now(), engine.zone())?;
    book.sum_of(shared)
}

/// Ends this server, and gives it back once its provider says that it is gone.
pub(crate) async fn end_one(engine: &Engine, record: &Record) -> Result<(), Refusal> {
    let account = &record.account;
    let provider = engine.provider(&account.provider, &account.profile)?;
    match engine.life(&*provider).end(&record.id).await {
        // A key that is left costs nothing, and the next start deletes it.
        Err(why) if why.cause != Cause::KeyLeft => Err(why),
        _ => Ok(()),
    }
}

/// Refuses while the record of an open server cannot be read, because that server may be one of these. It costs
/// money until it is gone, and nobody would look for it any more.
pub(crate) fn all_read(records: &Records, whose: &str) -> Result<(), Refusal> {
    let mut damaged = records.damaged.iter();
    let Some(one) = damaged.find(|one| one.open && one.may_be_a_server()) else {
        return Ok(());
    };
    Err(Refusal::new(
        Cause::RecordDamaged,
        format!(
            "The record of server {} cannot be read, and it may belong to {whose}",
            one.id
        ),
        format!("End that server first: anyrig down {}", one.id),
    ))
}
