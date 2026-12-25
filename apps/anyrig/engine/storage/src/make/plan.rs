//! The record of something new, before anybody was asked for it.

use anyrig_base::random;
use anyrig_types::{
    cause::Refusal,
    kept::{GIB, Kept, KeptState, What},
    money::Usd,
    record::{Body, RECORD_VERSION, Record},
    server::Account,
};

use super::Ask;
use crate::{Keeping, date};

/// Letters in a name at the provider. They are random, because such a name can be seen by everybody there.
const NAME: usize = 16;

impl Keeping<'_> {
    /// The record of what will be asked for.
    pub(super) fn plan(
        &self,
        ask: &Ask<'_>,
        account_id: String,
        price: Usd,
    ) -> Result<Record, Refusal> {
        let now = self.clock.now();
        date::check(self.config, now, ask.delete_on)?;
        Ok(Record {
            version: RECORD_VERSION,
            id: random::record_id(now)?,
            owner: self.node.clone(),
            requester: self.node.clone(),
            name: ask.name.clone(),
            description: String::new(),
            project: ask.project.clone(),
            account: Account {
                provider: self.provider.name().to_owned(),
                profile: ask.profile.clone(),
                account_id,
            },
            labels: ask.labels.clone(),
            created_at: now,
            changed_at: now,
            body: Body::Kept(Kept {
                what: ask.what,
                state: KeptState::Wanted,
                provider_id: None,
                parts: Vec::new(),
                region: ask.region.clone(),
                of: ask.server.map(|server| server.id.clone()),
                use_for: ask.use_for,
                delete_on: ask.delete_on,
                most_bytes: ask.most_bytes,
                size: None,
                coming: 0,
                size_is_most: ask.what != What::Bucket,
                per_gib_month: price,
                arch: ask.arch.clone(),
                disk_gib: (ask.what != What::Bucket)
                    .then(|| u32::try_from(ask.most_bytes.div_ceil(GIB)).unwrap_or(u32::MAX)),
                built: ask.built.clone(),
                made_at: None,
                gone_at: None,
                files_go: None,
            }),
        })
    }
}

/// Such as "anyrig-7qm3k…". It says nothing about the person or the project.
pub(super) fn made_up() -> Result<String, Refusal> {
    const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let letters = random::bytes::<NAME>()?.map(|byte| char::from(LETTERS[usize::from(byte % 32)]));
    Ok(format!("anyrig-{}", String::from_iter(letters)))
}
