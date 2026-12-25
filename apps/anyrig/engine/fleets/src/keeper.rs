//! Whoever looks again and again: the background service, and a command that waits.
//!
//! It opens the records anew for each look, so a changed config counts at once. It never starts anything for
//! which no record holds a person's yes.

use std::sync::atomic::{AtomicBool, Ordering};

use anyrig_actions::Engine;
use anyrig_types::cause::Refusal;

use crate::{
    Stops,
    fleet::{self, Fleet},
    kept,
    model::{self, Doors, Model},
    pool::{self, Pool},
};

static WOKEN: AtomicBool = AtomicBool::new(false);

/// Lets the keeper of this program look at once, because a person has just agreed to something or ended it.
pub fn wake() {
    WOKEN.store(true, Ordering::SeqCst);
}

/// Whether somebody woke it since the last time this was asked.
pub fn is_woken() -> bool {
    WOKEN.swap(false, Ordering::SeqCst)
}

/// Whether anything is open that needs somebody to look. Without that no provider is asked.
pub fn has_work(engine: &Engine) -> Result<bool, Refusal> {
    let fleets = kept::list::<Fleet>(&engine.store, true)?.0;
    let pools = kept::list::<Pool>(&engine.store, true)?.0;
    let models = kept::list::<Model>(&engine.store, true)?.0;
    Ok(!fleets.is_empty() || !pools.is_empty() || !models.is_empty())
}

/// Closes the records of the servers that are gone, so that a lost one is known. A provider that does not answer
/// is a refusal, and then nothing here looks lost.
pub async fn settle(engine: &Engine) -> Result<(), Refusal> {
    engine.settle().await.map(|_| ())
}

/// What is held between two looks.
#[derive(Debug, Default)]
pub struct Keeper {
    /// The ways to the models stay open between two looks.
    doors: Doors,
}

impl Keeper {
    /// One look at everything that is open. What went wrong with one never stops the others.
    pub async fn look(&mut self, engine: &Engine, stops: &Stops) -> Vec<Refusal> {
        match has_work(engine) {
            Ok(true) => all(engine, stops, &mut self.doors).await,
            Ok(false) => {
                self.doors.keep_only(&[]).await;
                Vec::new()
            }
            Err(why) => vec![why],
        }
    }

    /// Closes the ways to the models. The models go on, and their servers end by themselves.
    pub async fn close(self) {
        self.doors.close_all().await;
    }
}

async fn all(engine: &Engine, stops: &Stops, doors: &mut Doors) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if let Err(why) = settle(engine).await {
        // The looks go on, because an end must not wait for a provider that says nothing. A server only counts
        // as lost once its own record says that it is gone.
        wrong.push(why);
    }
    match kept::list::<Fleet>(&engine.store, true) {
        Ok((fleets, unread)) => {
            wrong.extend(unread.iter().map(|one| one.refusal("fleet")));
            for one in fleets {
                wrong.extend(fleet::look(engine, &one.id, stops).await.err());
            }
        }
        Err(why) => wrong.push(why),
    }
    match kept::list::<Pool>(&engine.store, true) {
        Ok((pools, unread)) => {
            wrong.extend(unread.iter().map(|one| one.refusal("pool")));
            for one in pools {
                wrong.extend(pool::look(engine, &one.id, stops).await.err());
            }
        }
        Err(why) => wrong.push(why),
    }
    match kept::list::<Model>(&engine.store, true) {
        Ok((models, unread)) => {
            wrong.extend(unread.iter().map(|one| one.refusal("model")));
            doors
                .keep_only(&models.iter().map(|one| &one.id).collect::<Vec<_>>())
                .await;
            for one in models {
                wrong.extend(model::look(engine, &one.id, doors).await.err());
            }
        }
        Err(why) => wrong.push(why),
    }
    wrong
}
