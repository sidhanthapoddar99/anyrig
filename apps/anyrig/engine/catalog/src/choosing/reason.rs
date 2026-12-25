//! A choice in one sentence. It says only what decided, and it is made here once, because two wordings would
//! look like two reasons.

use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
    words::{cost, count, left, plain, price},
};
use jiff::{Timestamp, tz::TimeZone};

use super::{
    Allowed, By, Candidate, Choice, Costs, Job, LeftOut, NoneFits, Out, Pick, Place, Why, World,
};

/// The day in UTC, because that is how a provider names the last day of a credit.
fn day(at: Timestamp) -> String {
    at.to_zoned_datetime(TimeZone::UTC).date().to_string()
}

/// What a person calls this machine, such as "b8 in birch" or "your own server desk".
fn name(one: &Candidate, with_region: bool) -> String {
    match &one.place {
        Place::Own { server, .. } => format!("your own server {}", plain(server)),
        Place::Rented {
            account,
            region,
            server_type,
            capacity,
            ..
        } => {
            let region = if with_region {
                format!(", {}", plain(region))
            } else {
                String::new()
            };
            let paid = match capacity {
                Capacity::OnDemand => "",
                Capacity::Spot => " as Spot",
            };
            format!("{} in {}{region}{paid}", plain(server_type), plain(account))
        }
    }
}

/// Such as "$1.80", "about $0.60", or that the traffic is missing in it.
fn amount(costs: &Costs) -> String {
    match costs.expected {
        Some(expected) if expected == costs.most => cost(expected),
        Some(expected) => format!("about {}", cost(expected)),
        None => format!(
            "at most {} without its traffic, whose price is not known",
            cost(costs.most)
        ),
    }
}

fn upper(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        // The provider's own word for a type stays as it is.
        if text.starts_with("your own server") {
            first.to_uppercase().chain(letters).collect()
        } else {
            text.to_owned()
        }
    })
}

fn beside(pick: &Pick, with_region: bool) -> String {
    let credit = if pick.paid_by.is_some() {
        " from a credit"
    } else {
        ""
    };
    format!(
        "{} for {}{credit}",
        name(&pick.candidate, with_region),
        amount(&pick.costs)
    )
}

fn why(choice: &Choice, job: &Job) -> String {
    let expires = choice.chosen.paid_by.as_ref();
    let expires = expires
        .map(|credit| day(credit.expires))
        .unwrap_or_default();
    let traffic = job
        .traffic_out_gib
        .map_or_else(String::new, |gib| format!(", with {gib} GiB sent out"));
    match choice.why {
        Why::OwnServer
            if choice
                .chosen
                .costs
                .expected
                .is_some_and(|its| its.micros() == 0) =>
        {
            "it has what you need and is free".to_owned()
        }
        Why::OwnServer => "your own servers come first".to_owned(),
        Why::CreditExpiresFirst => format!("its credit expires first, on {expires}"),
        Why::Credit => format!("its credit covers the job and expires on {expires}"),
        Why::Cheapest => format!("it is the cheapest that fits{traffic}"),
        Why::OnlyOne => "it is the only one that fits".to_owned(),
        Why::Named => match job.account.as_ref().map(|its| its.by) {
            Some(By::Config) => "config.toml names the account that pays".to_owned(),
            _ => "you named the account".to_owned(),
        },
    }
}

/// Such as "c8 in cedar for $1.80, because its credit expires first, on 2027-01-20; next best is b8 in birch for
/// $1.20 from a credit." Whose machine it is and what its end leaves follow, because a person has to hear both.
pub fn says(choice: &Choice, job: &Job) -> String {
    let regions = choice.in_many_regions;
    let chosen = &choice.chosen;
    let mut text = format!(
        "{} for {}, because {}",
        upper(&name(&chosen.candidate, regions)),
        amount(&chosen.costs),
        why(choice, job)
    );
    if let Some(next) = &choice.next {
        text += &format!("; next best is {}", beside(next, regions));
    }
    if let Some(other) = &choice.otherwise {
        let without = match job.account.as_ref().map(|its| its.by) {
            Some(By::Config) => "with --account any",
            _ => "without --account",
        };
        text += &format!("; {without} it would be {}", beside(other, regions));
    }
    text += ".";
    let its = &chosen.candidate;
    if let Some(host) = &its.host {
        text += &format!(" Whose machine it is: {}.", plain(host));
    }
    if let Some(after) = its.after_end_per_hour {
        text += &format!(
            " After its own end it costs {} until anyrig deletes it.",
            price(after)
        );
    }
    text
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
            refusal(cause, &stopped(closest, job), fix)
        }
        (_, None) => nothing_offered(job),
    }
}

fn nothing_offered(job: &Job) -> Refusal {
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
        Out::RegionOff => format!("the region of {its} is not turned on for the account"),
        Out::DoesNotFit => format!("none is certain to have {}", job.need.text()),
        Out::TooOld => format!("the price of {its} is old, and its provider did not answer"),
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
            price(closest.candidate.price_per_hour)
        ),
        Out::Cap { cap, left: rest } => format!(
            "the cheapest one, {its}, costs {} and {cap} has {} left",
            cost(closest.costs.most),
            left(*rest)
        ),
        Out::Busy => format!("{its} is busy"),
        Out::NotReachable => format!("{its} does not answer"),
    }
}

/// The cause for a program, and what would help most.
fn help(out: &Out) -> (Cause, &'static str) {
    match out {
        Out::ProjectForbids => (
            Cause::Project,
            "Add the provider to the `providers` of the project's anyrig.toml",
        ),
        Out::NotBuilt => (Cause::Unsupported, "Name an account of another provider"),
        Out::Strangers => (Cause::NotOptedIn, "Name its account with --account"),
        Out::RegionOff => (
            Cause::WrongRegion,
            "Turn the region on at the provider, or look in another one: --region <region>",
        ),
        Out::DoesNotFit => (
            Cause::WrongRegion,
            "Ask for less, or look in every region: --region any",
        ),
        Out::TooOld => (Cause::Unreachable, "Ask again when the provider answers"),
        Out::EndsTooSoon => (Cause::NoCapacity, "Ask for a shorter time"),
        Out::Refused => (Cause::CapReached, "Name another account"),
        Out::NoCap => (
            Cause::NoCap,
            "Set caps.day in config.toml, the most dollars that you spend in 24 hours",
        ),
        Out::Cap { .. } => (
            Cause::CapReached,
            "Ask for a shorter time, end a server you no longer need, or raise that cap",
        ),
        Out::Busy => (
            Cause::Busy,
            "Wait until it is free, or name an account to rent from",
        ),
        Out::NotReachable => (Cause::NoConnection, "Check that the server is on"),
    }
}
