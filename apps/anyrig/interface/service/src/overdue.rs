//! Looks at servers whose end has passed for as long as the service runs, whether or not a page is open.

use std::{sync::Arc, time::Duration};

use anyrig_actions::overdue::Overdue;
use tokio::{task::spawn_blocking, time::sleep};

use crate::App;

/// How often the records are read. A provider is asked only once an end has passed.
const BETWEEN: Duration = Duration::from_secs(30);

pub(crate) async fn watch_the_ends(app: Arc<App>) {
    let mut overdue = Overdue::default();
    loop {
        overdue = look(&app, overdue).await;
        sleep(BETWEEN).await;
    }
}

/// On a thread of its own, because the records are read there and an end can take minutes.
pub(crate) async fn look(app: &Arc<App>, mut overdue: Overdue) -> Overdue {
    let its = app.clone();
    let looked = spawn_blocking(move || {
        let home = its.inventory.home();
        // Records that cannot be read say so on every page, and the next round tries again.
        let _ = anyrig_actions::run(overdue.look(its.providers, home));
        overdue
    });
    looked.await.unwrap_or_default()
}
