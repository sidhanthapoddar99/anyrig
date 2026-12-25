//! Bringing the output of a job here, and showing that it is the one of the server.

use anyrig_access::{Following, Step, hash_of};
use anyrig_base::{steps, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    words::bytes,
};

use crate::{LEAVES_FREE, OUTPUT_MOST, job::Job, ways::Jobs};

impl Jobs<'_> {
    /// Brings what the job has printed since, and once it is over checks that nothing of it is missing.
    pub(crate) async fn bring_output(
        &self,
        job: &mut Job,
        record: &Record,
        waits: bool,
        asked: &Asked,
    ) -> Result<(), Refusal> {
        if job.is_whole {
            return Ok(());
        }
        // Whoever holds it is bringing the output already.
        let Some(_lock) = self.output_lock(&job.id)? else {
            return Ok(());
        };
        let [out, err] = self.files_on(&job.id, job.before.len());
        let host = self.host(record);
        let following = Following {
            job: &job.id,
            out: &out,
            err: &err,
            most: OUTPUT_MOST,
            leaves_free: LEAVES_FREE,
            waits,
        };
        let followed = host.follow_job(&following, asked).await?;
        (job.out.here, job.err.here) = (followed.out, followed.err);
        job.out.there = job.out.there.max(followed.out);
        job.err.there = job.err.there.max(followed.err);
        let is_cut = followed.why == Step::Stopped;
        job.no_room = match followed.why {
            Step::NoRoom(why) => Some(why),
            _ if followed.out.max(followed.err) >= OUTPUT_MOST => Some(format!(
                "no more than {} are kept of it",
                bytes(OUTPUT_MOST)
            )),
            _ => None,
        };
        let has_all = job.out.here == job.out.there && job.err.here == job.err.there;
        if !job.state.is_over() || !has_all || is_cut {
            return self.keep(job);
        }
        match host.output_hashes(&job.id).await? {
            Some([out_there, err_there]) => {
                if hash_of(&out)? != out_there || hash_of(&err)? != err_there {
                    return Err(Refusal::new(
                        Cause::CopyBroken,
                        format!(
                            "The output of job {} here is not the one on its server",
                            job.id
                        ),
                        "Its files on the server are untouched, so bring them with anyrig pull",
                    ));
                }
                job.checked_by = Some("sha-256".to_owned());
            }
            None => job.checked_by = Some("size".to_owned()),
        }
        job.is_whole = true;
        self.keep(job)?;
        steps::reached("job.fetched");
        Ok(())
    }
}
