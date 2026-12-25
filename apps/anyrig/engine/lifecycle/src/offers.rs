//! What a provider offers, at what it costs this person.

use anyrig_config::{Config, OWN_RATE};
use anyrig_provider_contract::{Amount, Failure, Offer, Provider, Worth};
use anyrig_types::units::OwnPrice;

/// The offers of this region. Where the account pays in units and the person has said what one is worth to
/// them, the dollars of an hour go by that rate. Every list, every quote and every start asks here, so that no
/// screen shows another price than the one that a start sets aside.
pub async fn offers(
    provider: &dyn Provider,
    region: &str,
    config: &Config,
) -> Result<Vec<Offer>, Failure> {
    let mut offers = provider.offers(region).await?;
    for offer in &mut offers {
        let Some(own) = &mut offer.more.own_price else {
            continue;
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
        }
    }
    Ok(offers)
}

/// The price of an hour in units, as a record keeps it.
pub(crate) fn own_price(offer: &Offer) -> Option<OwnPrice> {
    match offer.more.own_price.as_ref()? {
        Amount::Units {
            name, thousandths, ..
        } => Some(OwnPrice {
            unit: name.clone(),
            thousandths_per_hour: *thousandths,
        }),
        Amount::Usd(_) => None,
    }
}
