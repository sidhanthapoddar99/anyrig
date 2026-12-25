//! One look at everything that is open: by the background service, and by a command that waits.
//!
//! It opens the records anew for each look, so a changed config counts at once. It never starts anything for
//! which no record holds a person's yes.

use std::{collections::BTreeMap, pin::Pin};

use anyrig_actions::Engine;
use anyrig_base::{stop::Asked, together::together};
use anyrig_types::{cause::Refusal, id::RecordId, words::count};

use crate::{
    fleet::{self, Fleet},
    model::{self, Door, Model},
    pool::{self, Pool},
    table::{self, Thing},
};

/// The ways to the models that this program holds between two looks. Dropping them closes them.
#[derive(Default)]
pub struct Doors(BTreeMap<RecordId, Door>);

/// What came of one look at everything.
#[derive(Debug, Default)]
pub struct Looked {
    /// How each thing stands that somebody could look at, one line each.
    pub says: Vec<String>,
    pub wrong: Vec<Refusal>,
}

/// How one thing stands, or what went wrong with it, and the way to a model that stays open.
type Seen = (Result<Option<String>, Refusal>, Option<(RecordId, Door)>);
type Look<'l> = Pin<Box<dyn Future<Output = Seen> + 'l>>;

/// Whether anything is open that needs somebody to look. Without that no provider is asked.
pub fn has_work(engine: &Engine) -> Result<bool, Refusal> {
    Ok(!table::ids(&engine.store)?.is_empty())
}

/// One look at everything that is open, side by side, because a start takes minutes. What went wrong with one never
/// stops the others. The servers have to be settled now and then beside this: one counts as lost only once its own
/// record says that it is gone.
pub async fn look(engine: &Engine, asked: &Asked, doors: &mut Doors) -> Looked {
    let mut wrong = Vec::new();
    let mut says = Vec::new();
    let mut looks: Vec<Look<'_>> = Vec::new();
    for id in open::<Fleet>(engine, &mut wrong) {
        looks.push(Box::pin(async move {
            (of_a_fleet(engine, &id, asked).await, None)
        }));
    }
    for id in open::<Pool>(engine, &mut wrong) {
        looks.push(Box::pin(async move {
            let looked = pool::look(engine, &id, asked).await;
            let line = |its: Pool| stands("Pool", &its.name, its.state.word(), its.why);
            (looked.map(|its| its.map(line)), None)
        }));
    }
    // What is left behind belongs to a model that is gone, and closes here.
    let mut held = std::mem::take(&mut doors.0);
    for id in open::<Model>(engine, &mut wrong) {
        let mut door = held.remove(&id).unwrap_or_default();
        looks.push(Box::pin(async move {
            let looked = model::look(engine, &id, asked, &mut door).await;
            let line = |its: Model| stands("Model", &its.name, its.state.word(), its.why);
            (looked.map(|its| its.map(line)), Some((id, door)))
        }));
    }
    for (seen, door) in together(looks).await {
        match seen {
            Ok(line) => says.extend(line),
            Err(why) => wrong.push(why),
        }
        doors.0.extend(door);
    }
    Looked { says, wrong }
}

/// It says how many servers it started for lost ones, because each of them costs money and nobody was there.
async fn of_a_fleet(
    engine: &Engine,
    id: &RecordId,
    asked: &Asked,
) -> Result<Option<String>, Refusal> {
    let Some(its) = fleet::look(engine, id, asked).await? else {
        return Ok(None);
    };
    let replaced = fleet::one(engine, id.as_str())?.replaced;
    let more = match replaced {
        0 => String::new(),
        some => format!(", and has replaced {}", count(some as usize, "server")),
    };
    let state = its.state.word().to_owned() + &more;
    Ok(Some(stands("Fleet", &its.name, &state, its.why)))
}

fn stands(what: &str, name: &str, state: &str, why: Option<String>) -> String {
    let why = why.map(|why| format!(": {why}")).unwrap_or_default();
    format!("{what} {name} is {state}{why}")
}

/// The open ones of a kind. One that cannot be read is said, and nothing is done for it.
fn open<T: Thing>(engine: &Engine, wrong: &mut Vec<Refusal>) -> Vec<RecordId> {
    match table::list::<T>(&engine.store, true) {
        Ok((all, unread)) => {
            wrong.extend(unread.iter().map(|one| one.refusal(T::KIND)));
            all.iter().map(|one| one.id().clone()).collect()
        }
        Err(why) => {
            wrong.push(why);
            Vec::new()
        }
    }
}
