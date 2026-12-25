use anyrig_aws_stand_in::Fault;
use anyrig_fake::REGION;
use anyrig_provider_contract::{Buckets, FailureKind, Provider, Way};
use jiff::SignedDuration;

use anyrig_base::clock::Clock;

use crate::rig::Rig;

const CREATE: &str = "s3:CreateBucket";
const UNFINISHED: &str = "AbortIncompleteMultipartUpload";

/// AWS's IDs of accounts have twelve digits, and a bucket's name holds one.
fn rig() -> Rig {
    let rig = Rig::new();
    rig.fake.switch_account("123456789012");
    rig
}

fn s3(rig: &Rig) -> &dyn Buckets {
    Provider::buckets(&rig.aws).expect("AWS has buckets")
}

#[tokio::test]
async fn a_bucket_is_closed_and_its_record_finds_it_again() {
    let rig = rig();
    let label = rig.label();
    let made = s3(&rig).make_bucket(REGION, &label).await.expect("made");
    assert_eq!(s3(&rig).is_private(&made.id).await, Ok(true));
    let again = s3(&rig).make_bucket(REGION, &label).await.expect("again");
    assert_eq!(
        (again.id, rig.stand_in.buckets().len()),
        (made.id.clone(), 1)
    );
    let found = s3(&rig).buckets().await.expect("a list");
    assert_eq!(found.len(), 1);
    assert_eq!(
        (&found[0].tag, found[0].is_public),
        (&Some(label.tag), Some(false))
    );
    s3(&rig).delete_bucket(&made.id).await.expect("deleted");
    assert_eq!(s3(&rig).bucket_is_gone(&made.id).await, Ok(true));
}

/// Whichever step gets no answer or a wrong one, either a closed bucket is given back or none is left.
#[tokio::test]
async fn a_bucket_that_is_not_shown_as_closed_is_deleted_again() {
    let rig = rig();
    rig.stand_in.opens_buckets();
    let refused = s3(&rig).make_bucket(REGION, &rig.label()).await;
    assert_eq!(refused.expect_err("open").kind, FailureKind::NotSetUp);
    assert!(rig.stand_in.buckets().is_empty());
    for step in [
        "s3:PutBucketPublicAccessBlock",
        "s3:PutLifecycleConfiguration",
        "s3:GetBucketPublicAccessBlock",
    ] {
        let rig = self::rig();
        rig.stand_in.fail(step, Fault::Refuse(403, "AccessDenied"));
        let refused = s3(&rig).make_bucket(REGION, &rig.label()).await;
        assert_eq!(refused.expect_err(step).kind, FailureKind::NotAllowed);
        assert!(rig.stand_in.buckets().is_empty(), "{step}");
    }
}

/// The name is fixed, so asking again makes no second bucket, and the steps after a lost answer are done all the same.
#[tokio::test]
async fn a_bucket_whose_answer_was_lost_gets_its_locks_and_its_rule() {
    let rig = rig();
    rig.stand_in.fail(CREATE, Fault::Silent);
    let made = s3(&rig).make_bucket(REGION, &rig.label()).await;
    let made = made.expect("asked again");
    assert_eq!(rig.stand_in.buckets(), std::slice::from_ref(&made.id));
    assert_eq!(s3(&rig).is_private(&made.id).await, Ok(true));
    assert!(rig.stand_in.rules(&made.id).contains(UNFINISHED));

    // Pieces that nobody finishes bill and show nowhere, so the rule is there before the first one.
    rig.stand_in.has_no_rules(&made.id);
    let begun = s3(&rig).begin_pieces(&made.id, "copies/a.tar").await;
    begun.expect("begun");
    assert!(rig.stand_in.rules(&made.id).contains(UNFINISHED));
}

/// A later no says nothing about the try before it.
#[tokio::test]
async fn a_bucket_that_may_be_there_is_never_called_not_made() {
    let no = || Fault::Refuse(403, "AccessDenied");
    for first in [Fault::Silent, Fault::Refuse(500, "InternalError")] {
        let rig = rig();
        rig.stand_in.fail(CREATE, first.clone());
        for _ in 0..3 {
            rig.stand_in.fail(CREATE, no());
        }
        let refused = s3(&rig).make_bucket(REGION, &rig.label()).await;
        let refused = refused.expect_err("nobody knows");
        assert!(refused.may_have_happened(), "{first:?}: {refused:?}");
    }
    let rig = rig();
    rig.stand_in.fail(CREATE, no());
    let refused = s3(&rig).make_bucket(REGION, &rig.label()).await;
    assert_eq!(refused.expect_err("no").kind, FailureKind::NotAllowed);
    assert_eq!(rig.times(CREATE), 1);
}

#[tokio::test]
async fn a_bucket_with_a_file_and_one_of_somebody_else_are_never_deleted() {
    let rig = rig();
    let made = s3(&rig).make_bucket(REGION, &rig.label()).await;
    let made = made.expect("made");
    rig.stand_in.put_file(&made.id, "copies/a b.tar");
    s3(&rig)
        .delete_bucket(&made.id)
        .await
        .expect_err("not empty");
    assert_eq!(rig.times("s3:DeleteBucket"), 0);
    let page = s3(&rig).objects(&made.id, "", None).await.expect("a list");
    assert_eq!(page.items.len(), 1);

    let asked = rig.stand_in.asked().len();
    for other in ["photos", "anyrig-photos"] {
        s3(&rig).delete_bucket(other).await.expect_err(other);
        s3(&rig).delete_object(other, "a").await.expect_err(other);
    }
    // Without a name for the file this would be a request that deletes the bucket.
    s3(&rig)
        .delete_object(&made.id, "")
        .await
        .expect_err("no key");
    assert_eq!(rig.stand_in.asked().len(), asked, "nobody was asked");
}

#[tokio::test]
async fn an_address_ends_with_its_keys_and_is_never_shown() {
    let rig = rig();
    let made = s3(&rig).make_bucket(REGION, &rig.label()).await;
    let made = made.expect("made");
    let week = rig.fake.now() + SignedDuration::from_hours(24 * 6);
    let link = s3(&rig)
        .link(&made.id, "copies/a.tar", Way::Put, week)
        .await;
    let link = link.expect("a link");
    assert!(link.until < week, "the keys of a sign-in hold for hours");
    assert!(link.url.contains("X-Amz-Signature="));
    assert!(!format!("{link:?}").contains("X-Amz"));
    let climbs = s3(&rig).link(&made.id, "a/../b", Way::Get, week).await;
    climbs.expect_err("another file");
}
