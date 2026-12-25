//! The fleets, the pools and the models: carrying them on while no terminal does.
//!
//! One thread does it for as long as the service runs, because the ways to the models stay open between two looks and
//! each of them is a program that belongs to that thread.

use std::{sync::Arc, thread, time::Duration};

use anyrig_actions::{Engine, Providers, run};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_fleets::keeper::{self, Doors, Looked};
use anyrig_types::{cause::Refusal, words::count};
use tokio::{
    sync::{mpsc, oneshot},
    time::{sleep, timeout},
};

/// How long a look that it is in the middle of may go on once the service stops. What is left halfway then is finished
/// by the next program, as after a kill.
const LAST_LOOK: Duration = Duration::from_secs(2);

type Answer = oneshot::Sender<Result<Looked, Refusal>>;

/// The thread that looks. Dropping it tells it to end.
pub(crate) struct Keeper {
    asks: mpsc::UnboundedSender<Answer>,
    /// Comes once the thread has closed every way.
    gone: oneshot::Receiver<()>,
}

impl Keeper {
    pub(crate) fn begin(providers: Providers, home: &Home, asked: &Arc<Asked>) -> Self {
        // This service runs already, and it may have been told to stop meanwhile.
        let providers = Providers {
            wake: |_| {},
            ..providers
        };
        let (asks, heard) = mpsc::unbounded_channel();
        let (say, gone) = oneshot::channel();
        let (home, asked) = (home.clone(), asked.clone());
        thread::spawn(move || {
            // Without a runtime every answer is dropped, and the service says that the work broke off.
            let _ = run(keeps(providers, &home, &asked, heard));
            let _ = say.send(());
        });
        Self { asks, gone }
    }

    /// Looks at everything that is open. The answer comes when it is done.
    pub(crate) fn looks(&self) -> oneshot::Receiver<Result<Looked, Refusal>> {
        let (say, said) = oneshot::channel();
        let _ = self.asks.send(say);
        said
    }

    /// Waits until the ways to the models are closed. A thread that hangs is left behind.
    pub(crate) async fn ends(self, most: Duration) {
        drop(self.asks);
        let _ = timeout(most, self.gone).await;
    }
}

async fn keeps(
    providers: Providers,
    home: &Home,
    asked: &Asked,
    mut heard: mpsc::UnboundedReceiver<Answer>,
) -> Result<(), Refusal> {
    let mut doors = Doors::default();
    while let Some(say) = heard.recv().await {
        let look = async {
            // Opened anew each time, so that a changed config counts at once.
            let engine = Engine::to_look(providers, home.clone())?;
            Ok(keeper::look(&engine, asked, &mut doors).await)
        };
        let is_late = async {
            asked.reaches(1).await;
            sleep(LAST_LOOK).await;
        };
        tokio::select! {
            looked = look => {
                let _ = say.send(looked);
            }
            () = is_late => break,
        }
    }
    Ok(())
}

/// One line for all of them.
pub(crate) fn says(looked: &Looked) -> String {
    match (looked.wrong.first(), looked.says.len()) {
        (Some(why), _) => why.message.clone(),
        (None, 0) => "None was open".to_owned(),
        (None, all) => format!("{} looked at", count(all, "thing")),
    }
}
