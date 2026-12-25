//! Lists of Google, over all their pages. One that is not whole is no answer, because a server could be in the
//! part that is missing.

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::call::{
    Ask, COMPUTE, Caller,
    refused::{Refused, unreadable},
    words::{encoded, last},
};

/// More pages than any project fills.
const PAGES: usize = 500;

impl Caller {
    /// Everything on all pages of a list, page by page. `more` is where the next page's name stands.
    pub(crate) async fn pages(
        &self,
        host: &str,
        path: &str,
        right: &str,
        mut take: impl FnMut(&Value) -> Result<(), Refused>,
    ) -> Result<(), Refused> {
        let mut next: Option<String> = None;
        for _ in 0..PAGES {
            let sign = if path.contains('?') { '&' } else { '?' };
            let path = match &next {
                Some(next) => format!("{path}{sign}pageToken={}", encoded(next)),
                None => path.to_owned(),
            };
            let page = self.json(&Ask::get(host, path, right)).await?;
            whole(&page, right)?;
            take(&page)?;
            let after = page["nextPageToken"]
                .as_str()
                .filter(|next| !next.is_empty());
            let Some(after) = after else {
                return Ok(());
            };
            if next.as_deref() == Some(after) {
                return Err(unreadable(right, "the same page comes again"));
            }
            next = Some(after.to_owned());
        }
        Err(unreadable(right, "it never ends"))
    }

    /// A list of Compute Engine, such as `projects/p/global/images`.
    pub(crate) async fn list<T: DeserializeOwned>(
        &self,
        path: &str,
        right: &str,
    ) -> Result<Vec<T>, Refused> {
        let mut all = Vec::new();
        let path = format!("/compute/v1/{path}");
        let take = |page: &Value| read_all(&page["items"], right, &mut all);
        self.pages(COMPUTE, &path, right, take).await?;
        Ok(all)
    }

    /// A list over all zones and regions, each thing with the place that it is in, such as `europe-west3-a`.
    pub(crate) async fn everywhere<T: DeserializeOwned>(
        &self,
        what: &str,
        filter: Option<&str>,
        right: &str,
    ) -> Result<Vec<(String, T)>, Refused> {
        let project = self.login.project().await?;
        let mut path = format!("/compute/v1/projects/{project}/aggregated/{what}?maxResults=500");
        if let Some(filter) = filter {
            path = format!("{path}&filter={}", encoded(filter));
        }
        let mut all = Vec::new();
        let take = |page: &Value| {
            let Some(places) = page["items"].as_object() else {
                return if page["items"].is_null() {
                    Ok(())
                } else {
                    Err(unreadable(right, "its places are no list"))
                };
            };
            for (place, held) in places {
                // One zone without an answer would hide what runs there.
                whole(held, right)?;
                let mut found = Vec::new();
                read_all(&held[what], right, &mut found)?;
                let place = last(place);
                all.extend(found.into_iter().map(|one| (place.to_owned(), one)));
            }
            Ok(())
        };
        self.pages(COMPUTE, &path, right, take).await?;
        Ok(all)
    }
}

/// Refuses an answer that says of itself that something is missing in it.
fn whole(page: &Value, right: &str) -> Result<(), Refused> {
    let left_out = page["unreachables"]
        .as_array()
        .or_else(|| page["unreachable"].as_array());
    let warned = page.pointer("/warning/code").and_then(Value::as_str);
    if left_out.is_some_and(|list| !list.is_empty())
        || matches!(warned, Some("UNREACHABLE" | "PARTIAL_SUCCESS"))
    {
        return Err(unreadable(
            right,
            "a zone did not answer, so the list is not whole",
        ));
    }
    Ok(())
}

/// Every thing in a list. A missing list is an empty one, because Google leaves it out then.
pub(crate) fn read_all<T: DeserializeOwned>(
    list: &Value,
    right: &str,
    into: &mut Vec<T>,
) -> Result<(), Refused> {
    let list = match list {
        Value::Null => return Ok(()),
        Value::Array(list) => list,
        _ => return Err(unreadable(right, "it holds no list")),
    };
    for one in list {
        // Only the kind of the mistake: the thing itself may hold a key.
        let one = T::deserialize(one).map_err(|e| unreadable(right, &shape(&e)))?;
        into.push(one);
    }
    Ok(())
}

pub(crate) fn shape(error: &serde_json::Error) -> String {
    let text = error.to_string();
    // `invalid type: string "…"` would repeat the value.
    match text.split_once('"') {
        Some((before, _)) => format!("{before}…"),
        None => text,
    }
}
