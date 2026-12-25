//! From an amount that is kept to what a person sees of it: its rate, how long it lasts and when it expires.

use anyrig_store::money::{KeptAmount, KeptBalance, USD};
use anyrig_types::units::Rate;
use jiff::{SignedDuration, Timestamp};

use super::{CreditState, CreditView, Known, Source, entered};
use crate::{
    Desk,
    grants::{self, Lot},
    keep,
    view::Shown,
};

/// The person's own rate goes before the one that came with the answer, because only they know what their units
/// are worth to them.
pub(super) fn rate_of(desk: Desk<'_>, balance: &KeptBalance) -> Option<Rate> {
    let own = desk.config.rates.of(&balance.unit).map(entered::own_rate);
    own.or_else(|| {
        let (each, from, as_of) = balance.worth.clone()?;
        Some(Rate { each, from, as_of })
    })
}

/// A balance as its provider told it.
pub(super) fn told(
    desk: Desk<'_>,
    one: &KeptBalance,
    history: &[KeptBalance],
    rate: Option<&Rate>,
) -> Known {
    let show = |amount: &KeptAmount| keep::shown(amount, &one.unit, rate);
    let left = show(&one.left);
    let lots = match one.expires {
        Some(_) => vec![Lot {
            left: left.number(),
            got: None,
            expires: one.expires,
        }],
        None if one.unit == USD => vec![Lot {
            left: left.number(),
            got: None,
            expires: None,
        }],
        None => grants::lots(history),
    };
    let per_hour = one.per_hour.as_ref().map(show);
    let lasts = per_hour
        .as_ref()
        .filter(|per_hour| !per_hour.is_nothing())
        .map(|per_hour| {
            let seconds = u128::from(left.number()) * 3600 / u128::from(per_hour.number());
            u64::try_from(seconds).unwrap_or(u64::MAX)
        });
    let view = CreditView {
        id: one.id.clone(),
        name: one.name.clone(),
        source: Source::Provider,
        state: CreditState::Live,
        first: one.first.as_ref().map(show),
        per_hour,
        lasts_seconds: lasts,
        at_most: false,
        only_for: one.only_for.clone(),
        is_about: one.expires.is_none(),
        ..blank(left)
    };
    dated(desk, view, lots, Some(one.read_at))
}

pub(super) fn blank(left: Shown) -> CreditView {
    CreditView {
        id: String::new(),
        name: String::new(),
        source: Source::Entered,
        state: CreditState::Live,
        left,
        at_most: false,
        first: None,
        per_hour: None,
        lasts_seconds: None,
        expires: None,
        expires_on: None,
        is_about: false,
        expires_text: String::new(),
        expiring: None,
        days_left: None,
        only_for: Vec::new(),
    }
}

/// Fills in what follows from the dates of its parts. The whole is over only when each part is, so one that has
/// expired hides no date of the others.
pub(super) fn dated(
    desk: Desk<'_>,
    mut view: CreditView,
    lots: Vec<Lot>,
    read_at: Option<Timestamp>,
) -> Known {
    let rest = || lots.iter().filter(|lot| lot.left > 0);
    let is_over = |lot: &Lot| lot.expires.is_some_and(|at| at <= desk.now);
    let has_rest = rest().any(|lot| !is_over(lot));
    let dates = |over: bool| {
        let its = rest().filter(move |lot| is_over(lot) == over);
        its.filter_map(|lot| Some((lot.expires?, lot.left)))
    };
    let shown = if has_rest {
        // What has expired since the reading may still be in the number that the provider gave then.
        view.at_most |= rest().any(is_over);
        dates(false).min()
    } else {
        dates(true).max()
    };
    if let Some((at, left)) = shown {
        // The last moment of a day belongs to that day.
        let shown_at = at - SignedDuration::from_nanos(1);
        let day = shown_at.to_zoned_datetime(desk.zone.clone()).date();
        let today = desk.now.to_zoned_datetime(desk.zone.clone()).date();
        let days = day.duration_since(today).as_hours() / 24;
        view.expires = Some(at);
        view.expires_on = Some(day);
        view.days_left = Some(days);
        view.expiring = Some(view.left.same_unit(left));
        let about = if view.is_about { "about " } else { "" };
        let when = match days {
            _ if at <= desk.now => "over".to_owned(),
            0 => "today".to_owned(),
            1 => "in 1 day".to_owned(),
            days => format!("in {days} days"),
        };
        view.expires_text = format!("{about}{}, {when}", day.strftime("%-d %b %Y"));
        if at <= desk.now {
            view.state = CreditState::Expired;
        }
    } else {
        view.is_about = false;
        "not known".clone_into(&mut view.expires_text);
    }
    if view.left.is_nothing() && view.state == CreditState::Live {
        view.state = CreditState::UsedUp;
    }
    Known {
        view,
        lots,
        read_at,
    }
}
