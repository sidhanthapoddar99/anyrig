//! What is left of a command whose end nobody here has seen, and ending it. Nothing ends an own server, so such
//! a command could otherwise go on for ever.

use std::time::Duration;

use anyrig_base::{home::Home, lock::Lock, steps};
use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    record::{Body, EndedBy, Record, Run},
};
use jiff::Timestamp;

use crate::{
    Access, Host, Way,
    run::close,
    script::{self, ALL_GONE, GROUP_GONE, KILLING, RESTARTED, UNKNOWN, What},
    tools,
};

/// What the server says is left of a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remains {
    Nothing,
    /// The server has started again since, so nothing of it can be left.
    Restarted,
    /// These processes, by their numbers.
    These(String),
    /// Nobody can tell, for this reason.
    NotKnown(String),
}

/// A run after somebody looked at it or stopped it.
#[derive(Clone, Debug)]
pub struct StopRun {
    /// Its record as it is now. It is closed when nothing of it is left.
    pub record: Record,
    pub remains: Remains,
}

impl Access {
    /// Looks for what is left of a command, or ends it. It takes the open connection or makes one.
    pub(crate) async fn left_of(
        &self,
        process: u32,
        born: Option<&str>,
        run: &RecordId,
        what: What,
    ) -> Remains {
        let script = script::stop(process, born, run, what);
        // Whoever gives up before the script has come to its end calls a server silent that is still at work.
        let ending = match what {
            What::Look => self.limits.stop,
            What::Wait(most) => most,
            What::End(wait) => wait * 2,
        };
        let most = self.limits.connect + ending + KILLING + self.limits.looks;
        let not_known = |why: &str| Remains::NotKnown(why.to_owned());
        match self.aside(&script, most).await {
            Some(said) => match said.trim() {
                ALL_GONE => Remains::Nothing,
                RESTARTED => Remains::Restarted,
                GROUP_GONE => not_known(
                    "its group of processes has ended, and a server such as a Mac cannot say whether a program \
                     that left the group still runs",
                ),
                "" => not_known("the server cannot say what is left of it"),
                left if left.split_whitespace().any(|word| word == UNKNOWN) => {
                    not_known("the server cannot say what is left of it")
                }
                left if left
                    .split_whitespace()
                    .all(|word| word.parse::<u32>().is_ok()) =>
                {
                    Remains::These(left.to_owned())
                }
                _ => not_known("the server's answer makes no sense"),
            },
            None => not_known("the server gave no answer"),
        }
    }

    /// Runs a short script beside what runs there already, and gives what it printed. Nothing when it did not come
    /// to its end in this time.
    async fn aside(&self, script: &str, most: Duration) -> Option<String> {
        if let Way::Link(over) = &self.way {
            return self.linked_aside(over, script, most).await.ok();
        }
        let mut command = self.ssh();
        Self::remote(&mut command, script);
        let done = tools::run(command, most).await.ok()?;
        done.is_good.then_some(done.out)
    }
}

