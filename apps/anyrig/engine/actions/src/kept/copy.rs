//! Copies to and from a bucket.

use anyrig_access::Carrier;
use anyrig_base::stop::Asked;
use anyrig_storage::{Copying, Leaves, Tell, Traffic, traffic_price};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    money::Usd,
    record::Record,
    words::{bytes, clean, cost, count},
};
use schemars::JsonSchema;
use serde::Serialize;

use super::{find, given::Place, remove::files_text};
use crate::{Engine, Login, find::to_work_on, strangers::Question};

/// A copy that is whole.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Copied {
    /// anyrig's own ID of this copy.
    pub id: RecordId,
    pub bucket: RecordId,
    pub bucket_name: String,
    /// The server on the other side. Nothing for this computer.
    pub server: Option<RecordId>,
    /// Whether the files went into the bucket.
    pub into_bucket: bool,
    pub files: u64,
    pub bytes: u64,
    /// The files that were there already with the same content, so they were not sent again.
    pub same: u64,
    /// The files that may hold secrets, so they stayed where they are.
    pub left_out: Vec<String>,
    /// What the traffic of this copy costs at most, which the caps count. Nothing when nobody knows the price of a part
    /// of it, and then no cap counts that part.
    pub traffic: Option<Usd>,
}

/// What to ask before files of a bucket go to a stranger's machine. Nothing for every other copy.
pub fn before_copy(engine: &Engine, from: &Place, to: &Place) -> Result<Option<Question>, Refusal> {
    let (Place::Bucket { bucket, .. }, Place::Server { server, .. }) = (from, to) else {
        return Ok(None);
    };
    let bucket = find::one(engine, What::Bucket, bucket)?.on_record()?;
    let server = to_work_on(engine, server)?.on_record(engine)?;
    let login = Login {
        provider: &server.account.provider,
        profile: &server.account.profile,
    };
    engine.before_copy_of_bucket(login, &bucket)
}

/// What a GiB costs that leaves this provider's region. The price of the machine itself goes first, where its provider
/// said one with the offer.
async fn leaves(
    engine: &Engine,
    record: &Record,
    region: &str,
    of_machine: Option<Usd>,
) -> Result<Leaves, Refusal> {
    if let Some(each) = of_machine {
        return Ok(Leaves::At(each));
    }
    let account = &record.account;
    let provider = engine.provider(&account.provider, &account.profile)?;
    let price = traffic_price(&*provider, region).await?;
    Ok(price.map_or(Leaves::NotKnown, Leaves::At))
}

/// Where a bucket lies.
fn region_of(bucket: &Record) -> Result<&str, Refusal> {
    let region = bucket.kept().map(|kept| kept.region.as_str());
    region.ok_or_else(|| Refusal::internal("A bucket without its region"))
}

/// Where a rented server runs: its provider and its region.
fn place_of(server: &Record) -> Option<(&str, &str)> {
    let its = server.server()?;
    Some((&server.account.provider, &its.region))
}

/// Whether the bucket lies in this region of this provider, where nothing between the two costs anything.
fn is_near(bucket: &Record, to: (&str, &str)) -> Result<bool, Refusal> {
    Ok((bucket.account.provider.as_str(), region_of(bucket)?) == to)
}

/// What a GiB costs that this server sends to this bucket. What leaves a server of the person's own costs nothing.
pub async fn out_of_server(
    engine: &Engine,
    server: &Record,
    bucket: &Record,
) -> Result<Leaves, Refusal> {
    let Some((its, place)) = server.server().zip(place_of(server)) else {
        return Ok(Leaves::Free);
    };
    if is_near(bucket, place)? {
        return Ok(Leaves::Free);
    }
    leaves(engine, server, &its.region, its.beside.traffic_each).await
}

/// What a GiB costs that a server reads from this bucket, by the provider and the region that it runs in. Without one
/// it goes to a computer of the person's own.
pub async fn out_of_bucket(
    engine: &Engine,
    bucket: &Record,
    to: Option<(&str, &str)>,
) -> Result<Leaves, Refusal> {
    if let Some(to) = to
        && is_near(bucket, to)?
    {
        return Ok(Leaves::Free);
    }
    leaves(engine, bucket, region_of(bucket)?, None).await
}

