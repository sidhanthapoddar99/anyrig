//! Starting a server: everything that it needs is looked up first, and then one single request makes it, with
//! its labels and its end. Google deletes it at that time, so at no moment is there a server without an end.

use anyrig_base::budget::{self, Purpose};
use anyrig_provider_contract::{Failure, FailureKind, Machine, Order, Provider};
use anyrig_types::server::Capacity;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::{
    GoogleCloud,
    call::{
        Again,
        refused::{Refused, nothing_started},
        words::is_number,
    },
    price::types::Type,
    server::{
        body::body,
        boot::{request_id, wrapped},
        image::Source,
        labels::{self, google_name},
    },
    zones::room,
};

/// What Google keeps an end for.
pub(crate) const SHORTEST: SignedDuration = SignedDuration::from_secs(30);
pub(crate) const LONGEST: SignedDuration = SignedDuration::from_hours(120 * 24);
const RIGHT: &str = "compute.instances.create";
/// How often a server that Google says it made is asked for, and the time between.
const LOOKS: u32 = 10;
const PAUSE: SignedDuration = SignedDuration::from_secs(3);

/// What a start needs from the project and the region.
pub(crate) struct Needed {
    pub(crate) kind: Type,
    pub(crate) zones: Vec<String>,
    pub(crate) source: Source,
    pub(crate) disk_gib: u64,
    /// Whole seconds, because Google keeps no part of one.
    pub(crate) end: Timestamp,
}

impl GoogleCloud {
    pub(crate) async fn start_server(&self, order: &Order) -> Result<Machine, Failure> {
        // Nothing was started so far, whatever goes wrong here.
        let needed = self.needed(order).await.map_err(nothing_started)?;
        let boot = wrapped(&order.boot)?;
        let mut full = Vec::new();
        for zone in &needed.zones {
            let project = self.caller.login.project().await?;
            let body = body(project, zone, order, &needed, &boot);
            // The same start has the same ID, also from another program, so Google makes one server of it. It goes
            // out once for each zone, and a lost answer is looked for by the engine.
            let request = request_id(&format!("anyrig/{}/{zone}", order.tag));
            let path = format!("projects/{project}/zones/{zone}/instances?requestId={request}");
            let made = self
                .caller
                .change("POST", &path, RIGHT, &body, Again::Never);
            let made = match made.await {
                Ok(operation) => {
                    let place = format!("zones/{zone}");
                    // It may cost money from here on, so nothing about it waits for a turn.
                    let done = self.caller.done(&place, operation, RIGHT);
                    let ended = budget::with(Purpose::End, done).await;
                    if let Err(no) = &ended
                        && !no.failure.may_have_happened()
                        && no.status != 409
                    {
                        budget::with(Purpose::End, self.nothing_stays(order, zone)).await?;
                    }
                    ended
                }
                // It never left this computer, or Google did not take it. So there is nothing to look for, and
                // a question about it could only hide this clear answer.
                Err(no) => Err(no),
            };
            match made {
                Ok(operation) => {
                    let made = self.made(order, zone, &operation);
                    return budget::with(Purpose::End, made).await;
                }
                Err(no) if no.failure.may_have_happened() => return Err(no.into()),
                // Only this record has that name, so an earlier try of this very start made it.
                Err(no) if no.status == 409 => {
                    let why = format!(
                        "A server of this start is in {zone} already: {}",
                        no.failure
                    );
                    return Err(Failure::new(FailureKind::NoAnswer, why));
                }
                Err(no) if no.failure.kind != FailureKind::NoCapacity => return Err(no.into()),
                Err(no) => full.push(format!("{zone}: {}", no.failure.message)),
            }
        }
        let why = format!(
            "No zone of {} has room for {} right now. {}",
            order.region,
            order.server_type,
            full.join(". ")
        );
        Err(Failure::new(FailureKind::NoCapacity, why))
    }

    /// Everything that can be found out before a start, and every refusal that needs no server.
    async fn needed(&self, order: &Order) -> Result<Needed, Refused> {
        let end = self.end_of(order)?;
        crate::price::types::checked(&order.server_type)?;
        let prices = self.prices(&order.region).await?;
        let kind = prices.kind(&order.server_type)?.clone();
        let own = order.wishes.image.as_deref();
        let (place, whole, way_in, source) = tokio::try_join!(
            self.caller.place(&order.region),
            self.caller.whole_project(),
            self.caller.way_in(),
            self.source(&kind, own),
        )?;
        let () = way_in;
        let usual = prices
            .usual_disk(&kind)
            .ok_or_else(|| prices.no_price(&kind.name))?;
        let wished = order.wishes.disk_gib.map_or(0, u64::from);
        let disk_gib = wished.max(usual).max(source.least_gib);
        self.is_agreed(order, &prices, (&kind, usual, disk_gib))?;
        let project = self.caller.login.project().await?;
        let small = room(project, &place, &whole, (&kind, order.capacity), disk_gib);
        if let Some(first) = small.into_iter().next() {
            return Err(first.into());
        }
        let zones = zones(&place.zones(), &kind);
        if zones.is_empty() {
            let why = format!("No zone of {} has the type {}", order.region, kind.name);
            return Err(Failure::new(FailureKind::WrongRegion, why).into());
        }
        Ok(Needed {
            kind,
            zones,
            source,
            disk_gib,
            end,
        })
    }

