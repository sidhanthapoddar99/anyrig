//! Random bytes from the system, for IDs and keys.

use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::Timestamp;

pub fn bytes<const N: usize>() -> Result<[u8; N], Refusal> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)
        .map_err(|e| Refusal::internal(format!("The system gave no random bytes: {e}")))?;
    Ok(bytes)
}

/// A new record's ID, made from the time and random bytes.
pub fn record_id(now: Timestamp) -> Result<RecordId, Refusal> {
    let millis = u64::try_from(now.as_millisecond()).unwrap_or(0);
    Ok(RecordId::from_parts(millis, bytes()?))
}
