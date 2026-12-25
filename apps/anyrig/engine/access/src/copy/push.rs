//! Bringing files to a server. They take their place there only when all of them have arrived.

mod why;

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::File,
    io::BufWriter,
    os::unix::ffi::OsStrExt,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyrig_base::{lock::Lock, random, steps, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::{Body, CopyOutcome, Direction, Record},
    words::clean,
};
use tokio::{task::spawn_blocking, time::sleep};

use self::why::{Answer, Written, changed, in_the_way, nothing_copied};
use super::{
    folder::{no_folder, stuck},
    pack::{Broken, Progress, Stream},
    pick::Picked,
    place::{self, NoFolder, Own, Placing, State, There},
    records::{Begun, Size},
};
use crate::{Access, Host, script, step::Kept};

/// How much of the stream is sent at once.
const PIECE: usize = 256 * 1024;

/// Where the files go.
#[derive(Clone, Copy, Debug, Default)]
pub struct Target<'t> {
    /// The folder on the server. Without one it is `~/work/` and the name of the folder here, and on an own
    /// server the folder of this computer there and that name.
    pub folder: Option<&'t OsStr>,
    /// Write over what no push has put there. Nothing is removed then.
    pub overwrites: bool,
}

/// What a push would do.
#[derive(Clone, Debug)]
pub struct WouldPush {
    /// The folder on the server.
    pub to: String,
    pub files: u64,
    pub bytes: u64,
    /// How many files of the last push would be removed there, because they are gone here.
    pub removed: u64,
}

/// A push that is whole.
#[derive(Clone, Debug)]
pub struct Pushed {
    pub record: Record,
    /// The folder on the server.
    pub to: String,
    pub files: u64,
    pub bytes: u64,
    pub removed: u64,
}

/// How a copy that did not succeed ended.
struct Ended(CopyOutcome, Refusal);

