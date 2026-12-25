//! What a kernel says while it runs the code, until its end is certain.

use std::time::Duration;

use anyrig_provider_contract::{Failure, link::Outcome};
use tokio::time::{Instant, timeout_at};

use super::{
    interpreter::interrupt,
    kernels::Own,
    message::{self, News, Raised},
    session::Session,
    socket::{Socket, cut},
};

/// How long the second half of an answer may take after the first: that the code ended, and that all of its
/// output has come.
const REST: Duration = Duration::from_secs(10);
/// More than the names of twenty kernels and their folder need.
const NOTED: usize = 8192;

/// The names of the two requests that go to a kernel.
pub(super) struct Ids {
    pub(super) code: String,
    pub(super) note: String,
}

/// Hands the output over as it comes, until the kernel said how the code ended and that nothing more comes. What
/// the note before it printed goes into `noted`.
pub(super) async fn follow(
    session: &Session,
    run: &Own<'_>,
    socket: &mut Socket,
    ids: &Ids,
    noted: &mut String,
    out: &mut (dyn for<'a> FnMut(&'a [u8]) + Send),
) -> Result<Outcome, Failure> {
    let mut raised: Option<Raised> = None;
    let (mut is_idle, mut has_reply) = (false, false);
    let mut rest: Option<Instant> = None;
    while !(is_idle && has_reply) {
        let text = match rest {
            None => socket.next().await?,
            Some(until) => timeout_at(until, socket.next())
                .await
                .map_err(|_| cut("it did not say the whole end of the code"))??,
        };
        match message::read(&text, &ids.code).map_err(cut)? {
            News::Begun => {
                if let Some(kernel) = run.begun() {
                    interrupt(session, &kernel).await?;
                }
            }
            News::Printed(text) => out(text.as_bytes()),
            News::Raised(error) => raised = Some(error),
            News::Idle => is_idle = true,
            News::Replied(error) => {
                has_reply = true;
                raised = raised.or(error);
            }
            News::Died => return Ok(Outcome::Died),
            News::Other => {
                if let Ok(News::Printed(text)) = message::read(&text, &ids.note)
                    && noted.len() + text.len() <= NOTED
                {
                    noted.push_str(&text);
                }
            }
        }
        if is_idle || has_reply {
            rest = rest.or_else(|| Some(Instant::now() + REST));
        }
    }
    Ok(match raised {
        Some(Raised { name, text }) => Outcome::Raised { name, text },
        None => Outcome::Done,
    })
}
