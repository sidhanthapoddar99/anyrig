//! What the buckets of a job say about it once its server is gone. Anybody who can write there could have written it, so
//! it can say that a job ended, and never that one may run again.

use anyrig_access::SavePlace;
use anyrig_provider_contract::{Object, Provider};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
};
use jiff::Timestamp;

use crate::{
    fetch,
    job::Job,
    links::{ENDED, buckets_of, name_of},
    ways::Jobs,
};

/// The size that the mark of an unfinished copy never passes.
const BEGUN: u64 = 48;

/// What the buckets of a job say.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Told {
    /// The server said so there.
    pub(crate) has_ended: bool,
    /// Its code, and when that was.
    pub(crate) end: Option<(i32, Timestamp)>,
    /// All of its results are there.
    pub(crate) has_results: bool,
    /// When something of a save came last. A server saves only while the job runs.
    pub(crate) saved_at: Option<Timestamp>,
}

/// Such as `3 1766640000`.
fn code_of(text: &str) -> Option<(i32, Timestamp)> {
    let (code, at) = text.trim_end().split_once(' ')?;
    let code: u8 = code.parse().ok()?;
    Some((code.into(), Timestamp::from_second(at.parse().ok()?).ok()?))
}

impl Jobs<'_> {
    /// What the buckets of a job say about it, for a server that is gone.
    pub(crate) async fn ask_buckets(&self, job: &Job) -> Result<Told, Refusal> {
        let mut told = Told::default();
        let results = name_of(SavePlace::Results, None);
        let place = format!("{}/", SavePlace::Results.name());
        for id in buckets_of(job).keys() {
            let Some((bucket, provider)) = self.opened(id)? else {
                continue;
            };
            for one in self
                .engine
                .keeping(&*provider)
                .saves_of(&bucket, &job.id)
                .await?
            {
                // The server sends the results only once the job has ended, and their mark goes first.
                if one.key == ENDED {
                    told.end = self.end_in(&bucket, &*provider, job, &one).await?;
                }
                if one.key == ENDED || one.key.starts_with(&place) {
                    told.has_ended = true;
                    // The mark of a copy that only began is one short line, and a whole one names a piece.
                    told.has_results |= one.key == results && one.bytes > BEGUN;
                } else {
                    told.saved_at = told.saved_at.max(one.changed_at);
                }
            }
        }
        Ok(told)
    }

    /// The code with which the job ended and when, as the shell beside it wrote that down. Nothing when the bucket holds
    /// something else there.
    async fn end_in(
        &self,
        bucket: &Record,
        provider: &dyn Provider,
        job: &Job,
        object: &Object,
    ) -> Result<Option<(i32, Timestamp)>, Refusal> {
        if object.bytes > BEGUN {
            return Ok(None);
        }
        let file = self.place_for_saves(&job.id)?.join(ENDED);
        fetch::remove(&file)?;
        let keeping = self.engine.keeping(provider);
        let read = keeping.read_save(bucket, &job.id, object, &file).await;
        match read {
            Ok(text) => Ok(code_of(&text)),
            // It changed meanwhile, or it may not be read. Asking again would bring the same.
            Err(why) if matches!(why.cause, Cause::CopyBroken | Cause::NotAllowed) => Ok(None),
            Err(why) => Err(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Anybody who can write into the bucket can write this. What is no code of a program tells nobody anything.
    #[test]
    fn only_a_code_with_its_time_says_how_a_job_ended() {
        let at = Timestamp::from_second(1_766_640_000).expect("a time");
        assert_eq!(code_of("3 1766640000\n"), Some((3, at)));
        for not in [
            "",
            "3",
            "256 1766640000",
            "-1 1766640000",
            "0 now",
            "0 99999999999999999",
            "0 1 2",
            "{}",
        ] {
            assert_eq!(code_of(not), None, "{not:?}");
        }
    }

    /// The first line of a mark, as `save.sh` writes it, even with the longest number.
    #[test]
    fn a_copy_that_only_began_does_not_count_as_whole() {
        let begun = format!("anyrig-save 1\nbegun {}\n", u64::MAX);
        assert!(begun.len() as u64 <= BEGUN);
    }
}
