//! The questions about one rental and about all of them.

use anyrig_provider_contract::{Failure, FailureKind, Machine, Seen, Thing};
use anyrig_types::id::RecordId;
use serde_json::{Value, json};

use crate::{
    call::{Caller, LABEL, LIST, LOOK, VOLUMES, encoded},
    instance::{Rental, moment},
    label::Label,
    refused::{Refused, unreadable},
};

/// The most that one page of the list holds.
const PAGE: usize = 25;
/// More pages than any account fills.
const PAGES: usize = 200;

impl Caller {
    /// The rental with this number, in whatever state. Nothing only when Vast.ai says that there is none.
    pub(crate) async fn rental(&self, id: u64) -> Result<Option<Rental>, Refused> {
        let answer = match self
            .ask(LOOK, &format!("/api/v0/instances/{id}/"), None)
            .await
        {
            Ok(answer) => answer,
            Err(refused) if refused.is_none => return Ok(None),
            Err(refused) => return Err(refused),
        };
        // One object, although its name says several. What it holds for a destroyed one is not written down
        // anywhere, so each form of "nothing" counts, and a missing field does not.
        let found = match answer.get("instances") {
            Some(Value::Null) => return Ok(None),
            Some(Value::Object(one)) if one.is_empty() => return Ok(None),
            Some(Value::Array(all)) if all.is_empty() => return Ok(None),
            Some(Value::Array(all)) if all.len() == 1 => Rental::read(&all[0]),
            Some(one @ Value::Object(_)) => Rental::read(one),
            _ => None,
        };
        match found {
            Some(rental) if rental.id == id => Ok(Some(rental)),
            Some(rental) => Err(unreadable(
                LOOK.what,
                &format!("it is about rental {}, and {id} was asked for", rental.id),
            )),
            None => Err(unreadable(LOOK.what, "there is no rental in it")),
        }
    }

    /// Whether Vast.ai says in two ways that there is no such rental. One answer alone is not enough, because
    /// nobody has written down what it says about one that was destroyed.
    pub(crate) async fn is_absent(&self, id: u64) -> Result<bool, Refused> {
        if self.rental(id).await?.is_some() {
            return Ok(false);
        }
        let filter = json!({ "id": { "eq": id } }).to_string();
        let path = format!("/api/v1/instances/?select_filters={}", encoded(&filter));
        let answer = self.ask(LIST, &path, None).await?;
        let found = listed(&answer)?;
        if found.iter().any(|rental| rental.id == id) {
            return Ok(false);
        }
        // One of them counts what the filter lets through. Which one does is not written down for certain.
        let is_zero = |name: &str| answer[name].as_u64() == Some(0);
        if found.is_empty() && (is_zero("total_instances") || is_zero("instances_found")) {
            return Ok(true);
        }
        Err(unreadable(
            LIST.what,
            &format!("it does not say how many rentals have the number {id}"),
        ))
    }

    /// Every rental of the account, in whatever state. A part of the list is no list.
    pub(crate) async fn rentals(&self) -> Result<Vec<Rental>, Refused> {
        let order = json!([{ "col": "id", "dir": "asc" }]).to_string();
        let first = format!(
            "/api/v1/instances/?limit={PAGE}&order_by={}",
            encoded(&order)
        );
        let mut all: Vec<Rental> = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..PAGES {
            let after = next.as_deref().map(encoded);
            let after = after.map(|after| format!("&after_token={after}"));
            let path = format!("{first}{}", after.unwrap_or_default());
            let answer = self.ask(LIST, &path, None).await?;
            all.extend(listed(&answer)?);
            let after = match &answer["next_token"] {
                Value::Null => None,
                Value::String(token) if token.is_empty() => None,
                Value::String(token) => Some(token.clone()),
                Value::Number(token) => Some(token.to_string()),
                _ => return Err(unreadable(LIST.what, "nobody can tell if more follows")),
            };
            if after.is_none() {
                let total = answer["total_instances"].as_u64();
                if total.is_some_and(|total| total > all.len() as u64) {
                    return Err(unreadable(LIST.what, "a part of it is missing"));
                }
                return Ok(all);
            }
            if after == next {
                return Err(unreadable(LIST.what, "the same page comes again"));
            }
            next = after;
        }
        Err(unreadable(LIST.what, "it never ends"))
    }

