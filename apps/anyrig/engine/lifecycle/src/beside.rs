//! Several pieces of work at once on one thread, so that one that waits holds up no other.

use std::{future::poll_fn, pin::Pin, task::Poll};

/// Runs them side by side, and gives each result in its place.
pub async fn side_by_side<F: Future>(work: Vec<F>) -> Vec<F::Output> {
    let mut work: Vec<_> = work.into_iter().map(Box::pin).map(Doing::Work).collect();
    poll_fn(|cx| {
        let mut is_done = true;
        for one in &mut work {
            if let Doing::Work(future) = one {
                match Pin::as_mut(future).poll(cx) {
                    Poll::Ready(result) => *one = Doing::Done(result),
                    Poll::Pending => is_done = false,
                }
            }
        }
        if is_done {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    let done = work.into_iter().filter_map(|one| match one {
        Doing::Done(result) => Some(result),
        Doing::Work(_) => None,
    });
    done.collect()
}

enum Doing<F: Future> {
    Work(Pin<Box<F>>),
    Done(F::Output),
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{sync::oneshot, time::timeout};

    use super::*;

    #[tokio::test]
    async fn the_first_one_waits_and_the_others_go_on() {
        let (say, heard) = oneshot::channel();
        let first: Pin<Box<dyn Future<Output = u8>>> =
            Box::pin(async { heard.await.expect("a word") });
        let second: Pin<Box<dyn Future<Output = u8>>> = Box::pin(async {
            say.send(1).expect("somebody waits");
            2
        });
        let both = timeout(Duration::from_secs(20), side_by_side(vec![first, second])).await;
        assert_eq!(both.expect("the first one held up the second"), [1, 2]);
    }
}
