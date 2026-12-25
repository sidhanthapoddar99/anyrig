//! The questions that bring a deployment, one or all of them, and what the Console plans for it.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::Timestamp;
use serde::Deserialize;

use crate::{
    console::{
        call::Caller,
        paths,
        refused::{Refused, unreadable},
    },
    seen::{
        deployment::{ACTIVE, CLOSED, Deployment},
        ids::{Dseq, Id},
    },
};

/// How many are on one page, which is the most that the Console gives.
const PAGE: usize = 100;
/// More pages than any account fills.
const PAGES: usize = 500;

/// What the Console plans for a deployment.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Limit {
    /// How long it may run from the start of its lease. Nothing is no end at all.
    pub(crate) runtime_limit_hours: Option<u32>,
    /// Nothing until the lease has started.
    pub(crate) runtime_ends_at: Option<Timestamp>,
    pub(crate) console_close_reason: Option<String>,
    pub(crate) created_at: Option<Timestamp>,
}

#[derive(Deserialize)]
struct Page {
    deployments: Vec<Deployment>,
    pagination: Pagination,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
    has_more: bool,
}

impl Caller {
    pub(crate) async fn deployment(&self, dseq: &Dseq) -> Result<Deployment, Refused> {
        let found: Deployment = self.ask(&paths::deployment(dseq)).await?;
        if found.dseq() == dseq {
            Ok(found)
        } else {
            Err(unreadable("a deployment", format!("it is about {}", found.dseq())).into())
        }
    }

    /// The deployment with this ID, open or closed.
    ///
    /// The Console says "there is none" also of one that this key may not see, so that is an error here and
    /// never a sign that it is gone. Only its list of closed ones can still name it.
    pub(crate) async fn known(&self, id: &Id) -> Result<Deployment, Failure> {
        let found = match self.deployment(&id.dseq).await {
            Ok(found) => found,
            Err(why) if why.status == Some(404) => {
                let closed = self.list(CLOSED, Some(&id.dseq.to_string())).await?;
                let same = |one: &Deployment| one.dseq() == &id.dseq && one.is_closed();
                closed.into_iter().find(same).ok_or_else(|| {
                    Failure::new(
                        FailureKind::NotAllowed,
                        format!("This key cannot see deployment {} on Akash", id.dseq),
                    )
                    .with_fix(
                        "Look for it at console.akash.network, with the account that started it",
                    )
                })?
            }
            Err(why) => return Err(why.into()),
        };
        // The same number can belong to somebody else.
        if found.id()? == *id {
            Ok(found)
        } else {
            Err(Failure::new(
                FailureKind::NotAllowed,
                format!("Deployment {} on Akash belongs to another account", id.dseq),
            ))
        }
    }

    pub(crate) async fn limit(&self, dseq: &Dseq) -> Result<Limit, Refused> {
        self.ask(&paths::settings(dseq)).await
    }

    /// Everything on all pages. One page that fails fails the whole list, because half of one would hide a
    /// server that runs.
    pub(crate) async fn list(
        &self,
        state: &str,
        search: Option<&str>,
    ) -> Result<Vec<Deployment>, Refused> {
        let mut all: Vec<Deployment> = Vec::new();
        let mut skip = 0;
        for _ in 0..PAGES {
            let page: Page = self.ask(&paths::page(state, search, skip, PAGE)).await?;
            let count = page.deployments.len();
            for one in page.deployments {
                // One that closes in between moves the others up, so a page can bring one twice.
                if all.iter().all(|known| known.dseq() != one.dseq()) {
                    all.push(one);
                }
            }
            if !page.pagination.has_more {
                return Ok(all);
            }
            if count == 0 {
                break;
            }
            // Each page overlaps the one before, so that none slips through when one before it closes.
            skip += (count - count / 10).max(1);
        }
        Err(unreadable(paths::DEPLOYMENTS, "its list does not end").into())
    }

    /// The open ones that this text stands in the name of. The Console refuses a search over very many, and
    /// then all of them are read.
    pub(crate) async fn search(&self, text: &str) -> Result<Vec<Deployment>, Refused> {
        match self.list(ACTIVE, Some(text)).await {
            Err(why) if why.status == Some(422) => self.list(ACTIVE, None).await,
            other => other,
        }
    }
}
