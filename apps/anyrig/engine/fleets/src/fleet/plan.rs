//! What a fleet would be, what it can cost, and its beginning.

use std::path::PathBuf;

use anyrig_access::Picked;
use anyrig_actions::{
    Engine,
    need::Need,
    start,
    types::{Wish, cheapest},
};
use anyrig_base::{random, steps};
use anyrig_caps::Room;
use anyrig_lifecycle::Request;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    words::count,
};
use jiff::SignedDuration;

use crate::{
    fleet::{
        Fleet, FleetState, MOST, Work, WorkKind,
        store::{Task, TaskState, put},
        work::place,
    },
    kept,
};

/// What somebody asks for.
#[derive(Clone, Debug)]
pub struct Wanted {
    /// The kind of each member, as for one server. Its name is the fleet's.
    pub server: start::Wanted,
    /// What a member needs instead of a type.
    pub need: Option<Need>,
    pub count: u32,
    /// All of them when nobody says.
    pub at_least: Option<u32>,
    /// It has no default, because a fleet may start servers while nobody looks.
    pub max_usd: Usd,
    pub replaces: u32,
    pub work: Work,
    /// The command, for work that has one.
    pub command: Vec<String>,
    /// One line for each task, when the work is a list of them.
    pub tasks: Vec<String>,
}

/// What it comes to, before anybody agrees.
#[derive(Clone, Debug)]
pub struct Plan {
    pub fleet: Fleet,
    pub tasks: Vec<Task>,
    /// The most that one member can cost until the end.
    pub most_for_one: Usd,
    /// The same for all that start first. The fleet's own limit is above it, and also covers what replaces a
    /// lost one.
    pub most: Usd,
    /// What is left of each cap once one member has its money.
    pub rooms: Vec<Room>,
    /// How many of the members the caps have room for now.
    pub fits: u32,
}

fn usage(what: impl Into<String>, fix: impl Into<String>) -> Refusal {
    Refusal::new(Cause::Usage, what, fix)
}

/// Works out what the fleet would be, and refuses what its start would refuse. It writes nothing, and asks the
/// provider only for its prices.
pub async fn plan(engine: &Engine, wanted: &Wanted) -> Result<Plan, Refusal> {
    let at_least = wanted.at_least.unwrap_or(wanted.count);
    if wanted.count == 0 || wanted.count > MOST {
        let fix = format!("Ask for 1 to {MOST}");
        return Err(usage(
            format!("A fleet of {} servers cannot be started", wanted.count),
            fix,
        ));
    }
    if at_least == 0 || at_least > wanted.count {
        let fix = format!("Give a number from 1 to {}", wanted.count);
        return Err(usage(
            format!(
                "At least {at_least} of {} servers makes no sense",
                wanted.count
            ),
            fix,
        ));
    }
    let tasks = tasks(wanted)?;
    if let Some(folder) = &wanted.work.push {
        // Looked at now, because nobody may be there when the members are up.
        Picked::of(&PathBuf::from(folder))?;
    }
    if let Some((_, into)) = &wanted.work.pull {
        is_free(into, &tasks)?;
    }
    let (account, request, most_for_one, rooms, price) = one(engine, wanted).await?;
    let each = std::iter::repeat_n(most_for_one, wanted.count as usize);
    let most = anyrig_caps::sum(each)?;
    if most > wanted.max_usd {
        return Err(Refusal::new(
            Cause::CapReached,
            format!(
                "{} could cost {most} until their end, and the limit is {}",
                count(wanted.count as usize, "server"),
                wanted.max_usd
            ),
            "Ask for fewer servers, a shorter time or a cheaper type, or raise the limit",
        ));
    }
    let fits = fits(&rooms, most_for_one, wanted.count);
    if fits < at_least {
        return Err(Refusal::new(
            Cause::CapReached,
            format!(
                "The caps have room for {fits} of these servers now, and at least {at_least} are needed. Each \
                 one could cost {most_for_one}"
            ),
            "Ask for fewer servers or a shorter time, or raise the cap. See what is left: anyrig up --dry-run",
        ));
    }
    let now = engine.now();
    let end = now
        .checked_add(request.time)
        .map_err(|_| usage("That time is too long", "Give fewer hours"))?;
    let login = &engine.config.accounts[&account];
    let file = engine.config.project.clone();
    let folder = file.is_some().then(std::env::current_dir);
    let folder = folder.transpose().ok().flatten();
    let fleet = Fleet {
        id: random::record_id(now)?,
        name: request.name,
        description: request.description,
        project: request.project,
        labels: request.labels,
        provider: login.provider.clone(),
        account,
        profile: request.profile,
        region: request.region,
        server_type: request.server_type,
        capacity: request.capacity,
        wanted: wanted.count,
        at_least,
        time: request.time,
        end,
        price_per_hour: price,
        max_usd: wanted.max_usd,
        replaces: wanted.replaces,
        failed: 0,
        state: FleetState::Starting,
        why: None,
        not_ended: None,
        work: wanted.work.clone(),
        file,
        folder: folder.map(|folder| folder.to_string_lossy().into_owned()),
        created_at: now,
        changed_at: now,
    };
    Ok(Plan {
        fleet,
        tasks,
        most_for_one,
        most,
        rooms,
        fits,
    })
}

