use anyrig_aws_stand_in::Fault;
use anyrig_provider_contract::{Amount, Billing, LineKind, Part, Provider, Tags, Thing};
use anyrig_types::{id::RecordId, money::Usd};
use jiff::civil::date;

use crate::rig::Rig;

const COST: &str = "ce:GetCostAndUsage";
const TAG: &str = "ce:ListCostAllocationTags";

fn money(rig: &Rig) -> &dyn Billing {
    rig.aws.billing().expect("AWS has a bill")
}

/// Each question costs a cent: one for the tags, two pages for the servers, one for what is kept, and one for the rest.
#[tokio::test]
async fn a_bill_is_whole_and_asks_no_more_than_it_has_to() {
    let rig = Rig::new();
    let bill = money(&rig).bill(date(2026, 12, 1), date(2026, 12, 2));
    let bill = bill.await.expect("a bill");
    let sum = |kinds: &[LineKind]| {
        let lines = bill.lines.iter().filter(|line| kinds.contains(&line.kind));
        lines.map(|line| line.amount.micros()).sum::<u64>()
    };
    assert_eq!(sum(&[LineKind::Use]), 1_620_000);
    assert_eq!(
        (sum(&[LineKind::Tax]), sum(&[LineKind::Credit])),
        (190_000, 500_000)
    );
    assert_eq!((bill.is_final, bill.tags), (false, Tags::Seen));
    assert_eq!((rig.times(COST), rig.times(TAG)), (4, 1));
    let kept = bill.lines.iter().filter(|line| line.tag.is_some());
    let kept: Vec<_> = kept
        .map(|line| {
            let tag = line.tag.as_ref().map(RecordId::as_str);
            assert_eq!(tag, Some(anyrig_aws_stand_in::KEPT_TAG));
            (line.part, line.amount.micros())
        })
        .collect();
    let all = [
        (Part::Of(Thing::Snapshot), 300_000),
        (Part::Of(Thing::Bucket), 20_000),
        (Part::Traffic, 50_000),
    ];
    assert_eq!(kept, all);
}

/// Then the same money is in the bill and names nobody, and no question more is paid for.
#[tokio::test]
async fn without_the_tag_of_what_is_kept_its_lines_are_there_without_a_name() {
    let rig = Rig::new();
    rig.stand_in.has_no_kept_tag();
    let bill = money(&rig).bill(date(2026, 12, 1), date(2026, 12, 2));
    let bill = bill.await.expect("a bill");
    let used = bill.lines.iter().filter(|line| line.kind == LineKind::Use);
    assert_eq!(
        used.map(|line| line.amount.micros()).sum::<u64>(),
        1_620_000
    );
    assert!(bill.lines.iter().all(|line| line.tag.is_none()));
    let Tags::SeenOfServers { fix } = bill.tags else {
        panic!("{:?}", bill.tags);
    };
    assert!(fix.contains("anyrig-kept"), "{fix}");
    assert_eq!((rig.times(COST), rig.times(TAG)), (3, 1));
}

/// In an organization only the main account may ask about the tags.
#[tokio::test]
async fn a_bill_needs_no_word_about_the_tag() {
    let rig = Rig::new();
    let refuse = Fault::Refuse(400, "AccessDeniedException");
    rig.stand_in.fail(TAG, refuse);
    let bill = money(&rig).bill(date(2026, 12, 1), date(2026, 12, 2));
    let bill = bill.await.expect("a bill");
    assert_eq!((bill.tags, bill.lines.len()), (Tags::CannotTell, 7));
}

#[tokio::test]
async fn a_bill_never_costs_more_than_was_said_before() {
    let rig = Rig::new();
    rig.stand_in.has_endless_bill();
    let bill = money(&rig).bill(date(2026, 12, 1), date(2026, 12, 2));
    bill.await.expect_err("a page is missing");
    let asked = u64::try_from(rig.times(COST) + rig.times(TAG)).expect("a number");
    assert!(money(&rig).price_of_asking() >= Usd::from_micros(asked * 10_000));
}

/// A second try costs again, and half a bill looks like a small one.
#[tokio::test]
async fn a_question_that_failed_is_not_asked_again() {
    for fault in [
        Fault::Cut,
        Fault::Silent,
        Fault::Garbage("{}"),
        Fault::Refuse(400, "LimitExceededException"),
        Fault::Refuse(500, "InternalServerException"),
    ] {
        let rig = Rig::new();
        rig.stand_in.fail(COST, fault.clone());
        let bill = money(&rig).bill(date(2026, 12, 1), date(2026, 12, 2));
        bill.await.expect_err("no bill");
        assert_eq!(rig.times(COST), 1, "{fault:?}");
    }
}

#[tokio::test]
async fn a_credit_that_is_used_up_is_not_shown_and_a_refusal_is_not_none() {
    let rig = Rig::new();
    let credits = money(&rig).balances().await.expect("credits");
    let left: Vec<_> = credits.iter().map(|one| one.left.clone()).collect();
    let usd = |micros| Amount::Usd(Usd::from_micros(micros));
    assert_eq!(left, [usd(40_500_000), usd(7_000_000)]);
    assert_eq!(credits[1].expires, None);
    let refuse = Fault::Refuse(400, "AccessDeniedException");
    rig.stand_in.fail("billing:GetCredits", refuse);
    money(&rig).balances().await.expect_err("not known");
}