impl Host<'_> {
    /// Looks at what a push would do, and changes nothing on either side.
    pub async fn would_push(
        &self,
        picked: &Picked,
        target: Target<'_>,
    ) -> Result<WouldPush, Refusal> {
        self.end()?;
        let folder = folder(picked, target, self.work_folder().as_deref())?;
        let there = self
            .access()
            .await?
            .look(&folder)
            .await?
            .map_err(|why| no_folder(&folder, &why))?;
        self.may_push(picked, target, &there)?;
        let id = random::record_id(self.clock.now())?;
        let from = from(picked, &there);
        let own = placing(&id, &there, &from, picked, target).own();
        let (files, bytes) = picked.size();
        Ok(WouldPush {
            to: there.folder,
            files,
            bytes,
            removed: own.removed,
        })
    }

    /// Copies the files. The first time it is asked to stop, it breaks the copy off and lets the server
    /// remove what has arrived. The second time it gives up at once.
    pub async fn push(
        &self,
        picked: &Picked,
        target: Target<'_>,
        progress: &Arc<Progress>,
        asked: &Asked,
    ) -> Result<Pushed, Refusal> {
        self.end()?;
        self.settle_copies()?;
        let folder = folder(picked, target, self.work_folder().as_deref())?;
        let ready = async {
            let access = self.access().await?;
            if target.folder.is_none()
                && let Some(work) = self.work_folder()
            {
                access.make_work_folder(&work).await?;
            }
            // What became of the push before can be asked only until the next one takes its place. When the
            // server does not say it, that one stays unknown.
            if let Some((last, copy)) = self.pushes()?.first()
                && copy.outcome == Some(CopyOutcome::NotKnown)
            {
                let _ = self.has_arrived(last, copy, None).await;
            }
            let mut turn = None;
            loop {
                let there = access.look(&folder).await?;
                let real = match &there {
                    Ok(there) => &there.folder,
                    Err(NoFolder::Moving { folder, .. }) => folder,
                    Err(why) => return Err(no_folder(&folder, why)),
                };
                // The turn first, and then a look that nobody can make untrue.
                if turn.as_ref().is_none_or(|(of, _)| of != real) {
                    // Freed before the next is taken, so that no two pushes wait for each other.
                    drop(turn.take());
                    let (lock, has_waited) = access.turn(real).await?;
                    turn = Some((real.clone(), lock));
                    if has_waited {
                        continue;
                    }
                }
                match (there, turn) {
                    (Ok(there), Some((_, turn))) => return Ok((there, turn)),
                    (Err(NoFolder::Moving { folder, beside }), its) => {
                        let lock = its.as_ref().map(|(_, lock)| lock);
                        access.settle_moving(&folder, &beside, lock).await?;
                        turn = its;
                    }
                    (_, its) => turn = its,
                }
            }
        };
        let (there, turn) = tokio::select! {
            ready = ready => ready?,
            () = asked.reaches(1) => return Err(nothing_copied()),
        };
        self.may_push(picked, target, &there)?;
        self.send(picked, target, (&there, &turn), progress, asked)
            .await
    }

    /// Whether the files may go there.
    fn may_push(&self, picked: &Picked, target: Target<'_>, there: &There) -> Result<(), Refusal> {
        let to = clean(&there.folder);
        if there.is_a_mac
            && let Some((one, other)) = alike(picked)
        {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{one} and {other} differ only in capital letters, and the usual disk of a Mac holds one \
                     file for both"
                ),
                "Rename one of them, then push again",
            ));
        }
        if there.state == State::Full && !target.overwrites {
            return Err(Refusal::new(
                Cause::InTheWay,
                format!("{to} on the server holds something that no push has put there"),
                "Name another folder. Or give --overwrite: files of the same name are written over, and \
                 nothing is removed",
            ));
        }
        let its = &there.last.from;
        let is_another = its.as_slice() != picked.root.as_os_str().as_bytes();
        if there.state == State::Ours && target.folder.is_none() && is_another {
            return Err(Refusal::new(
                Cause::InTheWay,
                format!(
                    "{to} on the server holds the files of another folder of this computer, {}",
                    clean(&String::from_utf8_lossy(its))
                ),
                format!("Name a folder on the server. To replace those files, name that one: {to}"),
            ));
        }
        Ok(())
    }

    async fn send(
        &self,
        picked: &Picked,
        target: Target<'_>,
        (there, turn): (&There, &Lock),
        progress: &Arc<Progress>,
        asked: &Asked,
    ) -> Result<Pushed, Refusal> {
        let from_here = picked.from().to_string_lossy().into_owned();
        let record = self.plan_copy(Direction::Push, from_here, there.folder.clone())?;
        let root = from(picked, there);
        let placing = Placing {
            owner: self.owner_text(&there.folder),
            ..placing(&record.id, there, &root, picked, target)
        };
        let own = placing.own();
        let secret = random::bytes::<16>()?.map(|byte| format!("{byte:02x}"));
        let secret = secret.concat();
        let access = self.access().await?;
        let receive = placing.receive(&secret);
        let mut session = tokio::select! {
            session = access.begin_step(&receive) => session?,
            () = asked.reaches(1) => return Err(nothing_copied()),
        };
        let begun = self.begin_copy(record)?;
        steps::reached("push.recorded");

        let (files, bytes) = picked.size();
        progress.expect(bytes);
        let (out, err) = (Kept::errors(), Kept::errors());
        let to = session.go_and_write(out.sink(), err.sink());
        let stop = Arc::new(AtomicBool::new(false));
        let removed = own.removed;
        let writing = {
            let (picked, progress, stop) = (picked.clone(), progress.clone(), stop.clone());
            spawn_blocking(move || write(to, &picked, &own, &secret, &progress, &stop))
        };
        let gives_up = async {
            asked.reaches(1).await;
            stop.store(true, Ordering::Relaxed);
            tokio::select! {
                () = sleep(access.limits.answer) => {}
                () = asked.reaches(2) => {}
            }
        };
        tokio::select! {
            _ = session.ends() => {}
            () = gives_up => {}
        }
        let ssh = session.said();
        // The writer ends with it, because nobody takes the stream any more.
        drop(session);
        let written = writing
            .await
            .map_err(|e| Refusal::internal(format!("The files could not be sent: {e}")))?;
        let word = out.take_text();
        steps::reached("push.answered");
        let answer = Answer {
            word: word.trim(),
            err: &err.take_text(),
            ssh: &ssh,
            has_stopped: asked.times() > 0,
        };
        match self.judge(&begun, turn, picked, &written, &answer).await {
            Ok(()) => Ok(Pushed {
                record: self.end_copy(begun, CopyOutcome::Whole, Some(Size { files, bytes }))?,
                to: there.folder.clone(),
                files,
                bytes,
                removed,
            }),
            Err(Ended(outcome, why)) => {
                self.end_copy(begun, outcome, None)?;
                Err(why)
            }
        }
    }

    /// Whether the copy is whole. What the server says about that comes first.
    async fn judge(
        &self,
        begun: &Begun,
        turn: &Lock,
        picked: &Picked,
        written: &Written,
        answer: &Answer<'_>,
    ) -> Result<(), Ended> {
        let broken = |why| Err(Ended(CopyOutcome::BrokenOff, why));
        let Body::Copy(copy) = &begun.record.body else {
            return broken(Refusal::internal("The record of a copy is no copy"));
        };
        let to = &copy.to;
        let (word, what) = answer.word.split_once('\n').unwrap_or((answer.word, ""));
        match word {
            "placed" => return Ok(()),
            "stuck" => return Err(Ended(CopyOutcome::NotKnown, stuck(to, answer.err))),
            "in-the-way" => return broken(in_the_way(&picked.entries, to, what)),
            "changed" => return broken(changed(to)),
            "closed" => return broken(no_folder(to, &NoFolder::Closed)),
            "cut" | "failed" => return broken(answer.cut(written)),
            _ => {}
        }
        if !written.may_be_whole {
            return broken(answer.cut(written));
        }
        // The connection broke when everything may have been there already.
        match self.has_arrived(&begun.record, copy, Some(turn)).await {
            Ok(true) => Ok(()),
            Ok(false) => broken(answer.cut(written)),
            Err(why) if why.cause == Cause::CopyBroken => Err(Ended(CopyOutcome::NotKnown, why)),
            Err(why) => Err(Ended(
                CopyOutcome::NotKnown,
                Refusal::new(
                    Cause::ConnectionLost,
                    format!(
                        "The connection broke at the end of the copy, and nobody can tell yet whether it is \
                         whole: {}",
                        why.message
                    ),
                    "Push again, or run a command: both ask the server first",
                ),
            )),
        }
    }
}

