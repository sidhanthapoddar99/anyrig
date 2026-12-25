use anyrig_aws_stand_in::Fault;
use anyrig_base::clock::Clock;
use anyrig_fake::REGION;
use anyrig_provider_contract::{Images, KeptKind, Order, Provider, Wishes};
use jiff::SignedDuration;

use crate::rig::Rig;

fn images(rig: &Rig) -> &dyn Images {
    rig.aws.images().expect("AWS has images")
}

/// AWS has no token against a second image, so only the tag of the record prevents one.
#[tokio::test]
async fn a_lost_answer_makes_no_second_image() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let label = rig.label();
    rig.stand_in.fail("ec2:CreateImage", Fault::Silent);
    let keep = || images(&rig).keep(&machine.id, KeptKind::Image, &label);
    let kept = keep().await.expect("found by its tag");
    assert_eq!((kept.tag.as_ref(), kept.parts.len()), (Some(&label.tag), 1));
    assert_eq!(keep().await.expect("the same").id, kept.id);
    assert_eq!(rig.times("ec2:CreateImage"), 1);
    // The snapshot below it counts once.
    assert_eq!(rig.stand_in.kept().len(), 2);
    assert_eq!(images(&rig).kept(REGION).await.expect("a list").len(), 1);

    let order = Order {
        wishes: Wishes {
            image: Some(kept.id.clone()),
            ..Wishes::default()
        },
        ..rig.order()
    };
    rig.aws.start(&order).await.expect("started from it");
    let own = kept.id.split('/').nth(1).expect("its ID");
    assert_eq!(rig.stand_in.last("ec2:RunInstances")["ImageId"], own);

    // A fee for each hour is not in the price that somebody agreed to.
    rig.stand_in.images_have_a_fee();
    let refused = rig.aws.start(&order).await.expect_err("it costs more");
    assert!(refused.message.contains("Red Hat"), "{refused:?}");
    assert_eq!(rig.times("ec2:RunInstances"), 2);
}

/// While AWS makes an image it shows no snapshot, so no proof names the one that is left. Its record finds it.
#[tokio::test]
async fn a_snapshot_that_nobody_wrote_down_keeps_its_image_open() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let since = rig.fake.now();
    let label = rig.label();
    rig.stand_in.hides_snapshots();
    rig.stand_in.leaves_snapshots();
    let kept = images(&rig).keep(&machine.id, KeptKind::Image, &label);
    let kept = kept.await.expect("kept");
    assert!(kept.parts.is_empty());
    rig.stand_in.fail(
        "ec2:DeleteSnapshot",
        Fault::Refuse(403, "UnauthorizedOperation"),
    );
    let delete = || images(&rig).delete_kept(&kept.id, &kept.parts);
    delete().await.expect_err("the snapshot stays");
    rig.fake.pass_time(SignedDuration::from_hours(2));
    let gone = || images(&rig).kept_is_gone(&kept.id, &kept.parts, since);
    assert_eq!((rig.stand_in.kept().len(), gone().await), (1, Ok(false)));
    delete().await.expect("the rest of it");
    assert_eq!(gone().await, Ok(true));
    assert!(rig.stand_in.kept().is_empty());
}

/// AWS shows nothing of a deleted image, and says the same of one that is a moment old. Only whoever heard that it was
/// deleted can tell the two apart.
#[tokio::test]
async fn what_aws_said_it_deleted_is_gone_at_once() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let since = rig.fake.now();
    for kind in [KeptKind::Image, KeptKind::Snapshot] {
        let kept = images(&rig).keep(&machine.id, kind, &rig.label()).await;
        let kept = kept.expect("kept");
        let deleted = images(&rig).delete_kept(&kept.id, &kept.parts).await;
        deleted.expect("deleted");
        let gone = images(&rig).kept_is_gone(&kept.id, &kept.parts, since);
        assert_eq!(gone.await, Ok(true), "{kind:?}");
        let other = rig.again();
        let other = other.images().expect("AWS has images");
        let gone = other.kept_is_gone(&kept.id, &kept.parts, since);
        assert_eq!(gone.await, Ok(false), "{kind:?}");
    }
}

/// A snapshot that stays bills on without its image.
#[tokio::test]
async fn an_image_is_gone_only_with_its_snapshots() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let since = rig.fake.now();
    let label = rig.label();
    let kept = images(&rig).keep(&machine.id, KeptKind::Image, &label);
    let kept = kept.await.expect("kept");
    rig.stand_in.leaves_snapshots();
    rig.fake.pass_time(SignedDuration::from_hours(2));
    let refuse = Fault::Refuse(403, "UnauthorizedOperation");
    rig.stand_in.fail("ec2:DeleteSnapshot", refuse);
    let gone = || images(&rig).kept_is_gone(&kept.id, &kept.parts, since);
    let left = images(&rig).delete_kept(&kept.id, &kept.parts).await;
    let left = left.expect_err("the snapshot stays");
    assert!(left.message.contains(&kept.parts[0]), "{left:?}");
    assert_eq!(gone().await, Ok(false));
    let again = images(&rig).delete_kept(&kept.id, &kept.parts).await;
    again.expect("the rest of it");
    assert_eq!(gone().await, Ok(true));
}

/// What AWS gave up bills like any other, so it is given back with that word and never as if nothing had come.
#[tokio::test]
async fn what_aws_gave_up_is_given_back_as_failed() {
    let rig = Rig::new();
    let machine = rig.start().await;
    rig.stand_in.gives_up_images();
    for kind in [KeptKind::Image, KeptKind::Snapshot] {
        let kept = images(&rig).keep(&machine.id, kind, &rig.label()).await;
        let kept = kept.expect("it is there");
        assert_eq!((kept.is_ready, kept.has_failed), (false, true), "{kind:?}");
        let found = images(&rig).kept(REGION).await.expect("a list");
        assert_eq!((found.len(), found[0].has_failed), (1, true), "{kind:?}");
        let order = Order {
            wishes: Wishes {
                image: Some(kept.id.clone()),
                ..Wishes::default()
            },
            ..rig.order()
        };
        rig.aws.start(&order).await.expect_err("nobody can use it");
        let deleted = images(&rig).delete_kept(&kept.id, &kept.parts).await;
        deleted.expect("deleted like any other");
    }
    assert!(rig.stand_in.kept().is_empty());
}

/// AWS names it with an image. Of a snapshot it says it only to whoever asks for those that everybody can use.
#[tokio::test]
async fn what_everybody_can_use_is_named_also_when_only_a_snapshot_below_is_open() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let mut ids = Vec::new();
    for kind in [KeptKind::Image, KeptKind::Image, KeptKind::Snapshot] {
        let kept = images(&rig).keep(&machine.id, kind, &rig.label()).await;
        ids.push(kept.expect("kept"));
    }
    let open = async || {
        let all = images(&rig).kept(REGION).await.expect("a list");
        let its = |id: &String| all.iter().find(|one| one.id == *id).expect("listed");
        let each = ids.iter().map(|one| its(&one.id).is_public);
        each.collect::<Vec<_>>()
    };
    assert_eq!(open().await, [Some(false); 3]);
    let own = |id: &str| id.split('/').nth(1).expect("AWS's ID").to_owned();
    rig.stand_in.opens_to_all(&own(&ids[0].id));
    rig.stand_in.opens_to_all(&ids[1].parts[0]);
    assert_eq!(open().await, [Some(true), Some(true), Some(false)]);
    rig.stand_in.opens_to_all(&own(&ids[2].id));
    assert_eq!(open().await, [Some(true); 3]);
}
