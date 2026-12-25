//! The table with the bill: where it is, and how it is asked.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde_json::Value;

use crate::{
    GoogleCloud,
    billed::ZONE,
    call::{
        Again, Ask,
        refused::{Refused, unreadable},
        words::{encoded, last},
    },
    server::image::number,
};

const HOST: &str = "bigquery.googleapis.com";
/// The standard table of Google's export. Its name goes on with the account that pays.
const TABLE: &str = "gcp_billing_export_v1_";
const PAGES: usize = 200;
/// How often a question that takes longer is asked for again. Google holds each one for up to 30 seconds.
const LOOKS: u32 = 10;
pub(crate) const HOLD: u32 = 30_000;

/// The table that Google writes the bill into.
pub(crate) struct Table {
    /// As `project.dataset.table`.
    pub(crate) name: String,
    /// Where in the world it is.
    pub(crate) place: String,
    /// When the export was switched on.
    pub(crate) made_at: Option<Timestamp>,
}

impl GoogleCloud {
    pub(crate) async fn bill_table(&self) -> Result<Table, Failure> {
        let project = self.caller.login.project().await?;
        let right = "bigquery.datasets.get";
        let base = format!("/bigquery/v2/projects/{}/datasets", encoded(project));
        let mut datasets: Vec<(String, String)> = Vec::new();
        let take = |page: &Value| {
            for one in page["datasets"].as_array().into_iter().flatten() {
                let name = one.pointer("/datasetReference/datasetId");
                let (name, place) = (name.and_then(Value::as_str), one["location"].as_str());
                let (Some(name), Some(place)) = (name, place) else {
                    return Err(unreadable(right, "a dataset in it has no name or no place"));
                };
                datasets.push((name.to_owned(), place.to_owned()));
            }
            Ok(())
        };
        let list = format!("{base}?maxResults=500&all=false");
        self.caller.pages(HOST, &list, right, take).await?;
        let mut tables: Vec<Table> = Vec::new();
        for (dataset, place) in &datasets {
            let right = "bigquery.tables.list";
            let list = format!("{base}/{}/tables?maxResults=500", encoded(dataset));
            let take = |page: &Value| {
                let listed = page["tables"].as_array().into_iter().flatten();
                tables.extend(listed.filter_map(|one| {
                    let name = one.pointer("/tableReference/tableId")?.as_str()?;
                    let made_at = one["creationTime"].as_str().and_then(|at| at.parse().ok());
                    name.starts_with(TABLE).then(|| Table {
                        name: format!("{dataset}.{name}"),
                        place: place.clone(),
                        made_at: made_at.and_then(|at| Timestamp::from_millisecond(at).ok()),
                    })
                }));
                Ok(())
            };
            self.caller.pages(HOST, &list, right, take).await?;
        }
        // With more than one the account that pays for this project says which.
        if tables.len() > 1 {
            let mine = format!(".{TABLE}{}", self.payer().await?.replace('-', "_"));
            tables.retain(|table| table.name.ends_with(&mine));
        }
        let mut tables = tables.into_iter();
        let is_plain = |text: &str| {
            let plain = |b: u8| b.is_ascii_alphanumeric() || b"_-.:".contains(&b);
            text.bytes().all(plain)
        };
        match (tables.next(), tables.next()) {
            // It goes into the text of the question, where no value can stand in for it.
            (Some(table), None) if is_plain(&table.name) => Ok(Table {
                name: format!("{project}.{}", table.name),
                ..table
            }),
            (Some(_), _) => Err(Failure::new(
                FailureKind::Unsupported,
                format!("The project {project} has several tables with a bill, and none is sure"),
            )
            .with_fix("Keep only one export of the standard usage cost in this project")),
            (None, _) => Err(not_exported(project)),
        }
    }

