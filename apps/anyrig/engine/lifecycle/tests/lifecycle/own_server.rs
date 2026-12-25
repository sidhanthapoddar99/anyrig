//! A person's own server fits the same interface. It is never started, extended or ended, and nothing
//! above the interface has to know why.

use anyrig_lifecycle::Lifecycle;
use anyrig_provider_contract::{
    Abilities, Address, Failure, FailureKind, Machine, Offer, Order, OwnEnd, Provider,
};
use anyrig_types::{cause::Cause, id::RecordId};
use async_trait::async_trait;
use jiff::Timestamp;

use crate::rig::{HOURS, Rig, request};

struct OwnServer;

fn cannot<T>() -> Result<T, Failure> {
    Err(Failure::new(
        FailureKind::Unsupported,
        "it is the person's own",
    ))
}

#[async_trait]
impl Provider for OwnServer {
    fn name(&self) -> &'static str {
        // The name of the account in the rig's records, so that these reach this provider.
        anyrig_fake::NAME
    }

    fn abilities(&self) -> Abilities {
        Abilities {
            starts_and_ends: false,
            own_end: OwnEnd::Never,
            end_moves: false,
            bills_after_own_end: false,
            takes_keys: false,
        }
    }

    async fn account_id(&self) -> Result<String, Failure> {
        Ok("this computer".to_owned())
    }

    async fn offers(&self, _region: &str) -> Result<Vec<Offer>, Failure> {
        Ok(Vec::new())
    }

    async fn start(&self, _order: &Order) -> Result<Machine, Failure> {
        cannot()
    }

    async fn find(&self, _tag: &RecordId, _region: &str) -> Result<Vec<Machine>, Failure> {
        Ok(Vec::new())
    }

    async fn look(&self, _id: &str) -> Result<Option<Machine>, Failure> {
        Ok(None)
    }

    async fn address(&self, _id: &str) -> Result<Option<Address>, Failure> {
        cannot()
    }

    async fn prove_end(&self, _id: &str) -> Result<Option<Timestamp>, Failure> {
        Ok(None)
    }

    async fn move_end(&self, _id: &str, _end: Timestamp) -> Result<(), Failure> {
        cannot()
    }

    async fn mark_proved(&self, _id: &str) -> Result<(), Failure> {
        cannot()
    }

    async fn end(&self, _id: &str, _disks: &[String]) -> Result<(), Failure> {
        cannot()
    }

    async fn is_gone(
        &self,
        _id: &str,
        _disks: &[String],
        _since: Timestamp,
    ) -> Result<bool, Failure> {
        cannot()
    }
}

#[tokio::test]
async fn an_own_server_is_never_started_extended_or_ended() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    let own = Lifecycle {
        provider: &OwnServer,
        ..rig.life()
    };
    assert_eq!(
        own.start(&request())
            .await
            .expect_err("nothing to rent")
            .cause,
        Cause::Unsupported
    );
    let refusal = own
        .extend(&id, rig.end_time(HOURS + 1))
        .await
        .expect_err("no end to move");
    assert_eq!(refusal.cause, Cause::Unsupported);
    assert_eq!(
        own.end(&id).await.expect_err("another account").cause,
        Cause::NotOurs
    );
    assert_eq!(rig.records().len(), 2, "a refusal writes no record");
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}