/// Refuses a folder that holds something under the number of a task already. It would look like what this fleet
/// brought, and a pull writes over nothing.
fn is_free(into: &str, tasks: &[Task]) -> Result<(), Refusal> {
    let mut places = tasks.iter().map(|task| place(into, task.number));
    let Some(taken) = places.find(|place| place.symlink_metadata().is_ok()) else {
        return Ok(());
    };
    Err(Refusal::new(
        Cause::InTheWay,
        format!(
            "{} is there already, and the files of a task would go there",
            taken.display()
        ),
        "Name a new folder with --into, or move the old one away",
    ))
}

/// The account, and what one member is and costs.
async fn one(
    engine: &Engine,
    wanted: &Wanted,
) -> Result<(String, Request, Usd, Vec<Room>, Usd), Refusal> {
    let mut server = wanted.server.clone();
    let (account, region) = server
        .place(&engine.config)
        .map_err(|wrong| wrong.refusal)?;
    let login = &engine.config.accounts[&account];
    let provider = engine.provider(&login.provider, &login.profile)?;
    let life = engine.life(&*provider);
    if let Some(need) = &wanted.need {
        let wish = Wish {
            need,
            region: &region,
            capacity: server.capacity,
            key: None,
        };
        server.server_type = Some(cheapest(&life, wish).await?);
    }
    // Neither belongs to one member: the limit is the fleet's, and each member gets a key of its own.
    (server.max_usd, server.key) = (None, None);
    let request = server.request(&engine.config);
    let (account, request) = request.map_err(|wrong| wrong.refusal)?;
    let quote = life.quote(&request).await?;
    let its = quote.record.server().map(|server| server.price_per_hour);
    let (Some(most), Some(price)) = (quote.most, its) else {
        return Err(Refusal::internal("A quote for one member has no price"));
    };
    Ok((account, request, most, quote.rooms, price))
}

/// How many servers of this cost have room under every cap, when one has its money already.
fn fits(rooms: &[Room], each: Usd, wanted: u32) -> u32 {
    let more = rooms.iter().map(|room| {
        let times = room.left.micros().checked_div(each.micros());
        times.map_or(wanted, |times| u32::try_from(times).unwrap_or(u32::MAX))
    });
    more.min().unwrap_or(wanted).saturating_add(1).min(wanted)
}

