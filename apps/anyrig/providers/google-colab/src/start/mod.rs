//! Starting a session: everything is looked up first, then one single request asks for it, and only the machine
//! that was asked for is handed over.

pub(crate) mod card;
pub(crate) mod create;
pub(crate) mod guard;
pub(crate) mod notes;

use anyrig_base::lock::Lock;
use anyrig_provider_contract::{Failure, FailureKind, Machine, Order};
use anyrig_types::server::Capacity;
use jiff::Timestamp;

use crate::{
    Colab,
    google::refused::{Refused, What},
    google::runtime::{Runtime, id_of, request_id},
    start::card::Fit,
    start::guard::{is_all_listed, is_free, is_not_blocked, lives_until, may_ask},
    start::notes::Started,
    units::offers::{Choice, card_of, choices, in_colab, name_of, not_offered, others},
    units::used,
    units::uses::{Use, units},
};

/// What is certain before Google is asked for a session.
struct Ready {
    owner: String,
    id: String,
    choice: Choice,
    asked: &'static Use,
    others: Vec<&'static str>,
    /// No other anyrig starts a session on this account meanwhile.
    _lock: Lock,
}

impl Colab {
    pub(crate) async fn start_session(&self, order: &Order) -> Result<Machine, Failure> {
        // Nothing was started so far, whatever goes wrong here.
        let ready = self.prepare(order).await.map_err(nothing_started)?;
        let asked_at = self.caller.clock.now();
        self.caller
            .notes
            .write_start(
                &ready.id,
                &Started {
                    asked_at,
                    made_at: None,
                    server_type: order.server_type.clone(),
                    spec: ready.choice.spec.clone(),
                },
            )
            .map_err(nothing_started)?;
        let request = request_id(&order.tag);
        match self
            .caller
            .create(&ready.id, &request, &ready.choice.spec, asked_at)
            .await
        {
            Ok(runtime) => self.right_one(&ready, runtime, asked_at).await,
            // Its note stays, because the session can still show up.
            Err(refused) if refused.failure.may_have_happened() => Err(refused.failure),
            Err(refused) => {
                // A note that stays costs nothing. The refusal is what the person has to hear.
                let _ = self.caller.notes.forget_start(&ready.id);
                Err(self.said_no(&ready, refused).await)
            }
        }
    }

    /// Asks everything that can be asked without starting a session, and names all that is missing. It takes no
    /// sign of a block away, because programs and pages ask this too, and good answers do not prove the account well.
    pub(crate) async fn try_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        let owner = match self.caller.owner().await {
            Ok(owner) => owner,
            Err(refused) => return Err(vec![nothing_started(refused)]),
        };
        let mut missing = Vec::new();
        missing.extend(allowed(order).err());
        let choice = async {
            let choices = choices(&self.caller.specs().await?);
            chosen(order, &choices).map(drop)
        };
        let tier = async {
            let tier = self.plan().await?;
            lives_until(&tier, self.caller.clock.now(), order.end)
        };
        let units = async {
            let Some(one) = Use::named(&order.server_type) else {
                return Ok(());
            };
            let reading = self.caller.units().await?;
            let now = self.caller.clock.now();
            reading.lasts(one, one.thousandths_per_hour, now, order.end)
        };
        let (choice, tier, units) = tokio::join!(choice, tier, units);
        // It is read last, because each question above can bring the first sign of a block.
        let block = is_not_blocked(&self.caller.notes, &owner);
        for asked in [block, choice, tier, units] {
            let failure = asked.err().map(nothing_started);
            missing.extend(failure.filter(|failure| !missing.contains(failure)));
        }
        if missing.is_empty() {
            Ok(())
        } else {
            Err(missing)
        }
    }

    async fn prepare(&self, order: &Order) -> Result<Ready, Failure> {
        allowed(order)?;
        let owner = self.caller.owner().await?;
        let lock = self.caller.notes.one_start(&owner)?.ok_or_else(|| {
            let why = "Another anyrig starts a session on this Google account right now, and anyrig keeps to one";
            Failure::new(FailureKind::QuotaFull, why)
                .with_fix("Wait for it, then use that session, because it can take many commands")
        })?;
        let now = self.caller.clock.now();
        may_ask(&self.caller.notes, &owner, &order.server_type, now)?;
        let id = id_of(&order.tag);
        let listed = self.caller.runtimes().await?;
        is_free(&listed, &id)?;
        let choices = choices(&self.caller.specs().await?);
        let (choice, one) = chosen(order, &choices)?;
        lives_until(&self.plan().await?, now, order.end)?;
        let reading = self.caller.units().await?;
        is_all_listed(&reading, listed.len())?;
        reading.lasts(one, one.thousandths_per_hour, now, order.end)?;
        Ok(Ready {
            owner,
            id,
            others: others(&order.server_type, &choices),
            choice,
            asked: one,
            _lock: lock,
        })
    }

    /// Hands over the session when it is what was asked for. Another machine has another price, so it is ended.
    async fn right_one(
        &self,
        ready: &Ready,
        runtime: Runtime,
        asked_at: Timestamp,
    ) -> Result<Machine, Failure> {
        let spec = match &runtime.spec {
            Some(spec) => Some(spec.clone()),
            // An answer about a start can say less than one about the session itself.
            None => self
                .caller
                .runtime(&ready.id)
                .await
                .ok()
                .flatten()
                .and_then(|now| now.spec),
        };
        let fit = Fit::of(&ready.choice.spec, ready.asked, spec.as_ref());
        // Whatever comes of it, the request is over, and that has to be known after a crash too.
        let machine = self.machine(&runtime);
        let why = match fit {
            // The card itself is asked before the start is finished.
            Fit::Right | Fit::AskTheCard => {
                return machine.map_err(|failure| still_runs(&ready.id, &failure));
            }
            Fit::Another(why) => why,
        };
        let failure = Failure::new(FailureKind::NoCapacity, why);
        if !self.end_and_see(&ready.id).await {
            return Err(still_runs(&ready.id, &failure));
        }
        let _ = self.caller.notes.forget_start(&ready.id);
        let why = format!("{failure}, so the session was ended again");
        let refused = Refused {
            failure: Failure::new(FailureKind::NoCapacity, why),
            what: What::NotNow,
        };
        let came = spec.as_ref().and_then(name_of);
        let per_hour = Use::higher(ready.asked, came.as_deref());
        let used = used(per_hour, asked_at, self.caller.clock.now());
        Err(Failure {
            // It ran for a while, and what it used is gone from the balance.
            spent: units(used).in_dollars(),
            ..self.said_no(ready, refused).await
        })
    }

    /// The refusal of a start, once it is written down where it says something about the account.
    async fn said_no(&self, ready: &Ready, refused: Refused) -> Failure {
        let what = refused.what;
        let refused = self.caller.with_fix(refused);
        let (owner, name) = (&ready.owner, &ready.choice.name);
        let failure = self.caller.learn(owner, name, refused).await;
        let fix = match (what, &failure.fix) {
            (What::NotNow, _) => {
                let others = match ready.others.as_slice() {
                    [] => String::new(),
                    others => format!(". This account may also ask for {}", others.join(", ")),
                };
                format!("Wait 10 minutes for {}{others}", card_of(name))
            }
            (What::Full, None) => "Wait 10 minutes before the next start".to_owned(),
            (What::Full, Some(fix)) => format!("{fix}. Wait 10 minutes before the next start"),
            _ => return failure,
        };
        failure.with_fix(fix)
    }
}

