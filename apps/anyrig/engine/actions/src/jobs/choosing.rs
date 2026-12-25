//! A form that leaves the place to anyrig: with the word `any` for the account, or with a need such as
//! `cpus=8,mem=32G` for the type. The quote fills in the rest, and the start carries the form that was filled in,
//! so nothing is chosen again between the question and the yes.

use std::sync::PoisonError;

use anyrig_catalog::choosing::Allowed;
use anyrig_types::{cause::Refusal, server::Capacity};

use super::{Shared, look::need};
use crate::{
    ANY, Engine,
    choose::{Chosen, Wish, choose},
    form::{Field, Form, Wrong, read},
    given,
    lists::Asking,
};

/// How many choices are remembered for the starts that may follow them.
const REMEMBERED: usize = 20;

impl Form {
    fn is_open(&self) -> bool {
        self.account.trim() == ANY || self.server_type.contains('=')
    }

    fn wish(&self) -> Result<Wish, Wrong> {
        let word = |field, text| read(field, text, given::word);
        let (need, server_type) = if self.server_type.contains('=') {
            let need = need(&self.server_type).map_err(|refusal| Wrong {
                field: Some(Field::ServerType),
                refusal,
            })?;
            (need, None)
        } else {
            (None, word(Field::ServerType, &self.server_type)?)
        };
        if need.is_none() && server_type.is_none() {
            return Err(Wrong::at(
                Field::ServerType,
                "Nobody said what the server needs",
                "Write what it needs, such as cpus=8,mem=32G, or the name of a type",
            ));
        }
        Ok(Wish {
            need,
            server_type,
            account: word(Field::Account, &self.account)?,
            region: word(Field::Region, &self.region)?,
            near: None,
            capacity: Allowed::Only(self.capacity.unwrap_or(Capacity::OnDemand)),
            time: read(Field::Time, &self.time, given::time)?,
            traffic_out_gib: None,
            max_usd: read(Field::MaxUsd, &self.max_usd, given::dollars)?,
            key: None,
            // This form starts a server. The page that only looks names the person's own ones.
            own_too: false,
            asking: Asking::WhenOld,
            more: String::new(),
        })
    }
}

impl Shared {
    /// The form with the place that was chosen for it, or as it is when it names one itself.
    pub(super) fn filled(&self, form: &Form) -> Result<(Form, Option<Chosen>), Wrong> {
        if !form.is_open() {
            return Ok((form.clone(), None));
        }
        let engine = Engine::open(self.providers, self.home.clone(), self.config()?)?;
        // The name and the labels are the same wherever it runs, and only the place is open.
        let anywhere = Form {
            account: ANY.to_owned(),
            region: ANY.to_owned(),
            ..form.clone()
        };
        let mut wish = form.wish()?;
        wish.more = anywhere.wanted(&engine.config)?.options();
        let chosen = choose(&engine, self.providers, &wish).map_err(Wrong::told)?;
        let machine = chosen.machine.clone();
        let (Some(account), Some(region), Some(server_type)) =
            (machine.account, machine.region, machine.server_type)
        else {
            // A start needs all three, and a machine that has none of them is not rented.
            let what = format!("{} is not rented, so it is not started here", machine.name);
            return Err(Wrong::at(
                Field::ServerType,
                what,
                "Use it as it is, or name another need",
            ));
        };
        let filled = Form {
            account,
            region,
            server_type,
            capacity: machine.capacity,
            ..form.clone()
        };
        let mut all = self.chose.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|(its, _)| *its != filled);
        all.push_back((filled.clone(), chosen.clone()));
        if all.len() > REMEMBERED {
            all.pop_front();
        }
        Ok((filled, Some(chosen)))
    }

    /// The choice that filled in this form, when it was made here. The reason never comes from a screen, because
    /// it is kept beside the server as anyrig's own words.
    pub(super) fn chose(&self, form: &Form) -> Option<Chosen> {
        let all = self.chose.lock().unwrap_or_else(PoisonError::into_inner);
        let its = all.iter().find(|(its, _)| its == form);
        its.map(|(_, chosen)| chosen.clone())
    }
}

/// Refuses a form that still leaves something open. Only a quote chooses, because a person has to see the place
/// and its price before anything starts there.
pub(super) fn is_closed(form: &Form) -> Result<(), Refusal> {
    if !form.is_open() {
        return Ok(());
    }
    Err(Refusal::new(
        anyrig_types::cause::Cause::Usage,
        "This start names no account or no type",
        "Ask for its price first. The answer has the form with everything in it",
    ))
}