/// The tasks that the work comes to.
fn tasks(wanted: &Wanted) -> Result<Vec<Task>, Refusal> {
    let task = |number: u32, words: Vec<String>, member| Task {
        number,
        words,
        member,
        state: TaskState::Waiting,
        server: None,
        unit: None,
        tries: 0,
        failures: 0,
        code: None,
        ended_at: None,
        fetched: false,
    };
    let command = &wanted.command;
    let has_program = command
        .first()
        .is_some_and(|name| !name.is_empty() && !name.starts_with('-'));
    match wanted.work.kind {
        WorkKind::None if command.is_empty() => {
            if wanted.work.pull.is_some() {
                return Err(usage(
                    "Files come back after a task, and this fleet has none",
                    "Give the work with --each or --tasks, or fetch the files with anyrig pull",
                ));
            }
            Ok(Vec::new())
        }
        WorkKind::None => Err(usage(
            "There is a command, and nobody said how the servers share it",
            "Add --each to run it once on every server, or --tasks FILE to run it once for each line",
        )),
        _ if !has_program => Err(usage(
            "No program was named to run on the servers",
            "Give it behind two dashes, such as: anyrig fleets start bench --each -- ./bench.sh",
        )),
        WorkKind::Each => Ok((1..=wanted.count)
            .map(|number| task(number, command.clone(), Some(number)))
            .collect()),
        WorkKind::Tasks => {
            if wanted.tasks.is_empty() {
                return Err(usage(
                    "The file with the tasks has no line",
                    "Write one task on each line",
                ));
            }
            let words = |line: &String| [command.clone(), vec![line.clone()]].concat();
            Ok((1..)
                .zip(&wanted.tasks)
                .map(|(number, line)| task(number, words(line), None))
                .collect())
        }
    }
}

/// Writes the fleet down. From here on the person's yes stands in its record, and [`look`](super::look) starts
/// the members. A program that stops in between leaves a fleet that the next look goes on with.
pub fn begin(engine: &Engine, plan: &Plan) -> Result<Fleet, Refusal> {
    let mut fleet = plan.fleet.clone();
    // The answer to the question may have taken a while, and the time counts from now.
    let now = engine.now();
    (fleet.created_at, fleet.changed_at) = (now, now);
    fleet.end = now
        .checked_add(fleet.time)
        .map_err(|_| usage("That time is too long", "Give fewer hours"))?;
    engine.store.write(|change| {
        kept::put(change, &fleet)?;
        for task in &plan.tasks {
            put(change, &fleet.id, task)?;
        }
        Ok(())
    })?;
    steps::reached("fleet.recorded");
    Ok(fleet)
}

impl Fleet {
    /// The request for one member. The first ones get the whole time, and a later one what is left of it.
    pub(crate) fn request(
        &self,
        number: u32,
        attempt: u32,
        time: SignedDuration,
        max_usd: Option<Usd>,
    ) -> Request {
        let mut labels = self.labels.clone();
        // The label that every tool reads. The fleet itself never trusts it.
        labels
            .entry("fleet".to_owned())
            .or_insert_with(|| self.name.clone());
        Request {
            name: format!("{}-{number}", self.name),
            description: self.description.clone(),
            project: self.project.clone(),
            labels,
            profile: self.profile.clone(),
            server_type: self.server_type.clone(),
            region: self.region.clone(),
            capacity: self.capacity,
            time,
            max_usd,
            key: Some(self.key(number, attempt)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(left: u64) -> Room {
        Room {
            account: None,
            project: None,
            span: anyrig_caps::Span::Day,
            cap: Usd::from_micros(100),
            left: Usd::from_micros(left),
        }
    }

    #[test]
    fn the_smallest_cap_says_how_many_fit() {
        let each = Usd::from_micros(10);
        assert_eq!(fits(&[], each, 5), 5);
        assert_eq!(fits(&[room(0)], each, 5), 1);
        assert_eq!(fits(&[room(35), room(19)], each, 5), 2);
        assert_eq!(fits(&[room(900)], each, 5), 5);
        // A free server takes nothing of a cap.
        assert_eq!(fits(&[room(0)], Usd::ZERO, 5), 5);
    }
}