/// What the bytes of a copy cost on their way. What leaves this computer costs nothing.
async fn traffic(
    engine: &Engine,
    bucket: &Record,
    server: Option<&Record>,
    into_bucket: bool,
) -> Result<Traffic, Refusal> {
    if into_bucket && server.is_none() {
        return Ok(Traffic::default());
    }
    Ok(Traffic {
        from_bucket: out_of_bucket(engine, bucket, server.and_then(place_of)).await?,
        from_server: match server.filter(|_| into_bucket) {
            Some(server) => out_of_server(engine, server, bucket).await?,
            None => Leaves::Free,
        },
    })
}

/// Copies files between a bucket and a server or this computer.
pub async fn copy(
    engine: &Engine,
    from: &Place,
    to: &Place,
    replace: bool,
    asked: &Asked,
    tell: Tell<'_>,
) -> Result<Copied, Refusal> {
    let (bucket, prefix, other, into_bucket) = match (from, to) {
        (other, Place::Bucket { bucket, prefix }) if !matches!(other, Place::Bucket { .. }) => {
            (bucket, prefix, other, true)
        }
        (Place::Bucket { bucket, prefix }, other) if !matches!(other, Place::Bucket { .. }) => {
            (bucket, prefix, other, false)
        }
        _ => {
            return Err(Refusal::new(
                Cause::Usage,
                "One side of the copy, and only one, has to be a bucket",
                "Write it as bucket:NAME/FOLDER. Between this computer and a server use push and pull",
            ));
        }
    };
    let record = find::one(engine, What::Bucket, bucket)?.on_record()?;
    let provider = engine.provider(&record.account.provider, &record.account.profile)?;
    let host_record = match other {
        Place::Server { server, .. } => Some(to_work_on(engine, server)?.on_record(engine)?),
        _ => None,
    };
    if let Some(record) = &host_record {
        engine.look_for_address(record).await;
    }
    let host = host_record.as_ref().map(|record| engine.host(record));
    let path = match other {
        Place::Here(path) | Place::Server { path, .. } => path.clone(),
        Place::Bucket { .. } => return Err(Refusal::internal("Two buckets in one copy")),
    };
    let copying = Copying {
        bucket: &record,
        prefix: prefix.clone(),
        carrier: host.as_ref().map_or(Carrier::Here, Carrier::Server),
        server: host_record.as_ref().map(|record| record.id.clone()),
        path,
        replace,
        traffic: traffic(engine, &record, host_record.as_ref(), into_bucket).await?,
        asked,
        tell,
    };
    let keeping = engine.keeping(&*provider);
    let copied = if into_bucket {
        keeping.send(&copying).await?
    } else {
        keeping.fetch(&copying).await?
    };
    Ok(Copied {
        id: copied.id,
        bucket: record.id.clone(),
        bucket_name: record.name.clone(),
        server: copying.server.clone(),
        into_bucket,
        files: copied.files,
        bytes: copied.bytes,
        same: copied.same,
        left_out: copied.left_out,
        traffic: copied.traffic,
    })
}

impl Copied {
    pub fn says(&self) -> String {
        let name = clean(&self.bucket_name);
        let way = if self.into_bucket { "into" } else { "out of" };
        let mut text = format!(
            "{}, {}, copied {way} bucket {name}.",
            files_text(self.files),
            bytes(self.bytes)
        );
        match self.traffic {
            Some(Usd::ZERO) => {}
            Some(most) => text.push_str(&format!(
                " Its traffic costs at most {}, and the caps count it.",
                cost(most)
            )),
            None => {
                text.push_str(" Nobody says what all of its traffic costs, so no cap counts that.");
            }
        }
        if self.same > 0 {
            text.push_str(&format!(
                " {} there already with the same content.",
                match self.same {
                    1 => "1 was".to_owned(),
                    many => format!("{many} were"),
                }
            ));
        }
        if !self.left_out.is_empty() {
            text.push_str(&format!(
                " {} left out, because they may hold secrets: {}.",
                count(self.left_out.len(), "file"),
                clean(&self.left_out.join(", "))
            ));
        }
        text
    }
}
