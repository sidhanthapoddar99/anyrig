use anyrig_aws_stand_in::Fault;
use anyrig_fake::REGION;
use anyrig_provider_contract::{AgeRule, Buckets, Content, FailureKind, Link, Provider, Way};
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

/// A request writes all rules at once, so what a person wrote there has to go back with it.
#[tokio::test]
async fn a_rule_by_age_takes_one_folder_and_leaves_the_rules_of_a_person() {
    let rig = rig();
    let made = s3(&rig).make_bucket(REGION, &rig.label()).await;
    let made = made.expect("made").id;
    let ask = |days| s3(&rig).delete_after(&made, "anyrig/saves/", days);
    let none = AgeRule {
        is_shown: true,
        sooner: Vec::new(),
    };
    // An older anyrig asked for the whole bucket.
    s3(&rig).delete_after(&made, "", 31).await.expect("written");
    assert!(
        rig.stand_in
            .rules(&made)
            .contains("<Prefix></Prefix></Filter><Status>Enabled</Status><Expiration>")
    );
    assert_eq!(ask(31).await, Ok(none.clone()));
    let now = rig.stand_in.rules(&made);
    assert_eq!(now.matches("<Expiration>").count(), 1, "{now}");
    assert!(now.contains("<Prefix>anyrig/saves/</Prefix>") && now.contains(UNFINISHED));
    // Every look asks for it, and nothing is written again.
    let written = rig.times("s3:PutLifecycleConfiguration");
    assert_eq!(ask(31).await, Ok(none));
    assert_eq!(rig.times("s3:PutLifecycleConfiguration"), written);

    let theirs = "<Rule><ID>tidy</ID><Filter><Prefix></Prefix></Filter><Status>Enabled</Status>\
                  <Expiration><Days>3</Days></Expiration></Rule>";
    rig.stand_in.adds_rule(&made, theirs);
    let named = ask(40).await.expect("written");
    assert_eq!((named.is_shown, named.sooner.len()), (true, 1));
    assert_eq!(named.sooner[0].rule.as_deref(), Some("tidy"));
    let now = rig.stand_in.rules(&made);
    assert!(
        now.contains(theirs) && now.contains("<Days>40</Days>"),
        "{now}"
    );
    assert!(!now.contains("<Days>31</Days>"));
}

/// AWS can take a new rule and show the old ones for some minutes.
#[tokio::test]
async fn a_rule_that_does_not_show_yet_is_said_and_is_no_failure() {
    let rig = rig();
    let made = s3(&rig).make_bucket(REGION, &rig.label()).await;
    let made = made.expect("made").id;
    rig.stand_in.keeps_its_rules();
    let said = s3(&rig).delete_after(&made, "anyrig/saves/", 31).await;
    assert!(!said.expect("taken").is_shown);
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

fn content(bytes: u64, first: &str) -> Content {
    Content {
        bytes,
        sha256: Some(format!("{first}{}", "0".repeat(62))),
    }
}

fn part<'a>(url: &'a str, name: &str) -> &'a str {
    let mut parts = url.split(['?', '&']);
    let found = parts.find_map(|part| part.strip_prefix(name));
    found.expect(name)
}

/// S3 checks each header that the signature names, so the size and the hash of the file are among them. The sender
/// writes the size itself, and one that stood there twice would break the request.
#[tokio::test]
async fn an_address_that_is_held_to_one_content_signs_its_size_and_its_hash() {
    let rig = rig();
    let made = s3(&rig).make_bucket(REGION, &rig.label()).await;
    let made = made.expect("made");
    let until = rig.fake.now() + SignedDuration::from_hours(1);
    let held = async |piece, content: &Content| {
        let link = s3(&rig).held_link(&made.id, "a.tar", piece, content, until);
        link.await.expect("a link")
    };
    let link = held(None, &content(5, "ff")).await;
    assert_eq!(
        part(&link.url, "X-Amz-SignedHeaders="),
        "content-length%3Bhost%3Bif-none-match%3Bx-amz-checksum-sha256"
    );
    let names: Vec<_> = link.headers.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["if-none-match", "x-amz-checksum-sha256"]);
    // 32 bytes, of which the first is 255.
    let sum = format!("/{}=", "A".repeat(42)).replacen("/A", "/w", 1);
    assert_eq!(link.headers[1].1, sum);

    let signature = |link: &Link| part(&link.url, "X-Amz-Signature=").to_owned();
    let same = held(None, &content(5, "ff")).await;
    assert_eq!(signature(&link), signature(&same));
    for other in [content(6, "ff"), content(5, "fe")] {
        assert_ne!(signature(&link), signature(&held(None, &other).await));
    }
    // A piece is held to its size, and to its hash when somebody knows that.
    let size = Content {
        bytes: 5,
        sha256: None,
    };
    let piece = held(Some(("copy", 2)), &size).await;
    assert_eq!(
        part(&piece.url, "X-Amz-SignedHeaders="),
        "content-length%3Bhost"
    );
    assert!(piece.headers.is_empty(), "{:?}", names);

    let odd = Content {
        bytes: 5,
        sha256: Some("no hash".to_owned()),
    };
    let refused = s3(&rig).held_link(&made.id, "a.tar", None, &odd, until);
    refused.await.expect_err("nothing holds it");
}
