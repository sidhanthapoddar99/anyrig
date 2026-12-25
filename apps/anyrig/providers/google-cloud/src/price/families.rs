//! The families and the GPUs whose price anyrig can add up, with the words that Google's price list has for them.

use anyrig_types::specs::Arch;

/// A family whose price is the sum of its cores and its memory, with the words of the price list for both.
pub(crate) struct Family {
    pub(crate) name: &'static str,
    pub(crate) core: &'static str,
    pub(crate) memory: &'static str,
    pub(crate) arch: Arch,
}

const fn family(
    name: &'static str,
    core: &'static str,
    memory: &'static str,
    arch: Arch,
) -> Family {
    Family {
        name,
        core,
        memory,
        arch,
    }
}

/// Only these are offered. Every other family needs a disk of another kind, a reservation, or has parts in its
/// price that are not added up here. A word that does not match the price list leaves its family out.
pub(crate) const FAMILIES: [Family; 12] = [
    family("e2", "E2 Instance Core", "E2 Instance Ram", Arch::X86),
    family(
        "n1",
        "N1 Predefined Instance Core",
        "N1 Predefined Instance Ram",
        Arch::X86,
    ),
    family("n2", "N2 Instance Core", "N2 Instance Ram", Arch::X86),
    family(
        "n2d",
        "N2D AMD Instance Core",
        "N2D AMD Instance Ram",
        Arch::X86,
    ),
    family(
        "c2",
        "Compute optimized Core",
        "Compute optimized Ram",
        Arch::X86,
    ),
    family(
        "c2d",
        "C2D AMD Instance Core",
        "C2D AMD Instance Ram",
        Arch::X86,
    ),
    family(
        "t2d",
        "T2D AMD Instance Core",
        "T2D AMD Instance Ram",
        Arch::X86,
    ),
    family(
        "t2a",
        "T2A Arm Instance Core",
        "T2A Arm Instance Ram",
        Arch::Arm,
    ),
    family("c3", "C3 Instance Core", "C3 Instance Ram", Arch::X86),
    family("c3d", "C3D Instance Core", "C3D Instance Ram", Arch::X86),
    family("g2", "G2 Instance Core", "G2 Instance Ram", Arch::X86),
    family("a2", "A2 Instance Core", "A2 Instance Ram", Arch::X86),
];

pub(crate) struct GpuModel {
    /// Google's own name.
    pub(crate) name: &'static str,
    /// The words of the price list.
    pub(crate) words: &'static str,
    pub(crate) model: &'static str,
    pub(crate) memory_gib: u64,
}

/// A GPU that is not here has no price, so a type with it is not offered.
pub(crate) const GPUS: [GpuModel; 3] = [
    GpuModel {
        name: "nvidia-tesla-t4",
        words: "Nvidia Tesla T4 GPU",
        model: "T4",
        memory_gib: 16,
    },
    GpuModel {
        name: "nvidia-l4",
        words: "Nvidia L4 GPU",
        model: "L4",
        memory_gib: 24,
    },
    GpuModel {
        name: "nvidia-tesla-a100",
        words: "Nvidia Tesla A100 GPU",
        model: "A100",
        memory_gib: 40,
    },
];

pub(crate) fn known(family: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|known| known.name == family)
}
