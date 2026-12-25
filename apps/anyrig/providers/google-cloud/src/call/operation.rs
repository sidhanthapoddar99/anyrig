//! An operation: what Google makes of every change, and what ends some time later.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::SignedDuration;
use serde_json::Value;

use crate::call::{
    Again, Ask, COMPUTE, Caller,
    refused::{Refused, failed, unreadable},
    words::encoded,
};

/// How long a change may take until nobody waits for it any more, and the pause between two questions.
const LONGEST: SignedDuration = SignedDuration::from_mins(5);
const BETWEEN: SignedDuration = SignedDuration::from_secs(1);

impl Caller {
    /// Waits until an operation has ended, and gives its end. A refusal in it is a clear answer. `place` is
    /// such as `zones/europe-west3-a` or `global`.
    pub(crate) async fn done(
        &self,
        place: &str,
        mut operation: Value,
        right: &str,
    ) -> Result<Value, Refused> {
        let project = self.login.project().await?;
        let until = self.clock.now() + LONGEST;
        loop {
            if operation["status"].as_str() == Some("DONE") {
                return failed(right, project, &operation).map_or(Ok(operation), Err);
            }
            if self.clock.now() >= until {
                let why = format!(
                    "Google still works on {right} after {} minutes",
                    LONGEST.as_mins()
                );
                return Err(Failure::new(FailureKind::NoAnswer, why).into());
            }
            let name = operation["name"].as_str().unwrap_or_default().to_owned();
            // Google holds this question until the operation has ended, for two minutes at the longest. A
            // connection that ends before is only asked again.
            let path = format!(
                "projects/{project}/{place}/operations/{}/wait",
                encoded(&name)
            );
            let nothing = Value::Object(serde_json::Map::new());
            let wait = Ask::send(
                "POST",
                COMPUTE,
                format!("/compute/v1/{path}"),
                if place == "global" {
                    "compute.globalOperations.get"
                } else {
                    "compute.zoneOperations.get"
                },
                &nothing,
                Again::WhenTooMany,
            );
            match self.json(&wait).await {
                Ok(now) if now["name"].as_str() == Some(&name) => operation = now,
                Ok(_) => return Err(unreadable(right, "it is about another operation")),
                Err(no) if no.failure.may_have_happened() => {}
                Err(no) if no.failure.kind == FailureKind::Unreachable => {}
                // The change goes on at Google although nobody may look at it.
                Err(mut no) => {
                    no.failure.kind = FailureKind::NoAnswer;
                    return Err(no);
                }
            }
            if operation["status"].as_str() != Some("DONE") {
                self.clock.sleep(BETWEEN).await;
            }
        }
    }
}
