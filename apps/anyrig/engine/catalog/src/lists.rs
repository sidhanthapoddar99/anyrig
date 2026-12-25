//! The kept lists: one for each login and region, whole and with its age.

use anyrig_provider_contract::Offer;
use anyrig_store::{
    Store,
    catalog::{ListKey, ListRow, OfferRow},
};
use anyrig_types::{cause::Refusal, gpu, specs::Specs};
use jiff::{SignedDuration, Timestamp};

use crate::history;

/// What an account's provider said last for a region, or why it said nothing.
#[derive(Clone, Debug)]
pub struct List {
    pub row: ListRow,
    pub offers: Vec<OfferRow>,
}

/// An offer as it is kept, with the one name of its GPU.
pub fn row(offer: Offer) -> OfferRow {
    let more = offer.more;
    let gpus = offer.specs.gpus.map(|mut gpus| {
        gpus.model = gpus.model.as_deref().map(gpu::name);
        gpus
    });
    OfferRow {
        region: offer.region,
        server_type: offer.server_type,
        capacity: offer.capacity,
        price: offer.price_per_hour,
        now: more.now_per_hour,
        specs: Specs {
            gpus,
            ..offer.specs
        },
        traffic_out: more.traffic_out_per_gib,
        least: more.least,
        after_end: more.after_end_per_hour,
        until: more.until,
        host: more.host,
        as_of: offer.as_of,
    }
}

/// Keeps an answer in the place of the whole list before it, and what it says of the prices, as one change. A
/// question without an answer leaves the old list where it is, because an old one with its age is worth more
/// than none.
pub fn keep(
    store: &Store,
    key: &ListKey,
    answer: Result<Vec<Offer>, &Refusal>,
    now: Timestamp,
) -> Result<(), Refusal> {
    match answer {
        Err(why) => store.write(|change| change.put_list_problem(key, now, why)),
        Ok(offers) => {
            // `now` is when the question began, so an answer can be a little younger. It counts from the question
            // then, because a list from the future is never fresh.
            let row = |offer| {
                let its = row(offer);
                OfferRow {
                    as_of: its.as_of.min(now),
                    ..its
                }
            };
            let offers: Vec<_> = offers.into_iter().map(row).collect();
            store.write(|change| {
                change.put_list(key, now, &offers)?;
                history::see(change, &key.provider, &offers, now)
            })
        }
    }
}

/// This list as it is kept, and nothing when nobody ever asked for it.
pub fn read(store: &Store, key: &ListKey) -> Result<Option<List>, Refusal> {
    let Some(row) = store.lists()?.into_iter().find(|row| row.key == *key) else {
        return Ok(None);
    };
    let offers = store.list_offers(key)?;
    Ok(Some(List { row, offers }))
}

/// Whether a list still says what the provider would say. It counts from the oldest part of it. One from the
/// future is not fresh, because then the clock moved and nobody knows its age.
pub fn is_fresh(row: &ListRow, stays: SignedDuration, now: Timestamp) -> bool {
    row.as_of
        .is_some_and(|at| at <= now && now.duration_since(at) < stays)
}

#[cfg(test)]
mod tests {
    use anyrig_base::home::Home;
    use anyrig_provider_contract::More;
    use anyrig_types::{cause::Cause, money::Usd, server::Capacity};

    use super::*;

    fn offer(name: &str, cents: u64, at: Timestamp) -> Offer {
        Offer {
            server_type: name.to_owned(),
            region: "here".to_owned(),
            capacity: Capacity::OnDemand,
            price_per_hour: Usd::from_micros(cents * 10_000),
            specs: Specs::default(),
            as_of: at,
            more: More::default(),
        }
    }

    #[test]
    fn a_failed_question_leaves_the_old_list_and_an_empty_answer_does_not() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = Home::at(folder.path()).expect("a home");
        let store = Store::open(&home).expect("a store");
        let key = ListKey {
            provider: "one".to_owned(),
            profile: "p".to_owned(),
            region: "here".to_owned(),
        };
        let now: Timestamp = "2027-01-10T12:00:00Z".parse().expect("a time");
        let later = now + SignedDuration::from_hours(25);
        let day = SignedDuration::from_hours(24);
        keep(
            &store,
            &key,
            Ok(vec![offer("a", 30, now), offer("b", 40, now)]),
            now,
        )
        .expect("kept");
        let list = read(&store, &key).expect("read").expect("a list");
        assert!(is_fresh(&list.row, day, now) && !is_fresh(&list.row, day, later));

        // The answer came a moment after the question began.
        let answer = vec![
            offer("a", 30, now + SignedDuration::from_secs(5)),
            offer("b", 40, now),
        ];
        keep(&store, &key, Ok(answer), now).expect("kept");
        let list = read(&store, &key).expect("read").expect("a list");
        assert!(is_fresh(&list.row, day, now), "{:?}", list.row);

        let why = Refusal::new(Cause::Unreachable, "Nobody answers", "Wait");
        keep(&store, &key, Err(&why), later).expect("kept");
        let list = read(&store, &key).expect("read").expect("a list");
        assert_eq!((list.offers.len(), list.row.as_of), (2, Some(now)));
        assert_eq!(list.row.problem, Some(why));

        keep(&store, &key, Ok(Vec::new()), later).expect("kept");
        let list = read(&store, &key).expect("read").expect("a list");
        assert!(list.offers.is_empty() && list.row.problem.is_none());
        assert!(is_fresh(&list.row, day, later));
    }
}
