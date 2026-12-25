//! A later end of a session that runs. Only Google's side of it: the plan and what is left of the units.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::Timestamp;

use crate::{
    Colab,
    google::runtime::{made_at, record},
    look::unknown,
    start::guard::lives_until,
    units::offers::name_of,
    units::uses::Use,
};

impl Colab {
    /// Whether a session may go on until `end`. It changes nothing, and what nobody can tell is a refusal, because the
    /// session ends well at its old time.
    pub(crate) async fn may_go_on(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        // Google says no time. The moment that the ID was made for is the earlier one, so no session gets too long.
        let since = made_at(&record(id).ok_or_else(|| unknown(id))?);
        self.can_pay_for(id, since, end).await.map_err(|failure| {
            // It is about the question, and no longer time was asked for.
            let is_lost = failure.may_have_happened();
            Failure {
                kind: if is_lost {
                    FailureKind::Unreachable
                } else {
                    failure.kind
                },
                message: format!("{}. The end was not changed", failure.message),
                ..failure
            }
        })
    }

    async fn can_pay_for(&self, id: &str, since: Timestamp, end: Timestamp) -> Result<(), Failure> {
        let runtime = self.caller.runtime(id).await?.ok_or_else(|| {
            let why = format!("Colab says that session {id} is not there any more");
            Failure::new(FailureKind::Unsupported, why).with_fix("Start another one")
        })?;
        let name = runtime.spec.as_ref().and_then(name_of);
        let one = name.as_deref().and_then(Use::named).ok_or_else(|| {
            let why = format!(
                "Google does not say which machine session {id} has, so nobody can tell whether the units last"
            );
            Failure::new(FailureKind::Unsupported, why)
                .with_fix("Let it end at its time, and start another one for the rest of the work")
        })?;
        lives_until(&self.plan().await?, since, end)?;
        let reading = self.caller.units().await?;
        // Every session of the account empties the same balance, so the whole sum counts, and a use that rose.
        let per_hour = one.thousandths_per_hour.max(reading.per_hour);
        reading.lasts(one, per_hour, self.caller.clock.now(), end)
    }
}
