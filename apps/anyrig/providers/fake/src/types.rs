//! What the fake cloud rents.

use anyrig_types::{
    money::Usd,
    specs::{Arch, Gpus, Specs},
};

use crate::{MORE_DISK, PRICE, TYPE};

/// One type, and what an hour of it costs with its disk.
pub(crate) struct Kind {
    pub(crate) name: &'static str,
    pub(crate) price: Usd,
    pub(crate) specs: Specs,
}

fn kind(
    (name, price): (&'static str, Usd),
    (cpus, gib): (u32, u64),
    gpus: Gpus,
    arch: Arch,
) -> Kind {
    let specs = Specs {
        cpus: Some(cpus),
        memory_mib: Some(gib * 1024),
        gpus: Some(gpus),
        arch: Some(arch),
    };
    Kind { name, price, specs }
}

/// The one type of every fake cloud. With `more` there are others beside it, and one of them is the cheapest
/// and says nothing about itself.
pub(crate) fn all(more: bool) -> Vec<Kind> {
    let usd = |cents: u64| Usd::from_micros(cents * 10_000);
    let a10g = |count| Gpus {
        count,
        model: Some("A10G".to_owned()),
        memory_mib: Some(24 * 1024),
    };
    let mut all = vec![kind((TYPE, PRICE), (2, 2), Gpus::NONE, Arch::X86)];
    if more {
        all.extend([
            kind(("m7a.4xlarge", usd(120)), (16, 64), Gpus::NONE, Arch::X86),
            kind(("c7g.8xlarge", usd(150)), (32, 64), Gpus::NONE, Arch::Arm),
            kind(("c7a.8xlarge", usd(180)), (32, 64), Gpus::NONE, Arch::X86),
            kind(("g5.xlarge", usd(130)), (4, 16), a10g(1), Arch::X86),
            kind(("g5.12xlarge", usd(620)), (48, 192), a10g(4), Arch::X86),
            Kind {
                name: "z9.secret",
                price: usd(5),
                specs: Specs::default(),
            },
        ]);
    }
    all
}

/// The disk that is in the price of each type, in GiB.
pub(crate) const USUAL_GIB: u32 = 8;

/// What an hour of a disk costs above the usual one.
pub(crate) fn more_disk(gib: u32) -> Usd {
    Usd::from_micros(MORE_DISK.micros() * u64::from(gib.saturating_sub(USUAL_GIB)))
}

/// What an hour of this type costs with such a disk. One that is not in the list costs as much as the usual one.
pub(crate) fn price_with(name: &str, gib: u32) -> Usd {
    Usd::from_micros(price(name).micros() + more_disk(gib).micros())
}

/// What an hour of this type costs. One that is not in the list costs as much as the usual one.
pub(crate) fn price(name: &str) -> Usd {
    let mut all = all(true).into_iter();
    all.find(|kind| kind.name == name)
        .map_or(PRICE, |kind| kind.price)
}
