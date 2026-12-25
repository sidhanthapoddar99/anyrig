//! A choice in one sentence. It says only what decided, and it is made here once, because two wordings would
//! look like two reasons.

use std::collections::BTreeSet;

use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
    words::{cost, count, left, plain, price},
};
use jiff::{Timestamp, tz::TimeZone};

use super::{
    Allowed, By, Candidate, Choice, Job, LeftOut, NoneFits, Out, Pick, Source, Why, World,
};

const NOT_FROM_IT: &str = "Ask for less, build the image where you need it, or start without it";

/// The day in UTC, because that is how a provider names the last day of a credit.
fn day(at: Timestamp) -> String {
    at.to_zoned_datetime(TimeZone::UTC).date().to_string()
}

/// What a person calls this machine, such as "b8 in birch".
fn name(one: &Candidate, with_region: bool) -> String {
    let place = &one.place;
    let region = if with_region {
        format!(", {}", plain(&place.region))
    } else {
        String::new()
    };
    let paid = match place.capacity {
        Capacity::OnDemand => "",
        Capacity::Spot => " as Spot",
    };
    let (server_type, account) = (plain(&place.server_type), plain(&place.account));
    format!("{server_type} in {account}{region}{paid}")
}

/// The same for all servers of the job, such as "3 × b8 in birch".
fn names(one: &Candidate, job: &Job, with_region: bool) -> String {
    let name = name(one, with_region);
    match job.servers {
        0 | 1 => name,
        servers => format!("{servers} × {name}"),
    }
}

/// Such as "$1.80", "about $0.60", or that a price is missing in it.
fn amount(pick: &Pick) -> String {
    let costs = &pick.costs;
    let one = &pick.candidate;
    match costs.expected {
        Some(more) if pick.paid.is_some() => format!("{} more", cost(more)),
        Some(expected) if expected == costs.most => cost(expected),
        Some(expected) => format!("about {}", cost(expected)),
        None if one.is_spot() && one.now_per_hour.is_none() => format!(
            "at most {}, because nobody knows its Spot price now",
            cost(costs.most)
        ),
        None => format!(
            "at most {} without its traffic, whose price is not known",
            cost(costs.most)
        ),
    }
}

fn beside(pick: &Pick, job: &Job, with_region: bool) -> String {
    let credit = if pick.paid_by.is_some() {
        " from a credit"
    } else {
        ""
    };
    format!(
        "{} for {}{credit}",
        names(&pick.candidate, job, with_region),
        amount(pick)
    )
}

fn why(choice: &Choice, job: &Job, is_whole: bool) -> String {
    let expires = choice.chosen.paid_by.as_ref();
    let expires = expires
        .map(|credit| day(credit.expires))
        .unwrap_or_default();
    let traffic = job
        .traffic_out_gib
        .map_or_else(String::new, |gib| format!(", with {gib} GiB sent out"));
    let traffic = if job.sends.is_empty() {
        traffic
    } else {
        traffic + ", with the traffic of its saves"
    };
    match choice.why {
        Why::PaidAlready => {
            let its = choice.chosen.paid.as_ref();
            let its = its.map(|its| format!("{} {}", plain(&its.kind), plain(&its.id)));
            format!(
                "it has a free place in your {}, which you pay for already",
                its.unwrap_or_default()
            )
        }
        Why::CreditExpiresFirst => format!("its credit expires first, on {expires}"),
        Why::Credit => format!("its credit covers the job and expires on {expires}"),
        Why::Cheapest if is_whole => format!("it is the cheapest that fits{traffic}"),
        Why::Cheapest => format!("it is the cheapest that fits of those with a price{traffic}"),
        Why::OnlyOne => "it is the only one that fits".to_owned(),
        Why::Named => match job.account.as_ref().map(|its| its.by) {
            Some(By::Config) => "config.toml names the account that pays".to_owned(),
            _ => "you named the account".to_owned(),
        },
    }
}

