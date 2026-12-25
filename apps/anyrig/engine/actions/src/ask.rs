//! Asking several providers at once, so that one that says nothing holds up no other.

use std::{
    sync::mpsc::{RecvTimeoutError, sync_channel},
    thread,
    time::{Duration, Instant},
};

use anyrig_provider_contract::Failure;
use anyrig_types::cause::{Cause, Refusal};

/// What one of them is asked. It runs on a thread of its own, because a provider may also wait without giving
/// its thread back.
pub(crate) type Ask<T> = Box<dyn FnOnce() -> Result<T, Refusal> + Send>;

/// What a provider says to a question, or that it said nothing for so long. Without this the thread that asks
/// would never end, and everybody who waits for the same answer would wait with it.
pub(crate) async fn within<T>(
    limit: Duration,
    question: impl Future<Output = Result<T, Failure>>,
) -> Result<T, Refusal> {
    match tokio::time::timeout(limit, question).await {
        Ok(answer) => Ok(answer?),
        Err(_) => Err(Refusal::new(
            Cause::Unreachable,
            format!("No answer came within {} seconds", limit.as_secs().max(1)),
            "Check the network, then ask again",
        )),
    }
}

/// The answers in the order of the questions. One that takes longer than `limit` is left behind, and its place
/// says so. Nothing that changes something may be asked this way, because nobody hears how it went.
pub(crate) fn at_once<T: Send + 'static>(
    asks: Vec<(String, Ask<T>)>,
    limit: Duration,
) -> Vec<Result<T, Refusal>> {
    let until = Instant::now() + limit;
    let asked = asks.into_iter().map(|(whom, ask)| {
        let (tell, heard) = sync_channel(1);
        thread::spawn(move || tell.send(ask()));
        (whom, heard)
    });
    let asked: Vec<_> = asked.collect();
    let answer = |(whom, heard): (String, std::sync::mpsc::Receiver<_>)| match heard
        .recv_timeout(until.saturating_duration_since(Instant::now()))
    {
        Ok(answer) => answer,
        Err(RecvTimeoutError::Timeout) => Err(Refusal::new(
            Cause::Unreachable,
            format!(
                "{whom} did not answer within {} seconds",
                limit.as_secs().max(1)
            ),
            "Check the network, then ask again",
        )),
        Err(RecvTimeoutError::Disconnected) => Err(Refusal::internal(format!(
            "The question to {whom} broke off"
        ))),
    };
    asked.into_iter().map(answer).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_says_nothing_or_breaks_holds_up_no_other() {
        let good = |word: &'static str| -> Ask<&'static str> { Box::new(move || Ok(word)) };
        let silent: Ask<&'static str> = Box::new(|| {
            thread::sleep(Duration::from_secs(20));
            Ok("too late")
        });
        let broken: Ask<&'static str> = Box::new(|| panic!("a test breaks it"));
        let asks = [good("a"), silent, broken, good("b")];
        let asks = asks.into_iter().zip(["one", "two", "three", "four"]);
        let asks = asks.map(|(ask, whom)| (whom.to_owned(), ask)).collect();
        let began = Instant::now();
        let answers = at_once(asks, Duration::from_millis(300));
        assert!(began.elapsed() < Duration::from_secs(5));
        assert_eq!((&answers[0], &answers[3]), (&Ok("a"), &Ok("b")));
        let causes = [1, 2].map(|at: usize| answers[at].as_ref().map_err(|why| why.cause));
        assert_eq!(causes, [Err(Cause::Unreachable), Err(Cause::Internal)]);
    }
}
