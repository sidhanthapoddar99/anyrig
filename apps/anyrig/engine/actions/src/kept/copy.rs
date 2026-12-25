//! Copies to and from a bucket.

use anyrig_access::Carrier;
use anyrig_base::stop::Asked;
use anyrig_storage::{Copying, Tell};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    words::{bytes, clean, count},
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
