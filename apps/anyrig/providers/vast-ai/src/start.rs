//! The start of a rental: one request, and a look at what came of it.
//!
//! The container runs anyrig's own first process, which sets the end, then the keys, and opens ssh last. With
//! Vast.ai's own way to ssh, its program would open the door before that, with a host key that nobody knows and
//! for every key of the account.

use anyrig_base::budget::{self, Purpose};
use anyrig_provider_contract::{Failure, FailureKind, Machine, Order};
use anyrig_types::{money::Usd, server::Capacity};
use jiff::SignedDuration;
use serde_json::{Value, json};

use crate::{
    VastAi,
    call::RENT,
    floor::SPARE,
    instance::Rental,
    label::Label,
    offers::{self, DISK, Listed, not_dearer, number},
    refused::unreadable,
};

/// It is small, and it brings no first process of its own that would get in the way. The driver of the cards
/// comes from the host.
const IMAGE: &str = "ubuntu:24.04";
/// What a bid may be, in dollars an hour.
const BIDS: std::ops::RangeInclusive<f64> = 0.001..=128.0;
/// How often a new rental is looked at until Vast.ai shows it, and how often one that was ended again.
const LOOKS: u32 = 6;
const PAUSE: SignedDuration = SignedDuration::from_secs(5);

/// An offer that may be taken right now.
struct Taken {
    listed: Listed,
    disk: u32,
}

impl VastAi {
    pub(crate) async fn start_rental(&self, order: &Order) -> Result<Machine, Failure> {
        let Some(most) = order.wishes.most_per_hour else {
            let why = "Nobody agreed to a price for an hour, and at Vast.ai it moves by the minute";
            return Err(Failure::new(FailureKind::Unsupported, why));
        };
        let taken = self.checked(order).await;
        let taken = taken.map_err(|mut all| nothing_started(all.remove(0)))?;
        let is_bid = order.capacity == Capacity::Spot;
        let label = Label::new(&order.tag, is_bid, order.end, order.project.as_deref());
        let body = request(order, &taken, &label);
        let path = format!("/api/v0/asks/{}/", taken.listed.number);
        let answer = self.caller.ask(RENT, &path, Some(&body)).await?;
        // Nothing else of the answer is read, because the rental's own key stands in it too.
        let Some(id) = answer["new_contract"].as_u64() else {
            return Err(unreadable(RENT.what, "it names no rental").into());
        };
        drop(answer);
        // It costs money from here on, so nothing about it waits for a turn.
        let Some(rental) = budget::with(Purpose::End, self.shown(id)).await else {
            // It exists, and this is its number. The engine ends it unless it proves its end, and that takes the
            // price that was agreed to.
            return Ok(Machine {
                id: id.to_string(),
                tag: Some(order.tag.clone()),
                pending: true,
                parts: Vec::new(),
                started_at: None,
                price_per_hour: None,
            });
        };
        match other_than_ordered(&rental, &label, order.capacity, most) {
            None => Ok(rental.machine()),
            Some(why) => budget::with(Purpose::End, self.undo(&rental, &label, &why)).await,
        }
    }

