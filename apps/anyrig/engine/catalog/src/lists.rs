//! The kept lists: one for each login and region, whole and with its age.

use anyrig_provider_contract::{Amount, More, Offer, Worth, names::without_names};
use anyrig_store::{
    Store,
    catalog::{ListKey, ListRow, OfferRow},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    gpu,
    money::Usd,
    specs::{Gpus, Specs},
    units::{OwnPrice, Rate},
    words::{is_unseen, plain},
};
use jiff::{SignedDuration, Timestamp};

use crate::history;

/// What an account's provider said last for a region, or why it said nothing.
#[derive(Clone, Debug)]
pub struct List {
    pub row: ListRow,
    pub offers: Vec<OfferRow>,
}

/// The most types that one answer may have. The largest price list there is has a few thousand.
const MOST_OFFERS: usize = 20_000;
/// The most lists of all accounts and regions together.
const MOST_LISTS: u32 = 500;
/// A list that nobody asked for in so long is deleted. Its prices say nothing any more.
const KEPT: SignedDuration = SignedDuration::from_hours(30 * 24);
/// The longest word of a provider that is kept.
const LONGEST: usize = 200;

/// An offer as it is kept, with the one name of its GPU.
pub fn row(offer: Offer) -> OfferRow {
    let own_price = own_price(&offer);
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
        own_price,
        most_servers: more.most_servers,
        as_of: offer.as_of,
    }
}

/// The same offer as its provider said it, for whoever works on offers and not on rows.
pub fn offer(row: OfferRow) -> Offer {
    Offer {
        region: row.region,
        server_type: row.server_type,
        capacity: row.capacity,
        price_per_hour: row.price,
        specs: row.specs,
        as_of: row.as_of,
        more: More {
            now_per_hour: row.now,
            own_price: row.own_price.map(|own| Amount::Units {
                name: own.unit,
                thousandths: own.thousandths_per_hour,
                worth: own.rate.map(|rate| Worth {
                    each: rate.each,
                    from: rate.from,
                    as_of: rate.as_of,
                }),
            }),
            after_end_per_hour: row.after_end,
            least: row.least,
            traffic_out_per_gib: row.traffic_out,
            until: row.until,
            host: row.host,
            most_servers: row.most_servers,
        },
    }
}

/// The price of an hour in what the account really pays with. Nothing where that is dollars.
pub fn own_price(offer: &Offer) -> Option<OwnPrice> {
    let Some(Amount::Units {
        name,
        thousandths,
        worth,
    }) = &offer.more.own_price
    else {
        return None;
    };
    Some(OwnPrice {
        unit: name.clone(),
        thousandths_per_hour: *thousandths,
        rate: worth.as_ref().map(|worth| Rate {
            each: worth.each,
            from: worth.from.clone(),
            as_of: worth.as_of,
        }),
    })
}

/// The most that an hour can cost. Nothing when nobody knows it: a zero is no price, and units of which nobody says
/// what they are worth are none either.
pub fn known_price(row: &OfferRow) -> Option<Usd> {
    let has_worth = |own: &OwnPrice| {
        let rate = own.rate.as_ref();
        own.thousandths_per_hour > 0 && rate.is_some_and(|rate| rate.each > Usd::ZERO)
    };
    let is_known = row.price > Usd::ZERO && row.own_price.as_ref().is_none_or(has_worth);
    is_known.then_some(row.price)
}

/// A word that names something, such as a type. One that is empty, endless or cannot be seen names nothing that a
/// person could agree to.
pub(crate) fn is_word(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= LONGEST && !text.chars().any(is_unseen)
}

/// A text that is only shown, short and with nothing in it that a screen would act on.
pub(crate) fn shown(text: &str) -> String {
    plain(text).chars().take(LONGEST).collect()
}

