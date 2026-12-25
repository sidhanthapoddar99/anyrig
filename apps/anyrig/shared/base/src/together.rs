//! Several pieces of work at the same time, in one task.

use std::{future::poll_fn, pin::Pin, task::Poll};

/// Runs them side by side, and gives each result in its place.
pub async fn together<F: Future>(work: Vec<F>) -> Vec<F::Output> {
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