/// Such as "c8 in cedar for $1.80, because its credit expires first, on 2027-01-20; next best is b8 in birch for
/// $1.20 from a credit." Whose machine it is, what its end leaves and who could not be compared follow, because a
/// person has to hear all of it.
pub fn says(choice: &Choice, job: &Job, world: &World) -> String {
    let missing = not_compared(&choice.left_out, world);
    let regions = choice.in_many_regions;
    let chosen = &choice.chosen;
    let mut text = format!(
        "{} for {}, because {}",
        names(&chosen.candidate, job, regions),
        amount(chosen),
        why(choice, job, missing.is_empty())
    );
    if let Some(next) = &choice.next {
        let what = match choice.why {
            Why::PaidAlready => ", so it goes before",
            _ => "; next best is",
        };
        text += &format!("{what} {}", beside(next, job, regions));
    }
    if let Some(other) = &choice.otherwise {
        let without = match job.account.as_ref().map(|its| its.by) {
            Some(By::Config) => "with --account any",
            _ => "without --account",
        };
        text += &format!("; {without} it would be {}", beside(other, job, regions));
    }
    text += ".";
    if let Some(from) = &job.from {
        text += &format!(" {}.", starts_from(from, world));
    }
    let its = &chosen.candidate;
    if chosen.paid.is_some() {
        text += &format!(
            " The caps still count its full price, {}.",
            cost(chosen.costs.most)
        );
    }
    if its.is_spot() {
        text += &as_spot(choice, job);
    }
    if its.is_session {
        text += " It is a session and no server: nobody can log in with ssh, and the provider may take it away at \
                 any time.";
    }
    if let Some(host) = &its.host {
        text += &format!(" Whose machine it is: {}.", plain(host));
    }
    if let Some(after) = its.after_end_per_hour {
        text += &format!(
            " After its own end it costs {} until anyrig deletes it.",
            price(after)
        );
    }
    if !missing.is_empty() {
        text += &format!(" Not compared: {}.", missing.join("; "));
    }
    text
}

/// What a person has to know of a Spot server: both prices, and that it can go at any moment.
fn as_spot(choice: &Choice, job: &Job) -> String {
    let (its, costs) = (&choice.chosen.candidate, &choice.chosen.costs);
    let hour = |price_per_hour: Option<_>| price_per_hour.map_or_else(String::new, price);
    let now = match its.now_per_hour {
        Some(_) => format!("As Spot an hour costs {} now", hour(its.now_per_hour)),
        None => "Nobody knows what an hour costs as Spot now".to_owned(),
    };
    let warns = if its.gives_notice {
        "announces that shortly before"
    } else {
        "gives no warning before it"
    };
    let each = if job.servers > 1 { " for each" } else { "" };
    let mut text = format!(
        " {now}{each}, and it can rise to {}, the price on demand. So {} is set aside. {} may take it back at any \
         time and {warns}.",
        hour(its.price_per_hour),
        cost(costs.most),
        plain(&its.place.provider)
    );
    if choice.falls_back {
        text += " When it is gone by the start, the same one on demand takes its place.";
    }
    text
}

/// Where the image lies, and who is out for that. A person who asked for every account has to hear why only one
/// was looked at.
fn starts_from(from: &Source, world: &World) -> String {
    let out = world.closed.iter();
    let out = out.filter(|one| one.out == Out::ImageElsewhere);
    let out: BTreeSet<_> = out.map(|one| plain(&one.account)).collect();
    let mut text = format!(
        "It starts from {}, which lies only in {}, {}",
        plain(&from.called),
        plain(&from.owner),
        plain(&from.region)
    );
    if !out.is_empty() {
        let out: Vec<_> = out.into_iter().collect();
        text += &format!(". Left out for that: {}", out.join(", "));
    }
    text
}

