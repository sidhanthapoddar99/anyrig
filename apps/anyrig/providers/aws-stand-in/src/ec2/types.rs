//! The types of machine, as EC2 describes them.

use anyrig_fake::TYPE;

use super::{list, said};
use crate::{
    No, State, no,
    wire::{Answer, Asked},
};

impl State {
    /// One type by its name, or all of them on pages. One type has a price and is not described.
    pub(super) fn types(&self, asked: &Asked) -> Result<Answer, No> {
        let all = [
            (TYPE, "x86_64", 2, 2048, ""),
            ("t4g.small", "arm64", 2, 2048, ""),
            ("mac2.metal", "arm64_mac", 8, 16_384, ""),
            ("g5.xlarge", "x86_64", 4, 16_384, GPU),
        ];
        let describe = |(name, arch, cpus, memory, more): &(&str, &str, u32, u32, &str)| {
            let bursts = name.starts_with('t');
            format!(
                "<instanceType>{name}</instanceType><burstablePerformanceSupported>{bursts}\
                 </burstablePerformanceSupported><processorInfo><supportedArchitectures><item>{arch}</item>\
                 </supportedArchitectures></processorInfo><vCpuInfo><defaultVCpus>{cpus}</defaultVCpus></vCpuInfo>\
                 <memoryInfo><sizeInMiB>{memory}</sizeInMiB></memoryInfo>{more}"
            )
        };
        if let Some(name) = asked.field("InstanceType.1") {
            let one = all.iter().find(|kind| kind.0 == name);
            let why = || no(400, "InvalidInstanceType", format!("there is no {name}"));
            let one = describe(one.ok_or_else(why)?);
            return Ok(said(asked, &list("instanceTypeSet", [one])));
        }
        let size = asked.field("MaxResults").map(str::parse::<u32>);
        if !matches!(size, Some(Ok(5..=100))) {
            return Err(no(400, "InvalidParameterValue", "no such page"));
        }
        let only = asked.filter("instance-type");
        let all = all
            .iter()
            .filter(|kind| only.as_ref().is_none_or(|names| names.contains(&kind.0)));
        let all = all.map(describe).collect();
        Ok(self.page(asked, "instanceTypeSet", all))
    }
}

const GPU: &str = "<gpuInfo><gpus><item><name>A10G</name><manufacturer>NVIDIA</manufacturer><count>1</count>\
                   <memoryInfo><sizeInMiB>24576</sizeInMiB></memoryInfo></item></gpus>\
                   <totalGpuMemoryInMiB>24576</totalGpuMemoryInMiB></gpuInfo>";