impl Access {
    /// Makes the folder of this computer on an own server, before something is put under it.
    pub(crate) async fn make_work_folder(&self, folder: &str) -> Result<(), Refusal> {
        let body = format!("{}work && echo made", script::make_work_folder(folder));
        let said = self.step(&body).await?;
        if said.out.starts_with(b"made") {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NoFolder,
            format!(
                "The work folder {} cannot be used there: a link or a file stands in its place, or the user may \
                 not write there",
                clean(folder)
            ),
            "Name another one in config.toml: folder = \"<path>\"",
        ))
    }

    /// What stands in the folder on the server.
    async fn look(&self, folder: &str) -> Result<Result<There, NoFolder>, Refusal> {
        let said = self.step(&place::look(folder, true)).await?;
        Ok(place::seen(&said.out))
    }
}

/// Two names of a push that a Mac takes for one, because its usual disk does not tell `A` from `a`.
fn alike(picked: &Picked) -> Option<(String, String)> {
    let mut seen = BTreeMap::new();
    for entry in &picked.entries {
        let name = entry.path.to_string_lossy().into_owned();
        if let Some(first) = seen.insert(name.to_lowercase(), name.clone()) {
            return Some((clean(&first), clean(&name)));
        }
    }
    None
}

/// The folder on the server, as it was named or by the name of the one here.
fn folder(picked: &Picked, target: Target<'_>, work: Option<&str>) -> Result<String, Refusal> {
    let usage = |what: String| {
        Refusal::new(
            Cause::Usage,
            what,
            "Name the folder on the server, such as: anyrig push demo . '~/work/demo'",
        )
    };
    let folder = match (target.folder, &picked.name) {
        (Some(folder), _) => folder.to_str().map(str::to_owned),
        (None, Some(name)) => {
            let under = work.unwrap_or("~/work");
            name.to_str().map(|name| format!("{under}/{name}"))
        }
        (None, None) => {
            return Err(usage(format!(
                "{} has no name for the folder on the server",
                picked.root.display()
            )));
        }
    };
    folder
        .filter(|folder| !folder.is_empty() && !folder.chars().any(char::is_control))
        .ok_or_else(|| usage("The folder on the server needs a name of plain text".to_owned()))
}

/// The folder of this computer that the files there belong to. One file goes to those that are there already.
fn from(picked: &Picked, there: &There) -> std::path::PathBuf {
    if picked.is_one_file && there.state == State::Ours {
        return OsStr::from_bytes(&there.last.from).into();
    }
    picked.root.clone()
}

fn placing<'p>(
    id: &'p anyrig_types::id::RecordId,
    there: &'p There,
    from: &'p Path,
    picked: &'p Picked,
    target: Target<'_>,
) -> Placing<'p> {
    Placing {
        id,
        there,
        from,
        entries: &picked.entries,
        keeps_the_rest: picked.is_one_file || target.overwrites,
        overwrites: target.overwrites,
        owner: None,
    }
}

/// Writes the whole stream. Its last entry says that all of it is there.
fn write(
    to: Option<File>,
    picked: &Picked,
    own: &Own,
    secret: &str,
    progress: &Progress,
    stop: &AtomicBool,
) -> Written {
    let mut may_be_whole = false;
    let all = || {
        let to = BufWriter::with_capacity(PIECE, to.ok_or(Broken::There)?);
        let mut stream = Stream::new(to, progress, stop);
        let files = Path::new("files");
        stream.folder(files.as_os_str())?;
        for entry in &picked.entries {
            stream.entry(&picked.root, files.join(&entry.path).as_os_str(), entry)?;
        }
        steps::reached("push.sending");
        for (name, text) in [
            ("last", &own.last),
            ("check", &own.check),
            ("run", &own.run),
        ] {
            stream.own(name, text)?;
        }
        may_be_whole = true;
        stream.own("whole", format!("{secret}\n").as_bytes())?;
        stream.end()?;
        steps::reached("push.sent");
        Ok(())
    };
    let broken = all().err();
    Written {
        broken,
        may_be_whole,
    }
}
