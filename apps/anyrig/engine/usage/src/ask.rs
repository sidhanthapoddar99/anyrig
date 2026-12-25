//! What a face asks for: how busy the servers are, or what a run used, each with a look now or without. Every
//! face comes this way, so none of them forgets a rule.

use anyrig_actions::{Engine, Providers};
use anyrig_base::home::Home;
use anyrig_inventory::{Inventory, view::RunView};
use anyrig_store::Store;
use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::SignedDuration;

use crate::{
    Asked,
    between::{FAR, NEAR},
    of_run::{self, NO_END},
    of_servers, prices, runs,
    view::{RunReport, ServersUse},
    watch::{Came, Which, look, tidy},
};

/// How long the second look waits. Two of them make the first value of the CPU, once they are not too near.
const APART: SignedDuration = NEAR;

/// How busy the servers are, as far as it is kept. With `now` it looks at them first, and that takes a few
/// seconds. One that gives no answer says so in the list, and only a server that was asked for by itself and must
/// not be looked at is a refusal.
pub fn servers(
    providers: Providers,
    inventory: &Inventory,
    asked: &Asked,
    now: bool,
) -> Result<ServersUse, Refusal> {
    if now {
        let engine = Engine::to_look(providers, inventory.home().clone())?;
        anyrig_actions::run(look_now(&engine, asked.server.as_ref()))?;
        tidy(&engine)?;
    }
    of_servers(inventory.home(), &inventory.read()?, asked)
}

/// What a run used. With `now` it asks the provider for today's prices, so that the advice can name a type. A
/// provider that gives none hides nothing else.
pub fn run(
    providers: Providers,
    home: &Home,
    id: &RecordId,
    now: bool,
) -> Result<RunReport, Refusal> {
    let engine = Engine::to_look(providers, home.clone())?;
    let used = runs::used(&engine.store, id)?;
    let Some(used) = used.filter(|_| now) else {
        return of_run::of_run(home, &engine.store, id, None);
    };
    let Some(region) = &used.region else {
        return Ok(RunReport {
            no_prices: Some(
                "Nobody sells your own server, so there is nothing to compare.".to_owned(),
            ),
            ..of_run::of_run(home, &engine.store, id, None)?
        });
    };
    match anyrig_actions::run(prices::ask(&engine, &used.account, region)) {
        Ok(offers) => of_run::of_run(home, &engine.store, id, Some(&offers)),
        Err(why) => {
            let report = of_run::of_run(home, &engine.store, id, None)?;
            Ok(RunReport {
                no_prices: Some(format!(
                    "{}. {}",
                    why.message.trim_end_matches('.'),
                    why.fix
                )),
                ..report
            })
        }
    }
}

/// How many runs a list shows. A page has the newest ones.
const LISTED: usize = 200;

/// What the newest runs used, as far as it is kept. A run that nobody saw anything of is not among them.
pub fn runs(home: &Home) -> Result<Vec<RunReport>, Refusal> {
    let store = Store::open(home)?;
    let all = store.run_uses()?;
    let newest = all.iter().take(LISTED);
    Ok(newest.map(|used| of_run::kept(used, &all)).collect())
}

/// What a face with that list says of an ended run that is not in it. The list has an end, so that alone does not
/// mean that nobody looked.
pub fn not_listed(run: &RunView) -> String {
    if !run.is_end_seen() {
        return NO_END.to_owned();
    }
    format!(
        "It is not among the {LISTED} newest commands of which somebody saw something. All that is known: anyrig \
         usage {}",
        run.id
    )
}

/// Looks at the open servers, or at this one. A server that nobody looked at lately gets a second look, because
/// one alone says nothing about its CPU.
async fn look_now(engine: &Engine, server: Option<&RecordId>) -> Result<(), Refusal> {
    let one: Vec<_> = server.into_iter().cloned().collect();
    let which = if one.is_empty() {
        Which::All
    } else {
        Which::These(&one)
    };
    let mut without = Vec::new();
    for record in engine.store.list(true)?.sound {
        let last = engine.store.last_look(&record.id)?;
        let is_known = last.is_some_and(|look| engine.now().duration_since(look.at) <= FAR);
        if !is_known {
            without.push(record.id);
        }
    }
    let looked = look(engine, which).await?;
    // One that is only silent is no refusal, because what was seen of it before is still there to show.
    if let Some(why) = looked.iter().find_map(|one| match &one.came {
        Came::Refused(why) => Some(why),
        Came::Seen | Came::Silent => None,
    }) {
        return Err(why.clone());
    }
    let answered = looked.iter().filter(|one| matches!(one.came, Came::Seen));
    let again: Vec<_> = answered
        .map(|one| one.server.clone())
        .filter(|id| without.contains(id))
        .collect();
    if !again.is_empty() {
        tokio::time::sleep(APART.unsigned_abs()).await;
        look(engine, Which::These(&again)).await?;
    }
    Ok(())
}
