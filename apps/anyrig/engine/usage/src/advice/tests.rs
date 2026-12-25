use anyrig_provider_contract::More;
use anyrig_types::{
    id::RecordId,
    server::Capacity,
    specs::{Arch, Gpus},
};

use super::*;
use crate::fit::tests::used;

fn offer(name: &str, cpus: u32, gib: Option<u64>, micros: u64, arch: Arch) -> Offer {
    Offer {
        server_type: name.to_owned(),
        region: "r1".to_owned(),
        capacity: Capacity::OnDemand,
        price_per_hour: Usd::from_micros(micros),
        specs: Specs {
            cpus: Some(cpus),
            memory_mib: gib.map(|gib| gib * 1024),
            gpus: Some(Gpus::NONE),
            arch: Some(arch),
        },
        as_of: Timestamp::UNIX_EPOCH,
        more: More::default(),
    }
}

fn prices() -> Vec<Offer> {
    vec![
        offer("large", 16, Some(64), 680_000, Arch::X86),
        offer("unknown", 16, None, 1000, Arch::X86),
        // Nobody knows what it costs, and that is not nothing.
        offer("no-price", 8, Some(32), 0, Arch::X86),
        offer("other-chip", 16, Some(64), 2000, Arch::Arm),
        offer("small", 2, Some(16), 50_000, Arch::X86),
        offer("fits", 4, Some(16), 170_000, Arch::X86),
        offer("fits-too", 8, Some(32), 340_000, Arch::X86),
    ]
}

#[test]
fn the_cheapest_type_that_is_certain_to_do_is_named_with_the_saving() {
    let advice = advise(&used(), &[], Some(&prices()));
    let better = advice.offer.expect("a type");
    assert_eq!(better.server_type, "fits");
    assert_eq!(advice.saving, Some(Usd::from_micros(510_000)));
    assert_eq!(
        advice.text,
        "It used 3 of 16 cores and 8 GiB of 64 GiB. A fits at $0.17/h would do, instead of $0.68/h. This run \
         would have cost $0.51 less, if it takes as long."
    );
    assert_eq!(advice.need.as_deref(), Some("cpus=4,mem=10G"));
    // Without prices it names what is enough, and no saving.
    let advice = advise(&used(), &[], None);
    assert_eq!((advice.offer, advice.saving), (None, None));
    assert!(advice.text.ends_with("4 cores and 10 GiB would do."));
}

#[test]
fn a_saving_below_a_tenth_and_a_type_without_its_processor_give_none() {
    let near = [
        offer("large", 16, Some(64), 680_000, Arch::X86),
        offer("fits", 4, Some(16), 620_000, Arch::X86),
    ];
    let advice = advise(&used(), &[], Some(&near));
    assert_eq!((advice.offer, advice.saving), (None, None));
    let advice = advise(&used(), &[], Some(&near[1..]));
    assert_eq!((advice.offer, advice.saving), (None, None));
}

#[test]
fn an_earlier_run_that_needed_more_counts_too() {
    let other = |cores| RunUse {
        run: RecordId::from_parts(2, [7; 10]),
        cores_p95: Some(cores),
        ..used()
    };
    let advice = advise(&used(), &[other(5000)], Some(&prices()));
    assert_eq!(advice.offer.expect("a type").server_type, "fits-too");
    let mut different = other(5000);
    different.command = vec!["test".to_owned()];
    let advice = advise(&used(), &[different], Some(&prices()));
    assert_eq!(advice.offer.expect("a type").server_type, "fits");
}

#[test]
fn units_are_never_told_as_bare_dollars() {
    use anyrig_provider_contract::{Amount, Worth};
    use anyrig_types::units::{OwnPrice, Rate};

    let each = Usd::from_micros(100_000);
    let mut prices = prices();
    for offer in &mut prices {
        offer.more.own_price = Some(Amount::Units {
            name: "ACT".to_owned(),
            thousandths: offer.price_per_hour.micros() / 100,
            worth: Some(Worth {
                each,
                from: "a test".to_owned(),
                as_of: None,
            }),
        });
    }
    let run = RunUse {
        own_price: Some(OwnPrice {
            unit: "ACT".to_owned(),
            thousandths_per_hour: 6800,
            rate: Some(Rate {
                each,
                from: "a test".to_owned(),
                as_of: None,
            }),
        }),
        ..used()
    };
    let advice = advise(&run, &[], Some(&prices));
    assert_eq!(advice.saving, None);
    let end = "A fits at 1.7 ACT an hour, $0.17 at $0.10 each (a test) would do, instead of 6.8 ACT an hour, $0.68 at \
               $0.10 each (a test).";
    assert!(advice.text.ends_with(end), "{}", advice.text);
    assert_eq!(
        words::cost_text(&run),
        "6.8 ACT, $0.68 at $0.10 each (a test)"
    );
}

#[test]
fn an_own_server_gets_the_needs_and_no_type_to_buy() {
    let own = RunUse {
        region: None,
        server_type: None,
        capacity: None,
        price_per_hour: None,
        cost: None,
        ..used()
    };
    let advice = advise(&own, &[], None);
    assert!(advice.text.ends_with("4 cores and 10 GiB would do."));
    let advice = advise(&own, &[], Some(&prices()));
    assert_eq!((advice.offer, advice.saving), (None, None));
    assert_eq!(words::cost_text(&own), "not known");
}

#[test]
fn a_larger_machine_names_no_saving() {
    let full = RunUse {
        cores_p95: Some(16_000),
        cpu_full_seconds: Some(2880),
        ..used()
    };
    let mut prices = prices();
    prices.push(offer("huge", 32, Some(64), 1_360_000, Arch::X86));
    let advice = advise(&full, &[], Some(&prices));
    assert_eq!(advice.verdict, Verdict::Bigger);
    assert_eq!(advice.offer.expect("a type").server_type, "huge");
    assert_eq!(advice.saving, None);
    assert!(
        advice.text.contains("full for 80 percent"),
        "{}",
        advice.text
    );
}