    /// Refuses a bill that begins before Google wrote anything down, because its first days would look free.
    /// `first` is the oldest row of all projects in the table. A project that is younger than the export is missing
    /// nothing.
    pub(crate) async fn is_whole(
        &self,
        from: Date,
        table: &Table,
        first: Option<Timestamp>,
    ) -> Result<(), Failure> {
        let zone = TimeZone::get(ZONE).map_err(|_| {
            let why = format!("This computer does not know the time zone {ZONE} of Google's bill");
            Failure::new(FailureKind::Unsupported, why)
        })?;
        let day = |at: Timestamp| zone.to_datetime(at).date();
        // Only there Google also writes down the weeks before the export was switched on. Anywhere else an older
        // row is one that came late, and says nothing about its day.
        let first = first.filter(|_| ["US", "EU"].contains(&table.place.as_str()));
        let known = [table.made_at, first].into_iter().flatten().min().map(day);
        if known.is_some_and(|known| known <= from) {
            return Ok(());
        }
        let project = self.caller.login.project().await?;
        let right = "resourcemanager.projects.get";
        let path = format!("/v3/projects/{project}");
        let ask = Ask::get("cloudresourcemanager.googleapis.com", path, right);
        let made = self.caller.json(&ask).await?;
        let made = made["createTime"].as_str().and_then(|at| at.parse().ok());
        if let (Some(known), Some(made)) = (known, made.map(day))
            && known <= made
        {
            return Ok(());
        }
        let since = known.map_or_else(
            || "holds nothing yet".to_owned(),
            |known| format!("begins on {known}"),
        );
        let why = format!(
            "Google's table with the bill of the project {project} {since}, so nobody can tell from it what the \
             days from {from} on did cost"
        );
        Err(Failure::new(FailureKind::Unsupported, why).with_fix(
            "Look at that month in Google's console: https://console.cloud.google.com/billing . The months after \
             it are whole",
        ))
    }

    /// The account that pays for the project.
    async fn payer(&self) -> Result<String, Failure> {
        let project = self.caller.login.project().await?;
        let right = "resourcemanager.projects.get";
        let path = format!("/v1/projects/{project}/billingInfo");
        let ask = Ask::get("cloudbilling.googleapis.com", path, right);
        let said = self.caller.json(&ask).await?;
        let name = said["billingAccountName"].as_str().map(last);
        let name = name.filter(|name| !name.is_empty());
        let name = name.ok_or_else(|| unreadable(right, "it names no account that pays"))?;
        Ok(name.to_owned())
    }

    /// Asks BigQuery. With `most` it reads no more than that and answers, and without it only says how much it
    /// would read.
    pub(crate) async fn query(&self, body: &Value) -> Result<Value, Refused> {
        let project = self.caller.login.project().await?;
        let path = format!("/bigquery/v2/projects/{}/queries", encoded(project));
        let right = "bigquery.jobs.create";
        // Asked twice it would be paid for twice.
        let ask = Ask::send("POST", HOST, path, right, body, Again::WhenTooMany);
        self.caller.json(&ask).await
    }

    /// Every row of an answer, also those of its later pages.
    pub(crate) async fn rows(&self, mut said: Value, place: &str) -> Result<Vec<Value>, Refused> {
        let right = "bigquery.jobs.create";
        let project = self.caller.login.project().await?;
        let job = said.pointer("/jobReference/jobId").and_then(Value::as_str);
        let job = job.map(encoded);
        let (mut rows, mut looks, mut pages) = (Vec::new(), 0, 0);
        loop {
            let is_done = said["jobComplete"].as_bool() == Some(true);
            if is_done && said["errors"].as_array().is_some_and(|all| !all.is_empty()) {
                return Err(unreadable(right, "it is not whole"));
            }
            let next = if is_done {
                rows.extend(said["rows"].as_array().into_iter().flatten().cloned());
                let Some(next) = said["pageToken"].as_str().filter(|next| !next.is_empty()) else {
                    // The count is Google's own, so a part that is missing shows.
                    let all = number(&said["totalRows"]).and_then(|all| usize::try_from(all).ok());
                    return if all == Some(rows.len()) {
                        Ok(rows)
                    } else {
                        Err(unreadable(right, "rows are missing in it"))
                    };
                };
                pages += 1;
                format!("&pageToken={}", encoded(next))
            } else {
                looks += 1;
                String::new()
            };
            if looks > LOOKS || pages > PAGES {
                return Err(unreadable(right, "it never ends"));
            }
            let job = job
                .as_ref()
                .ok_or_else(|| unreadable(right, "it names no job"))?;
            let path = format!(
                "/bigquery/v2/projects/{}/queries/{job}?location={}&maxResults=5000&timeoutMs={HOLD}{next}",
                encoded(project),
                encoded(place)
            );
            said = self.caller.json(&Ask::get(HOST, path, right)).await?;
        }
    }
}

fn not_exported(project: &str) -> Failure {
    let why = format!(
        "Google does not write the bill of the project {project} into a table yet, and it gives it no other way"
    );
    Failure::new(FailureKind::NotSetUp, why).with_fix(
        "Switch it on once, as an administrator of the billing account: open \
         https://console.cloud.google.com/billing/export, choose \"Standard usage cost\" and a dataset in this \
         project. Days before that stay missing",
    )
}