/// Refuses what Colab has no way to do, instead of leaving it out in silence.
fn allowed(order: &Order) -> Result<(), Failure> {
    let cannot = |what: &str| {
        Err(Failure::new(
            FailureKind::Unsupported,
            format!("Google Colab {what}"),
        ))
    };
    let wishes = &order.wishes;
    in_colab(&order.region)?;
    if order.capacity == Capacity::Spot {
        return cannot("sells no Spot capacity");
    }
    if wishes.bid.is_some() {
        return cannot("takes no bid");
    }
    if wishes.image.is_some() {
        return cannot("starts only with its own image");
    }
    if wishes.disk_gib.is_some() {
        return cannot("lets nobody choose the size of the disk");
    }
    Ok(())
}

/// The machine for this order, when the account may ask for it and it costs no more than was agreed to.
fn chosen(order: &Order, choices: &[Choice]) -> Result<(Choice, &'static Use), Failure> {
    let name = order.server_type.as_str();
    let choice = choices.iter().find(|choice| choice.name == name);
    let one = Use::named(name);
    let (Some(choice), Some(one)) = (choice, one) else {
        return Err(not_offered(name, choices));
    };
    let most = order.wishes.most_per_hour;
    if let Some(most) = most
        && one.price_per_hour().is_none_or(|price| price > most)
    {
        let why =
            format!("An hour of {name} can use units worth more than {most}, which was agreed to");
        return Err(Failure::new(FailureKind::Unsupported, why)
            .with_fix("Look at the prices again, and agree to the new one"));
    }
    Ok((choice.clone(), one))
}

/// Something went wrong after Google had made the session, so it may run and use units. It is never told as a
/// start that did not happen, because then nobody would look for it any more.
fn still_runs(id: &str, why: &Failure) -> Failure {
    let message = format!("Session {id} may still run and use units: {why}");
    Failure::new(FailureKind::NoAnswer, message).with_fix(
        "anyrig looks at it again with its next command. End it on https://colab.research.google.com too",
    )
}

/// A question before the start that got no answer leaves no session behind.
fn nothing_started(refused: impl Into<Failure>) -> Failure {
    let mut failure: Failure = refused.into();
    if failure.may_have_happened() {
        failure.kind = FailureKind::Unreachable;
        failure.fix = Some("Nothing was started. Try again in a few minutes".to_owned());
    }
    failure
}
