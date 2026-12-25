//! Reading the output of a job as it comes, for whoever watches it.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use anyrig_base::{files, stop::Asked};
use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::SignedDuration;

use crate::{
    job::{Job, JobState},
    tend::Tending,
    ways::Jobs,
};

/// How far somebody has read the output of a job, over the files of all its servers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Place {
    server: usize,
    byte: u64,
}

impl Jobs<'_> {
    /// Writes one stream of the job to `to`, from this byte on, and stays until the job has ended when `follows`
    /// says so. It says up to which byte it came.
    pub async fn show_output(
        &self,
        id: &RecordId,
        is_err: bool,
        from: u64,
        follows: bool,
        to: &mut dyn Write,
        asked: &Asked,
    ) -> Result<(Job, u64), Refusal> {
        let mut place = Place::default();
        let mut left = from;
        loop {
            let job = self.tend(id, Tending::default(), asked).await?;
            let files: Vec<PathBuf> = self
                .output_files(&job)
                .into_iter()
                .map(|[out, err]| if is_err { err } else { out })
                .collect();
            write_from(&files, &mut place, &mut left, to)?;
            let is_done = !job.is_open() || (job.state.is_over() && job.is_whole);
            // Nothing more comes, but its server is not ended yet.
            let is_stuck = job.state.is_over() && job.no_room.is_some();
            if !follows || is_done || is_stuck || asked.times() > 0 {
                let read = from.saturating_sub(left) + self.read_until(&files, place)?;
                return Ok((job, read));
            }
            let pause = match (&job.problem, job.state) {
                (None, JobState::Running) => SignedDuration::from_secs(1),
                _ => SignedDuration::from_secs(10),
            };
            tokio::select! {
                () = self.sleep(pause) => {}
                () = asked.reaches(1) => {}
            }
        }
    }

    fn read_until(&self, files: &[PathBuf], place: Place) -> Result<u64, Refusal> {
        let mut all = place.byte;
        for file in &files[..place.server.min(files.len())] {
            all += length(file)?;
        }
        Ok(all)
    }
}

fn length(file: &Path) -> Result<u64, Refusal> {
    match file.metadata() {
        Ok(its) => Ok(its.len()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(files::refusal(file, "read", &e)),
    }
}

/// Writes what is there behind the place, over the files one after another, and moves the place on. `skip` is how
/// much is to be left out first.
fn write_from(
    files: &[PathBuf],
    place: &mut Place,
    skip: &mut u64,
    to: &mut dyn Write,
) -> Result<(), Refusal> {
    while let Some(path) = files.get(place.server) {
        let length = length(path)?;
        let skipped = (length - place.byte.min(length)).min(*skip);
        place.byte += skipped;
        *skip -= skipped;
        if length > place.byte {
            let mut copy = || -> io::Result<u64> {
                let mut file = File::open(path)?;
                file.seek(SeekFrom::Start(place.byte))?;
                io::copy(&mut file.take(length - place.byte), &mut *to)
            };
            place.byte += copy().map_err(|e| files::refusal(path, "read", &e))?;
        }
        // The last file may still grow. The ones before belong to servers that are gone.
        if place.server + 1 >= files.len() {
            break;
        }
        *place = Place {
            server: place.server + 1,
            byte: 0,
        };
    }
    to.flush()
        .map_err(|e| Refusal::internal(format!("The output could not be written: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No byte twice and none left out, also over the change from one server to the next.
    #[test]
    fn the_output_of_two_servers_reads_as_one() {
        let folder = tempfile::tempdir().unwrap();
        let files: Vec<_> = ["1", "2"]
            .iter()
            .map(|name| folder.path().join(name))
            .collect();
        std::fs::write(&files[0], "abc").unwrap();
        let (mut place, mut skip, mut out) = (Place::default(), 1, Vec::new());
        write_from(&files[..1], &mut place, &mut skip, &mut out).unwrap();
        std::fs::write(&files[0], "abcd").unwrap();
        write_from(&files[..1], &mut place, &mut skip, &mut out).unwrap();
        std::fs::write(&files[1], "ef").unwrap();
        write_from(&files, &mut place, &mut skip, &mut out).unwrap();
        write_from(&files, &mut place, &mut skip, &mut out).unwrap();
        assert_eq!(out, b"bcdef");
    }
}