/// The accounts that this choice says nothing about, each with its reason. Without them a cheaper one may be missing
/// and nobody would know.
fn not_compared(left_out: &[LeftOut], world: &World) -> Vec<String> {
    let old = left_out
        .iter()
        .map(|one| (&one.candidate.place.account, &one.out));
    let closed = world.closed.iter().map(|one| (&one.account, &one.out));
    let says = closed.chain(old).filter_map(|(account, out)| {
        let account = plain(account);
        Some(match out {
            Out::NoAnswer | Out::TooOld => format!("{account} gave no new answer"),
            Out::NoPrice => format!("{account} has types whose price in dollars nobody knows"),
            Out::Strangers => format!(
                "{account} has the machines of strangers, and only --account {account} or the project's \
                 anyrig.toml allows them"
            ),
            Out::Session => format!(
                "{account} gives sessions and no servers, and only --account {account} allows them"
            ),
            _ => return None,
        })
    });
    says.collect::<BTreeSet<_>>().into_iter().collect()
}

/// Why nothing can run it, with the one thing that would help most.
pub fn none_fits(none: &NoneFits, job: &Job, world: &World) -> Refusal {
    let refusal = |cause, why: &str, fix: &str| {
        Refusal::new(cause, format!("No machine fits, because {why}"), fix)
    };
    // The first of those that are as close.
    let shut = world.closed.iter().rev();
    let shut = shut.max_by_key(|one| one.out.closeness());
    let closest = none.closest.as_ref();
    match (shut, closest) {
        (Some(shut), its) if its.is_none_or(|its| shut.out.closeness() > its.out.closeness()) => {
            let Refusal {
                cause,
                message,
                fix,
            } = &shut.why;
            if shut.out == Out::Refused {
                return shut.why.clone();
            }
            refusal(*cause, message.trim_end_matches('.'), fix)
        }
        (_, Some(closest)) => {
            let (cause, fix) = help(&closest.out);
            let fix = match (&closest.out, &job.from) {
                // It lies in one region, so no other one helps.
                (Out::DoesNotFit, Some(_)) => NOT_FROM_IT,
                _ => fix,
            };
            refusal(cause, &stopped(closest, job), fix)
        }
        (_, None) => nothing_offered(job),
    }
}

fn nothing_offered(job: &Job) -> Refusal {
    if let Some(from) = &job.from {
        let what = match &job.server_type {
            Some(name) => plain(name),
            None => "a machine".to_owned(),
        };
        return Refusal::new(
            Cause::WrongRegion,
            format!(
                "No machine fits, because {} lies only in {}, {}, and {what} cannot be rented there",
                plain(&from.called),
                plain(&from.owner),
                plain(&from.region)
            ),
            NOT_FROM_IT,
        );
    }
    let what = match (&job.server_type, job.capacity) {
        (Some(name), _) => format!("no account can rent {} there", plain(name)),
        (None, Allowed::Only(Capacity::Spot)) => "no account has a Spot price there".to_owned(),
        (None, _) => "no account has a machine to rent there".to_owned(),
    };
    Refusal::new(
        Cause::WrongRegion,
        format!("No machine fits, because {what}"),
        "Look in every region: anyrig types --region any",
    )
}