    /// An end that Google would not keep is refused before anything is asked.
    pub(crate) fn end_of(&self, order: &Order) -> Result<Timestamp, Failure> {
        // Cut and never rounded up, because the end is a promise about money.
        let end =
            Timestamp::from_second(order.end.as_second().max(0)).unwrap_or(Timestamp::UNIX_EPOCH);
        let time = end.duration_since(self.caller.clock.now());
        if (SHORTEST..=LONGEST).contains(&time) {
            return Ok(end);
        }
        let why = "Google keeps an end only between 30 seconds and 120 days from now";
        Err(Failure::new(FailureKind::Unsupported, why).with_fix("Choose another time"))
    }

    /// Whether the person agreed to what this server costs with this disk.
    pub(crate) fn is_agreed(
        &self,
        order: &Order,
        prices: &crate::price::Prices,
        (kind, usual, disk_gib): (&Type, u64, u64),
    ) -> Result<(), Failure> {
        if order.wishes.bid.is_some() {
            let why = "Google Cloud takes no bids: it sets the price of a Spot server itself";
            return Err(
                Failure::new(FailureKind::Unsupported, why).with_fix("Start it without a bid")
            );
        }
        let spot = prices.hour(kind, Capacity::Spot, disk_gib);
        if order.capacity == Capacity::Spot && spot.is_none() {
            return Err(prices.no_price(&kind.name));
        }
        // The most that it can cost, also for Spot, because that price moves.
        let most = prices.hour(kind, Capacity::OnDemand, disk_gib);
        let most = most.ok_or_else(|| prices.no_price(&kind.name))?;
        let refuse = |why: String| {
            Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Look at the price again and agree to it, or choose a smaller disk"))
        };
        match order.wishes.most_per_hour {
            Some(agreed) if most > agreed => refuse(format!(
                "{} with a disk of {disk_gib} GiB can cost {most} an hour, and {agreed} was agreed to",
                kind.name
            )),
            // The offer named the price with the usual disk, so nobody has seen this one.
            None if disk_gib > usual => refuse(format!(
                "{} needs a disk of {disk_gib} GiB, and its price holds one of {usual} GiB",
                kind.name
            )),
            _ => Ok(()),
        }
    }

    /// The server that Google says it made, by its number and with its disk. Whether it is the one that was asked
    /// for is a part of the proof of its end, because a server whose answer was lost comes only through there.
    async fn made(&self, order: &Order, zone: &str, made: &Value) -> Result<Machine, Failure> {
        let project = self.caller.login.project().await?;
        let unclear = |why: &str| {
            let why = format!("Google started a server in {zone}, but {why}");
            Failure::new(FailureKind::NoAnswer, why)
        };
        let number = made["targetId"].as_str().filter(|number| is_number(number));
        let number = number.ok_or_else(|| unclear("its answer names no number"))?;
        let id = format!("{project}/{zone}/{}/{number}", google_name(&order.tag));
        let mut last = unclear("it does not show it with its disk");
        for _ in 0..LOOKS {
            match self.look(&id).await {
                Ok(Some(machine)) if !machine.parts.is_empty() => return Ok(machine),
                Ok(_) => {}
                Err(no) => last = unclear(&no.message),
            }
            self.caller.clock.sleep(PAUSE).await;
        }
        Err(last)
    }

    /// A start that Google took and that failed then can leave a disk behind, and that bills with nobody knowing
    /// of it. Only one that has this start's own label and no server is deleted.
    async fn nothing_stays(&self, order: &Order, zone: &str) -> Result<(), Failure> {
        let name = google_name(&order.tag);
        let left = |disk: &str, why: &Failure| {
            let message = format!(
                "Google refused the start in {zone}, and the disk {disk} may be left there and cost money: {why}"
            );
            Failure::new(FailureKind::NoAnswer, message).with_fix(format!(
                "Look for it, and delete it: gcloud compute disks delete {name} --zone={zone}"
            ))
        };
        let found = self.caller.disk_named(zone, &name).await;
        let disk = match found {
            Ok(Some(disk)) if labels::tag(&disk.labels).as_ref() == Some(&order.tag) => disk,
            Ok(_) => return Ok(()),
            Err(no) => return Err(left(&name, &no.failure)),
        };
        let project = self.caller.login.project().await?;
        let id = disk.id(project, zone);
        let deleted = self.caller.delete_loose(std::slice::from_ref(&id)).await;
        deleted.map_err(|no| left(&id, &no))
    }
}

/// The zones that have the type and work right now, in the order of their names.
pub(crate) fn zones(working: &[&str], kind: &Type) -> Vec<String> {
    let has = |zone: &&&str| kind.zones.iter().any(|one| one == **zone);
    working
        .iter()
        .filter(has)
        .map(|zone| (*zone).to_owned())
        .collect()
}