    /// Everything that can be known without a start, and every reason against one. Vast.ai has no trial run.
    pub(crate) async fn try_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.checked(order).await.map(drop)
    }

    async fn checked(&self, order: &Order) -> Result<Taken, Vec<Failure>> {
        let mut against = Self::cannot_do(order);
        let taken = match self.offer_of(order).await {
            Ok(taken) => taken,
            Err(why) => {
                against.push(why);
                return Err(against);
            }
        };
        let one = &taken.listed;
        if let Some(most) = order.wishes.most_per_hour {
            against.extend(not_dearer(one, most).err());
        }
        if let Some(bid) = order.wishes.bid {
            against.extend(not_dearer(one, bid).err());
        }
        if order.capacity == Capacity::Spot && one.bid.is_none_or(|bid| !BIDS.contains(&bid)) {
            // Without a bid in the request Vast.ai rents at the full price in silence.
            let why = format!("Vast.ai does not say which bid wins offer {}", one.number);
            against.push(Failure::new(FailureKind::NoAnswer, why));
        }
        let time = order.end.duration_since(self.caller.clock.now());
        if one.lasts < time.saturating_add(SPARE) {
            let why = format!(
                "The owner of offer {} at Vast.ai takes the machine back too soon after that end",
                one.number
            );
            let fix = "Ask for a shorter time, or look for another offer: anyrig types vast-ai";
            against.push(Failure::new(FailureKind::NoCapacity, why).with_fix(fix));
        }
        let credit = async {
            let others = self.caller.rentals().await?;
            let price = one.offer.price_per_hour;
            self.caller.reaches(price, order.end, &others).await
        };
        against.extend(credit.await.err());
        if against.is_empty() {
            Ok(taken)
        } else {
            Err(against)
        }
    }

    /// The offer that the order names, as it is now.
    async fn offer_of(&self, order: &Order) -> Result<Taken, Failure> {
        let number = number(&order.server_type)?;
        let country = offers::country(&order.region)?;
        let disk = order.wishes.disk_gib.map_or(DISK, |gib| gib.max(DISK));
        let listed = self
            .caller
            .offer(self.floor, order.capacity, number, disk)
            .await?;
        // The words before the number stood beside a price, so they have to be the same too.
        let is_same = listed.offer.server_type == order.server_type
            && country.is_none_or(|country| listed.offer.region == country);
        if is_same {
            return Ok(Taken { listed, disk });
        }
        let why = format!(
            "Offer {number} of Vast.ai is a {} in {} now, and not {}",
            listed.offer.server_type, listed.offer.region, order.server_type
        );
        Err(Failure::new(FailureKind::NoCapacity, why).with_fix("Look again: anyrig types vast-ai"))
    }

    fn cannot_do(order: &Order) -> Vec<Failure> {
        let mut all = Vec::new();
        let wishes = &order.wishes;
        if order.capacity == Capacity::Spot && !wishes.is_watched {
            let why = "A rental at Vast.ai that was outbid is only paused: its timer stands still, its disk bills on, \
                       and it cannot end itself. Only the background service of anyrig ends it then, and that one \
                       does not run";
            let failure = Failure::new(FailureKind::Unsupported, why);
            all.push(failure.with_fix("Start it: anyrig service start"));
        }
        let mut add = |why: &str| all.push(Failure::new(FailureKind::Unsupported, why));
        if order.capacity == Capacity::OnDemand && wishes.bid.is_some() {
            add("A bid at Vast.ai is only for Spot");
        }
        if wishes.image.is_some() {
            add("Vast.ai keeps no image or snapshot of an account that a rental could start from");
        }
        if wishes.disk_gib == Some(0) {
            add("A rental at Vast.ai needs a disk");
        }
        all
    }

    /// The new rental, once Vast.ai shows all of it that is compared, or as much as it shows after half a
    /// minute. Nothing when it shows none.
    async fn shown(&self, id: u64) -> Option<Rental> {
        let mut last = None;
        for look in 0..LOOKS {
            if look > 0 {
                self.caller.clock.sleep(PAUSE).await;
            }
            if let Ok(Some(rental)) = self.caller.rental(id).await {
                let is_whole =
                    rental.text.is_some() && rental.price.is_some() && rental.is_bid.is_some();
                last = Some(rental);
                if is_whole {
                    break;
                }
            }
        }
        last
    }

    /// Ends a rental again that is not what was asked for. One that does not go is given back like any other,
    /// because its number has to be written down: without its label nobody would find it again. The engine asks
    /// for its price, its kind and its label once more before it counts as proved, and ends it otherwise.
    async fn undo(&self, rental: &Rental, label: &Label, why: &str) -> Result<Machine, Failure> {
        let id = rental.id;
        for _ in 0..LOOKS {
            // Asked again each time, because an end that was taken is not always done.
            if self.caller.destroy(id).await.is_err() {
                break;
            }
            if matches!(self.caller.is_absent(id).await, Ok(true)) {
                let why = format!("{why}. It was ended again");
                // It was there for some seconds, and Vast.ai counts each of them.
                return Err(Failure::new(FailureKind::NoCapacity, why)
                    .with_fix("Look again: anyrig types vast-ai")
                    .after_it_ran());
            }
            self.caller.clock.sleep(PAUSE).await;
        }
        if rental.label.as_ref() != Some(label) {
            // The engine ends only what carries it. The number comes from the answer to this start, so the rental
            // is ours. When this fails too, the engine names it by its number.
            let _ = self.caller.set_label(id, label).await;
        }
        Ok(Machine {
            tag: Some(label.tag.clone()),
            pending: true,
            ..rental.machine()
        })
    }
}

/// A question before the start that got no answer leaves no rental behind.
fn nothing_started(mut failure: Failure) -> Failure {
    if failure.may_have_happened() {
        failure.kind = FailureKind::Unreachable;
        failure.message = format!("{}. Nothing was started", failure.message);
    }
    failure
}

/// What differs between the rental and what was asked for. Without a price in the request Vast.ai rents at the
/// full price in silence, so nothing of it is taken for granted.
fn other_than_ordered(
    rental: &Rental,
    label: &Label,
    capacity: Capacity,
    most: Usd,
) -> Option<String> {
    let id = rental.id;
    if rental.label.as_ref() != Some(label) {
        return Some(format!("Rental {id} at Vast.ai did not get its label"));
    }
    if rental.is_bid != Some(capacity == Capacity::Spot) {
        return Some(format!(
            "Rental {id} at Vast.ai is not bought as it was asked for, on demand or with a bid"
        ));
    }
    rental.dearer(most)
}

fn request(order: &Order, taken: &Taken, label: &Label) -> Value {
    let mut body = json!({
        "client_id": "me",
        "image": IMAGE,
        "disk": taken.disk,
        "label": label.text(),
        // The container's first process is the engine's text, whole and unread.
        "runtype": "args",
        "args": ["sh", "-c", order.boot],
        "env": { "-p 22:22": "1" },
        "target_state": "running",
        // Without it Vast.ai may make one that is only stopped, and that bills for its disk.
        "cancel_unavail": true,
        "force": false,
    });
    if order.capacity == Capacity::Spot {
        // The lowest that wins now. A higher one would cost more than the price that was shown.
        body["price"] = json!(taken.listed.bid);
    }
    body
}
