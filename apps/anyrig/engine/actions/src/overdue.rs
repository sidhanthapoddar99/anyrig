//! Servers whose end has passed, looked at from outside.
//!
//! A server ends by itself. Where what ends it is a program on the server, the person's own work can stop that one,
//! and then only the provider can say whether it is gone. So a program that stays open looks once that end has passed,
//! and ends what is still there long after it.
//!
//! A look asks the provider and never the server, and nothing at all before the end, so that no machine is kept awake
//! by it. Only an end reads there once more whose the machine is, as every end does.

use std::collections::BTreeMap;

use anyrig_base::home::Home;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    server::{LATE, ServerState},
};
use jiff::{SignedDuration, Timestamp};

use crate::{Engine, Providers};

/// How long a server has to shut down before the first look at it.
const FIRST: SignedDuration = SignedDuration::from_mins(1);
/// The longest time between two looks at the same server. It may still cost money, so it is never given up.
const LONGEST: SignedDuration = SignedDuration::from_hours(1);

/// Which servers were looked at after their end, and when it is their turn again.
#[derive(Debug, Default)]
pub struct Overdue(BTreeMap<RecordId, Turn>);

#[derive(Debug)]
struct Turn {
    /// The end that these looks are about. One that was moved begins anew.
    end: Timestamp,
    next: Timestamp,
    pause: SignedDuration,
}

impl Overdue {
    /// Looks at every open server of this computer that is due. One that cannot be settled never stops the others, and
    /// its turn comes again after a longer pause each time.
    pub async fn look(&mut self, providers: Providers, home: &Home) -> Result<(), Refusal> {
        // Without records there is nothing to look at, and opening them would make a home again that somebody removed.
        if !home.database().exists() {
            return Ok(());
        }
        let engine = Engine::to_look(providers, home.clone())?;
        let now = engine.now();
        let mut past = BTreeMap::new();
        for record in engine.store.list(true)?.sound {
            let ours = record.owner == engine.node;
            if let Some(server) = record.server().filter(|_| ours)
                && server.state != ServerState::Gone
                && server.reserved_end < now
            {
                past.insert(record.id.clone(), (server.reserved_end, record.account));
            }
        }
        self.0
            .retain(|id, turn| past.get(id).is_some_and(|(end, _)| *end == turn.end));
        for (id, (end, account)) in past {
            let turn = self.0.entry(id.clone()).or_insert_with(|| Turn {
                end,
                next: end.checked_add(FIRST).unwrap_or(end),
                pause: FIRST,
            });
            if now < turn.next {
                continue;
            }
            // Counted before it asks, so that a provider that gives no answer is not asked more often than one that
            // does.
            turn.pause = (turn.pause * 2).min(LONGEST);
            turn.next = now.checked_add(turn.pause).unwrap_or(Timestamp::MAX);
            if let Ok(provider) = engine.provider(&account.provider, &account.profile) {
                // What it could not settle the pages show as past its end, and the next start says why.
                let _ = engine.life(&*provider).settle(&id).await;
            }
        }
        Ok(())
    }
}

// The pauses have to pass the moment from which a server is ended, or it would only ever be looked at.
const _: () = assert!(LONGEST.as_secs() > LATE.as_secs());
