//! Where a session answers and with which token. Google renews the token each time somebody looks at the session.

use std::{collections::HashMap, sync::Arc};

use anyrig_provider_contract::{Failure, FailureKind};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use tokio::sync::Mutex;

use crate::{
    google::call::Caller,
    google::runtime::Connection,
    jupyter::{Door, Doors},
};

/// A token that runs out sooner than this is replaced first, so that none runs out on the way.
const SPARE: SignedDuration = SignedDuration::from_mins(5);
/// For how long a token counts of which Google does not say when it ends. They last about an hour.
const FRESH: SignedDuration = SignedDuration::from_mins(30);

pub(crate) struct Entrances {
    caller: Arc<Caller>,
    kept: Mutex<HashMap<String, (Connection, Timestamp)>>,
}

impl Entrances {
    pub(crate) fn new(caller: Arc<Caller>) -> Self {
        Self {
            caller,
            kept: Mutex::new(HashMap::new()),
        }
    }
}

#[async_trait]
impl Doors for Entrances {
    async fn door(&self, id: &str, fresh: bool) -> Result<Door, Failure> {
        // It is held over the question, so that several at once ask only once.
        let mut kept = self.kept.lock().await;
        let now = self.caller.clock.now();
        let is_good = |(connection, since): &&(Connection, Timestamp)| match connection.until {
            Some(until) => until.duration_since(now) > SPARE,
            None => now.duration_since(*since).abs() < FRESH,
        };
        if let Some((connection, _)) = kept.get(id).filter(is_good).filter(|_| !fresh) {
            return Ok(door(connection));
        }
        kept.remove(id);
        let Some(runtime) = self.caller.runtime(id).await? else {
            let why = format!("Colab says that session {id} is not there any more");
            return Err(Failure::new(FailureKind::Unreachable, why)
                .with_fix("Look at what is left of it: anyrig ps"));
        };
        let Some(connection) = runtime.connection else {
            let why = format!("Colab gives no address for session {id} yet");
            return Err(Failure::new(FailureKind::Unreachable, why)
                .with_fix("Wait a moment, then try again"));
        };
        let found = door(&connection);
        kept.insert(id.to_owned(), (connection, now));
        Ok(found)
    }
}

fn door(connection: &Connection) -> Door {
    Door {
        url: connection.url.clone(),
        token: connection.token.clone(),
    }
}