    /// Those that carry this tag, also stopped ones, because their disk still costs money.
    pub(crate) async fn tagged(&self, tag: &RecordId) -> Result<Vec<Machine>, Refused> {
        let all = self.rentals().await?;
        let ours = all
            .iter()
            .filter(|one| one.label.as_ref().is_some_and(|label| label.tag == *tag));
        ours.map(|one| match one.started_at {
            Some(started_at) => Ok(one.machine(started_at)),
            // The moment tells ours from one that carries a copy of its label.
            None => Err(unreadable(
                LIST.what,
                &format!("it does not say when rental {} was started", one.id),
            )),
        })
        .collect()
    }

    /// All that can cost money: the rentals, and the volumes, which bill on their own.
    pub(crate) async fn everything(&self) -> Result<Vec<Seen>, Refused> {
        let mut all: Vec<_> = self.rentals().await?.iter().map(Rental::seen).collect();
        let answer = self.ask(VOLUMES, "/api/v0/volumes/", None).await?;
        let volumes = answer["volumes"]
            .as_array()
            .ok_or_else(|| unreadable(VOLUMES.what, "it has no volumes in it"))?;
        for one in volumes {
            all.push(volume(one).ok_or_else(|| unreadable(VOLUMES.what, "one has no number"))?);
        }
        Ok(all)
    }

    /// Changes the label of a rental that carries one of anyrig's.
    pub(crate) async fn relabel(
        &self,
        id: u64,
        change: impl FnOnce(Label) -> Label + Send,
    ) -> Result<(), Refused> {
        let rental = self.rental(id).await?;
        let old = rental.and_then(|rental| rental.label).ok_or_else(|| {
            let why = format!("Rental {id} at Vast.ai does not carry the label of anyrig any more");
            Failure::new(FailureKind::Unsupported, why)
        })?;
        let new = change(old.clone());
        if new == old {
            return Ok(());
        }
        self.set_label(id, &new).await
    }

    /// Writes the label, and reads it back.
    pub(crate) async fn set_label(&self, id: u64, label: &Label) -> Result<(), Refused> {
        let path = format!("/api/v0/instances/{id}/");
        let body = json!({ "label": label.text() });
        self.ask(LABEL, &path, Some(&body)).await?;
        let now = self.rental(id).await?.and_then(|rental| rental.label);
        if now.as_ref() == Some(label) {
            return Ok(());
        }
        Err(unreadable(LABEL.what, "the rental still has another one"))
    }
}

fn listed(answer: &Value) -> Result<Vec<Rental>, Refused> {
    let all = answer["instances"]
        .as_array()
        .ok_or_else(|| unreadable(LIST.what, "it has no rentals in it"))?;
    let read = |one| Rental::read(one).ok_or_else(|| unreadable(LIST.what, "one has no number"));
    all.iter().map(read).collect()
}

/// A volume that a person made. anyrig makes none, so it only shows them.
fn volume(value: &Value) -> Option<Seen> {
    let text = |name: &str| value[name].as_str().map(str::to_owned);
    let gigabytes = value["disk_space"].as_f64().filter(|size| *size > 0.0);
    Some(Seen {
        thing: Thing::Disk,
        id: value["id"].as_u64()?.to_string(),
        tag: None,
        pending: false,
        name: text("label").or_else(|| text("name")),
        project: None,
        server_type: None,
        state: text("status").unwrap_or_else(|| "kept".to_owned()),
        started_at: moment(&value["start_date"]),
        planned_end: None,
        bytes: gigabytes.map(|size| (size * 1e9) as u64),
        price_per_hour: None,
    })
}
