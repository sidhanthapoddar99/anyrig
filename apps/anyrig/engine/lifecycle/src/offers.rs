//! What a provider offers, at what it costs this person.

use anyrig_config::{Config, OWN_RATE};
use anyrig_provider_contract::{Amount, Failure, Offer, Provider, Worth};
use anyrig_types::{
    cause::{Cause, Refusal},
    units::{OwnPrice, Rate},
};

/// The offers of this region, at what they cost this person.
pub async fn offers(
    provider: &dyn Provider,
    region: &str,
    config: &Config,
) -> Result<Vec<Offer>, Failure> {
    let mut offers = provider.offers(region).await?;
    at_own_rates(&mut offers, config);
    Ok(offers)
}

/// The same with a disk of at least so many GiB, which a start from an image may need.
pub async fn offers_with_disk(
    provider: &dyn Provider,
    region: &str,
    gib: u32,
    config: &Config,
) -> Result<Vec<Offer>, Failure> {
    let mut offers = provider.offers_with_disk(region, gib).await?;
    at_own_rates(&mut offers, config);
    Ok(offers)
}

/// What this one type costs this person now, at the provider itself. A start and its quote go by nothing else.
pub(crate) async fn offers_of(
    provider: &dyn Provider,
    region: &str,
    server_type: &str,
    disk_gib: Option<u32>,
    config: &Config,
) -> Result<Vec<Offer>, Failure> {
    let mut offers = provider.offers_of(region, server_type, disk_gib).await?;
    at_own_rates(&mut offers, config);
    Ok(offers)
}

/// Where the account pays in units and the person has said what one is worth to them, the dollars of an hour go by
/// that rate. Every list, every quote and every start comes through here, so that no screen shows another price than
/// the one that a start sets aside.
pub fn at_own_rates(offers: &mut [Offer], config: &Config) {
    for offer in offers {
        at_own_rate(offer, config);
    }
}

fn at_own_rate(offer: &mut Offer, config: &Config) {
    let Some(own) = &mut offer.more.own_price else {
        return;
    };
    if let Amount::Units { name, worth, .. } = own
        && let Some(each) = config.rates.of(name)
    {
        *worth = Some(Worth {
            each,
            from: OWN_RATE.to_owned(),
            as_of: None,
        });
        // One that does not fit stays at the provider's own price, which is never a small wrong number.
        if let Some(dollars) = own.in_dollars() {
            offer.price_per_hour = dollars;
        }
    } else if let Some(dollars) = own.in_dollars() {
        // The two come from the same number, so a lower one in dollars is a mistake, and it would open room.
        offer.price_per_hour = offer.price_per_hour.max(dollars);
    }
}

/// The price of an hour in units, as a record keeps it, with the rate that turned it into dollars. Refuses units
/// whose worth nobody knows: their dollars would be a guess, and every cap goes by those.
pub(crate) fn own_price(offer: &Offer) -> Result<Option<OwnPrice>, Refusal> {
    let Some(Amount::Units {
        name,
        thousandths,
        worth,
    }) = &offer.more.own_price
    else {
        return Ok(None);
    };
    let cannot_tell = |why: String| {
        Err(Refusal::new(
            Cause::CannotTell,
            format!("{why}, so no cap can hold it. Nothing was started"),
            "Take another type, or say what one unit is worth to you, under [rates] in config.toml",
        ))
    };
    let kind = &offer.server_type;
    // A server that uses none would pass every cap.
    if *thousandths == 0 {
        return cannot_tell(format!(
            "Nobody knows how many {name} an hour of {kind} uses"
        ));
    }
    let known = worth.as_ref().filter(|worth| worth.each.micros() > 0);
    let Some(worth) = known.filter(|_| offer.price_per_hour.micros() > 0) else {
        return cannot_tell(format!(
            "Nobody knows what the {name} of {kind} are worth in dollars"
        ));
    };
    Ok(Some(OwnPrice {
        unit: name.clone(),
        thousandths_per_hour: *thousandths,
        rate: Some(Rate {
            each: worth.each,
            from: worth.from.clone(),
            as_of: worth.as_of,
        }),
    }))
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::More;
    use anyrig_types::{money::Usd, server::Capacity, specs::Specs};
    use jiff::Timestamp;

    use super::*;

    fn offer(thousandths: u64, each: Option<u64>) -> Offer {
        let own = Amount::Units {
            name: "compute units".to_owned(),
            thousandths,
            worth: each.map(|each| Worth {
                each: Usd::from_micros(each),
                from: "a test".to_owned(),
                as_of: None,
            }),
        };
        Offer {
            server_type: "one".to_owned(),
            region: "here".to_owned(),
            capacity: Capacity::OnDemand,
            price_per_hour: own.in_dollars().unwrap_or(Usd::ZERO),
            specs: Specs::default(),
            as_of: Timestamp::UNIX_EPOCH,
            more: More {
                own_price: Some(own),
                ..More::default()
            },
        }
    }

    /// What nobody knows is refused, and never a price of zero that slips under every cap.
    #[test]
    fn units_of_unknown_worth_start_nothing() {
        for (thousandths, each) in [(1_940, None), (1_940, Some(0)), (0, Some(99_900))] {
            let refusal = own_price(&offer(thousandths, each)).expect_err("refused");
            assert_eq!(refusal.cause, Cause::CannotTell, "{thousandths} {each:?}");
        }
        let own = own_price(&offer(1_940, Some(99_900)))
            .expect("known")
            .expect("in units");
        assert_eq!(own.rate.expect("its rate").each, Usd::from_micros(99_900));
    }

    /// The person's own rate counts, also where the provider names none, and a low price beside the units does not.
    #[test]
    fn dollars_go_by_the_units_and_the_persons_own_rate() {
        let mut config = Config::default();
        let mut one = offer(1_940, Some(99_900));
        one.price_per_hour = Usd::from_micros(1);
        at_own_rate(&mut one, &config);
        assert_eq!(one.price_per_hour, Usd::from_micros(193_806));
        config.rates.colab_unit = Some(Usd::from_micros(50_000));
        for mut one in [offer(1_940, Some(99_900)), offer(1_940, None)] {
            at_own_rate(&mut one, &config);
            assert_eq!(one.price_per_hour, Usd::from_micros(97_000));
            let rate = own_price(&one).expect("known").and_then(|own| own.rate);
            assert_eq!(rate.expect("its rate").from, OWN_RATE);
        }
    }
}