/// What may be kept of an offer. Whatever a provider sends is only text and numbers from somebody else, until it was
/// looked at here.
fn checked(row: OfferRow, now: Timestamp) -> Option<OfferRow> {
    if !is_word(&row.server_type) || !is_word(&row.region) {
        return None;
    }
    let gpus = row.specs.gpus.map(|gpus| Gpus {
        model: gpus.model.as_deref().map(shown),
        ..gpus
    });
    Some(OfferRow {
        // `now` is when the question began, so an answer can be a little younger. It counts from the question then,
        // because a list from the future is never fresh.
        as_of: row.as_of.min(now),
        // More than what is set aside would be a bill that no cap has seen, and a zero is no price.
        now: row.now.filter(|its| *its > Usd::ZERO && *its <= row.price),
        specs: Specs { gpus, ..row.specs },
        host: row.host.as_deref().map(shown),
        own_price: row.own_price.map(|own| OwnPrice {
            unit: shown(&own.unit),
            rate: own.rate.map(|rate| Rate {
                from: shown(&rate.from),
                ..rate
            }),
            ..own
        }),
        ..row
    })
}

/// Keeps an answer in the place of the whole list before it, and what it says of the prices, as one change. A
/// question without an answer leaves the old list where it is, because an old one with its age is worth more
/// than none. An answer that is too long counts as none, because a part of it would look like all.
pub fn keep(
    store: &Store,
    key: &ListKey,
    answer: Result<Vec<Offer>, &Refusal>,
    now: Timestamp,
) -> Result<(), Refusal> {
    let too_long = Refusal::new(
        Cause::Unreachable,
        format!("The provider named more than {MOST_OFFERS} types, so nothing of it was kept"),
        "Name one region with --region",
    );
    let answer = answer.and_then(|offers| {
        if offers.len() > MOST_OFFERS {
            Err(&too_long)
        } else {
            Ok(offers)
        }
    });
    store.write(|change| {
        match answer {
            Err(why) => change.put_list_problem(key, now, &without_names(why))?,
            Ok(offers) => {
                let rows = offers.into_iter().map(row);
                let offers: Vec<_> = rows.filter_map(|row| checked(row, now)).collect();
                change.put_list(key, now, &offers)?;
                history::see(change, &key.provider, &offers, now)?;
            }
        }
        change.forget_lists(now - KEPT, MOST_LISTS)
    })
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
    use anyrig_types::server::Capacity;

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

    struct Kept {
        store: Store,
        now: Timestamp,
        _folder: tempfile::TempDir,
    }

    fn kept() -> Kept {
        let folder = tempfile::tempdir().expect("a folder");
        let home = Home::at(&folder.path().join("home")).expect("a home");
        Kept {
            store: Store::open(&home).expect("a store"),
            now: "2027-01-10T12:00:00Z".parse().expect("a time"),
            _folder: folder,
        }
    }

    fn key(region: &str) -> ListKey {
        ListKey {
            provider: "one".to_owned(),
            profile: "p".to_owned(),
            region: region.to_owned(),
        }
    }

    impl Kept {
        fn offers(&self, answer: Vec<Offer>) -> Vec<OfferRow> {
            keep(&self.store, &key("here"), Ok(answer), self.now).expect("kept");
            let list = read(&self.store, &key("here")).expect("read");
            list.expect("a list").offers
        }
    }

    /// A list comes from somebody else's computer, so nothing in it may lie its way to the first place, tell a screen
    /// what to do or make the list look new for ever.
    #[test]
    fn what_a_provider_sends_is_checked_before_it_is_kept() {
        let kept = kept();
        let mut from_the_future = offer("a", 30, kept.now + SignedDuration::from_hours(900));
        from_the_future.more = More {
            // Free now, which nothing is.
            now_per_hour: Some(Usd::ZERO),
            host: Some(format!("kind \u{1b}[31m{}", "x".repeat(5000))),
            ..More::default()
        };
        let mut dearer_now = offer("b", 30, kept.now);
        dearer_now.more.now_per_hour = Some(Usd::from_micros(900_000));
        let mut twice = offer("b", 1, kept.now);
        twice.specs.cpus = Some(64);
        let long = "x".repeat(LONGEST + 1);
        let offers = kept.offers(vec![
            from_the_future,
            dearer_now,
            twice,
            offer("", 1, kept.now),
            offer("c\u{1b}[2J", 1, kept.now),
            offer(&long, 1, kept.now),
        ]);
        let names: Vec<_> = offers.iter().map(|one| one.server_type.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!((offers[0].now, offers[1].now), (None, None));
        assert_eq!(offers[0].as_of, kept.now);
        let host = offers[0].host.as_deref().expect("a host");
        assert!(
            host.chars().count() <= LONGEST && !host.contains('\u{1b}'),
            "{host}"
        );
        // The first of two with one name counts, as it does for a start.
        assert_eq!(
            (offers[1].price, offers[1].specs.cpus),
            (Usd::from_micros(300_000), None)
        );
    }

    #[test]
    fn a_price_in_units_comes_back_as_the_provider_said_it_and_is_known_only_with_a_worth() {
        let kept = kept();
        let units = |name: &str, dollars, worth: Option<u64>| {
            let mut its = offer(name, dollars, kept.now);
            its.more.most_servers = Some(1);
            its.more.own_price = Some(Amount::Units {
                name: "compute units".to_owned(),
                thousandths: 1_760,
                worth: worth.map(|micros| Worth {
                    each: Usd::from_micros(micros),
                    from: "the price of 100 units".to_owned(),
                    as_of: None,
                }),
            });
            its
        };
        let sent = vec![
            units("known", 18, Some(100_000)),
            units("not-known", 0, None),
        ];
        let offers = kept.offers(sent.clone());
        let back: Vec<_> = offers.iter().cloned().map(super::offer).collect();
        assert_eq!(back, sent);
        let prices = offers.iter().map(known_price).collect::<Vec<_>>();
        assert_eq!(prices, [Some(Usd::from_micros(180_000)), None]);
        // A zero is no price either.
        assert_eq!(known_price(&row(offer("free", 0, kept.now))), None);
    }

    #[test]
    fn a_list_without_end_is_no_list_and_old_ones_go() {
        let kept = kept();
        let one = offer("a", 30, kept.now);
        assert_eq!(kept.offers(vec![one.clone()]).len(), 1);
        let many = (0..=MOST_OFFERS).map(|at| Offer {
            server_type: format!("t{at}"),
            ..one.clone()
        });
        keep(&kept.store, &key("here"), Ok(many.collect()), kept.now).expect("kept");
        let list = read(&kept.store, &key("here"))
            .expect("read")
            .expect("a list");
        // The one from before stays, and the reason stands beside it.
        assert_eq!(list.offers.len(), 1);
        assert!(list.row.problem.is_some());

        for at in 0..=MOST_LISTS {
            let region = format!("r{at}");
            keep(&kept.store, &key(&region), Ok(Vec::new()), kept.now).expect("kept");
        }
        let count = kept.store.lists().expect("lists").len();
        assert_eq!(count, MOST_LISTS as usize);
        let later = kept.now + KEPT + SignedDuration::from_hours(1);
        keep(&kept.store, &key("new"), Ok(vec![one]), later).expect("kept");
        let left: Vec<_> = kept.store.lists().expect("lists").into_iter().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(
            kept.store
                .list_offers(&key("here"))
                .expect("read")
                .is_empty()
        );
    }

    /// The question and its refusal stand in a file for weeks, and on pages.
    #[test]
    fn a_kept_refusal_does_not_say_whose_account_it_is() {
        let kept = kept();
        let why = Refusal::new(
            Cause::NotAllowed,
            "arn:aws:iam::123456789012:user/ada may not ask",
            "Ask ada@example.com",
        );
        keep(&kept.store, &key("here"), Err(&why), kept.now).expect("kept");
        let list = read(&kept.store, &key("here"))
            .expect("read")
            .expect("a list");
        let text = format!("{:?}", list.row.problem);
        assert!(
            !text.contains("ada") && !text.contains("123456789012"),
            "{text}"
        );
        assert!(text.contains("may not ask"), "{text}");
    }

    #[test]
    fn a_failed_question_leaves_the_old_list_and_an_empty_answer_does_not() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = Home::at(&folder.path().join("home")).expect("a home");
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
        // The clock was set back, so nobody knows how old the list is.
        assert!(!is_fresh(
            &list.row,
            day,
            now - SignedDuration::from_hours(1)
        ));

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