fn stopped(closest: &LeftOut, job: &Job) -> String {
    let its = name(&closest.candidate, false);
    match &closest.out {
        Out::ProjectForbids => {
            format!("the project file does not allow the provider of {its}")
        }
        Out::NotBuilt => format!("this version of anyrig cannot use {its}"),
        Out::Strangers => format!("{its} is a stranger's machine, and nobody named it"),
        Out::Session => format!("{its} is a session and no server, and nobody named it"),
        Out::RegionOff => format!("the region of {its} is not turned on for the account"),
        Out::DoesNotFit => match &job.from {
            Some(from) => lacks_for(from, job),
            None => format!("none is certain to have {}", job.need.text()),
        },
        Out::ImageElsewhere => format!("the image does not lie in the account of {its}"),
        Out::NoSuchDisk(gib) => {
            format!("{its} is not sold with a disk of {gib} GiB, which the image needs")
        }
        Out::NeedsService => format!(
            "the provider of {its} only pauses a Spot server when it takes it back, so its disk bills on, and the \
             background service that ends it then does not run"
        ),
        Out::NoAnswer => format!("the provider of {its} did not answer"),
        Out::TooOld => format!("the price of {its} is old, and its provider did not answer"),
        Out::NoPrice => format!("nobody knows what {its} costs in dollars"),
        Out::OnlySoMany(most) => format!(
            "{its} is one certain machine, so no more than {} can come of it",
            count(*most as usize, "server")
        ),
        Out::QuotaFull(quota) => format!(
            "the quota \"{}\" has room for {} of the {} that this needs, of {its}",
            plain(&quota.name),
            quota.fits,
            count(job.servers as usize, "server")
        ),
        Out::EndsTooSoon => {
            let until = closest.candidate.until;
            let until = until.map(|at| at.duration_since(job.start).as_mins().max(0));
            let until = usize::try_from(until.unwrap_or(0)).unwrap_or(0);
            format!(
                "{its} is let only for {} more, and the job runs longer",
                count(until, "minute")
            )
        }
        Out::Refused => format!("every start of {its} is refused"),
        Out::NoCap => format!(
            "no cap on spending covers {its}, at {}",
            closest
                .candidate
                .price_per_hour
                .map_or_else(String::new, price)
        ),
        Out::Cap { cap, left: rest } => format!(
            "the cheapest one, {its}, costs {} and {cap} has {} left",
            cost(closest.costs.most),
            left(*rest)
        ),
    }
}

/// Why nothing beside this image has what the job needs.
fn lacks_for(from: &Source, job: &Job) -> String {
    let arch = from
        .arch
        .map(|arch| format!("the processor {}", arch.word()));
    let need = Some(job.need.text()).filter(|need| !need.is_empty());
    let what: Vec<_> = arch.into_iter().chain(need).collect();
    format!(
        "{} starts only in {}, {}, and nothing there is certain to have {}",
        plain(&from.called),
        plain(&from.owner),
        plain(&from.region),
        what.join(" and ")
    )
}

/// The cause for a program, and what would help most.
fn help(out: &Out) -> (Cause, &'static str) {
    match out {
        Out::ProjectForbids => (
            Cause::Project,
            "Add the provider to the `providers` of the project's anyrig.toml",
        ),
        Out::NotBuilt => (Cause::Unsupported, "Name an account of another provider"),
        Out::ImageElsewhere => (
            Cause::NoImage,
            "Name the account of the image with --account",
        ),
        Out::NoSuchDisk(_) => (
            Cause::NoCapacity,
            "Take another type, or build the image on a server with a smaller disk",
        ),
        Out::NeedsService => (
            Cause::Unsupported,
            "Start it with anyrig service start, and keep this computer on. Or ask for one on demand",
        ),
        Out::Strangers | Out::Session => (Cause::NotOptedIn, "Name its account with --account"),
        Out::RegionOff => (
            Cause::WrongRegion,
            "Turn the region on at the provider, or look in another one: --region <region>",
        ),
        Out::DoesNotFit => (
            Cause::WrongRegion,
            "Ask for less, or look in every region: --region any",
        ),
        Out::NoAnswer | Out::TooOld => (Cause::Unreachable, "Ask again when the provider answers"),
        Out::NoPrice => (
            Cause::CannotTell,
            "Say what one unit is worth to you in the table [rates] of config.toml",
        ),
        Out::EndsTooSoon => (Cause::NoCapacity, "Ask for a shorter time"),
        Out::OnlySoMany(_) => (
            Cause::NoCapacity,
            "Start each server by itself, and choose another type for each",
        ),
        Out::QuotaFull(_) => (
            Cause::QuotaFull,
            "Ask for less, end another server, or ask the provider for more: anyrig quotas",
        ),
        Out::Refused => (Cause::CapReached, "Name another account"),
        Out::NoCap => (
            Cause::NoCap,
            "Set caps.day in config.toml, the most dollars that you spend in 24 hours",
        ),
        Out::Cap { .. } => (
            Cause::CapReached,
            "Ask for a shorter time, end a server you no longer need, or raise that cap",
        ),
    }
}