impl Host<'_> {
    /// Asks the server whether something of this run is left, and closes its record when nothing is.
    pub async fn look_at_run(&self, run: &RecordId) -> Result<StopRun, Refusal> {
        self.ask_of_run(run, What::Look).await
    }

    /// Ends a run with everything that it started, and says what is left. A process is never ended by its number
    /// alone, because the number may belong to another program by now.
    pub async fn stop_run(&self, run: &RecordId) -> Result<StopRun, Refusal> {
        self.ask_of_run(run, What::End(self.limits.stop)).await
    }

    async fn ask_of_run(&self, id: &RecordId, what: What) -> Result<StopRun, Refusal> {
        self.end()?;
        self.settle_runs()?;
        let (record, run) = self.open_run(id)?;
        let Some(process) = &run.process else {
            return Err(Refusal::new(
                Cause::CannotTell,
                format!("Nobody knows which process on the server run {id} was"),
                format!(
                    "Look at it yourself: anyrig exec {} -- ps -ef. When nothing of it is there, close it: anyrig \
                     stop {id} --close",
                    self.record.id
                ),
            ));
        };
        let access = self.access().await?;
        access.connect().await?;
        steps::reached("own.run.asked");
        let ask = async |what| {
            access
                .left_of(process.number, Some(&process.born), id, what)
                .await
        };
        let mut remains = ask(What::Look).await;
        // Whatever was over before anybody asked has an end that nobody saw, also when its limit has passed or
        // somebody wants to stop it. What such a run cost is not known.
        let mut why = EndedBy::NotSeen;
        if matches!(what, What::End(_)) && !matches!(remains, Remains::Nothing | Remains::Restarted)
        {
            if matches!(remains, Remains::These(_)) {
                why = EndedBy::Stop;
            }
            remains = ask(what).await;
        }
        steps::reached("own.run.answered");
        let why = match &remains {
            Remains::Restarted => EndedBy::Restart,
            Remains::Nothing => why,
            Remains::These(_) | Remains::NotKnown(_) => return Ok(StopRun { record, remains }),
        };
        // Another anyrig may still follow it. That one sees its end and its code, and writes both down.
        let Some(_lock) = Lock::try_take(&self.home.lock(id.as_str()))? else {
            return Ok(StopRun { record, remains });
        };
        let mut record = match self.store.get(id)? {
            Some(Row::Sound(record)) if record.is_open() => *record,
            _ => return Ok(StopRun { record, remains }),
        };
        self.close_run(&mut record, self.clock.now(), None, Some(why))?;
        Ok(StopRun { record, remains })
    }

    /// Closes the runs here that nobody follows any more, without asking the server. It is for a server that
    /// somebody forgets and that never answers again, or it could never be forgotten. What they cost stays not
    /// known, because nobody saw their end.
    pub fn leave_lost_runs(&self) -> Result<(), Refusal> {
        self.settle_runs()?;
        for mut record in self.open_runs()? {
            let is_lost = matches!(&record.body, Body::Run(run) if run.lost_at.is_some());
            let Some(_lock) = Lock::try_take(&self.home.lock(record.id.as_str()))? else {
                continue;
            };
            if is_lost {
                self.close_run(&mut record, self.clock.now(), None, Some(EndedBy::NotSeen))?;
            }
        }
        Ok(())
    }

    /// The record of an open run of this computer on this server.
    fn open_run(&self, id: &RecordId) -> Result<(Record, Run), Refusal> {
        let none = |what: String| {
            Err(Refusal::new(
                Cause::NotFound,
                what,
                "See what runs: anyrig ps, and what ran: anyrig history",
            ))
        };
        let Some(Row::Sound(record)) = self.store.get(id)? else {
            return none(format!("There is no run {id}"));
        };
        match &record.body {
            Body::Run(run) if run.server != self.record.id => {
                none(format!("Run {id} is on another server"))
            }
            Body::Run(_) if record.owner != *self.node => none(format!(
                "Run {id} belongs to another computer, {}",
                record.owner
            )),
            Body::Run(run) if run.ended_at.is_none() => {
                let run = run.clone();
                Ok((*record, run))
            }
            Body::Run(_) => none(format!("Run {id} has ended already")),
            _ => none(format!("Record {id} is no run")),
        }
    }

    /// The IDs of the runs of this computer that are open on this server, the oldest first.
    pub fn open_runs(&self) -> Result<Vec<Record>, Refusal> {
        let all = self.store.list(true)?.sound.into_iter();
        Ok(all
            .filter(|record| {
                matches!(&record.body, Body::Run(run) if run.server == self.record.id)
                    && record.owner == *self.node
            })
            .collect())
    }
}

/// Closes a run that nobody follows any more, because a person looked at the server and nothing of it is left.
/// Some servers can never say that themselves. It asks no server and ends nothing. What the run cost stays not
/// known, because nobody saw its end.
pub fn leave_run(
    home: &Home,
    store: &Store,
    node: &NodeId,
    id: &RecordId,
    now: Timestamp,
) -> Result<Record, Refusal> {
    let lock = Lock::try_take(&home.lock(id.as_str()))?;
    // Read under the lock, because its anyrig may just have finished.
    let its = match store.get(id)? {
        Some(Row::Sound(record)) => Some(*record).filter(|record| {
            matches!(record.body, Body::Run(_)) && record.is_open() && record.owner == *node
        }),
        _ => None,
    };
    let Some(mut record) = its else {
        return Err(Refusal::new(
            Cause::NotFound,
            format!("This computer has no open run {id}"),
            "See what runs: anyrig ps",
        ));
    };
    if lock.is_none() {
        return Err(Refusal::new(
            Cause::Busy,
            format!("Another anyrig still follows run {id}"),
            "Press Ctrl+C there, or end it from here: anyrig stop",
        ));
    }
    close(
        home,
        store,
        &mut record,
        (now, None, Some(EndedBy::NotSeen)),
    )?;
    Ok(record)
}
