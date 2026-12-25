//! What each type has, as AWS describes the types of a region.

use std::collections::BTreeMap;

use anyrig_types::specs::{Arch, Gpus, Specs};
use roxmltree::Node;

use crate::{
    call::{Caller, param},
    price::only_type,
    refused::Refused,
    xml::{self, Unreadable},
};

/// The most that AWS puts on one page of this list.
const PAGE: &str = "100";

impl Caller {
    /// Every type that this region has, by its name.
    pub(crate) async fn types(
        &self,
        region: &str,
        only: Option<&str>,
    ) -> Result<BTreeMap<String, Specs>, Refused> {
        let mut params = vec![param("MaxResults", PAGE)];
        params.extend(only_type(only));
        let all = self.all(region, "DescribeInstanceTypes", params, read);
        Ok(all.await?.into_iter().collect())
    }
}

fn read(root: Node<'_, '_>) -> Result<Vec<(String, Specs)>, Unreadable> {
    let types = xml::items(root, "instanceTypeSet")?;
    let one = |item: &Node<'_, '_>| {
        let name = xml::needed(*item, "instanceType")?;
        Ok((name.to_owned(), specs(*item)))
    };
    types.iter().map(one).collect()
}

/// A field that is missing or is no number is not known. AWS documents every one of them as optional.
fn specs(item: Node<'_, '_>) -> Specs {
    let number = |path: &str| xml::text(item, path)?.parse::<u64>().ok();
    Specs {
        cpus: number("vCpuInfo/defaultVCpus").and_then(some),
        memory_mib: number("memoryInfo/sizeInMiB").filter(|mib| *mib > 0),
        gpus: gpus(item),
        arch: arch(item),
    }
}

fn some(number: u64) -> Option<u32> {
    u32::try_from(number).ok().filter(|number| *number > 0)
}

/// A type without a GPU has no `gpuInfo`. One that has a part of a GPU, or GPUs that are not counted, is not
/// known, because nobody could tell which need it fits.
fn gpus(item: Node<'_, '_>) -> Option<Gpus> {
    let child = |name: &str| {
        let mut children = item.children();
        children.find(|child| child.tag_name().name() == name)
    };
    let Some(info) = child("gpuInfo") else {
        return Some(Gpus::NONE);
    };
    let mut all: Option<Gpus> = None;
    for gpu in xml::items(info, "gpus").ok()? {
        let part = xml::text(gpu, "gpuPartitionSize").and_then(|part| part.parse::<f64>().ok());
        if part.is_some_and(|part| part < 1.0) {
            return None;
        }
        let one = Gpus {
            count: xml::text(gpu, "count")?.parse().ok().and_then(some)?,
            model: xml::text(gpu, "name").map(str::to_owned),
            memory_mib: xml::text(gpu, "memoryInfo/sizeInMiB").and_then(|mib| mib.parse().ok()),
        };
        all = Some(match all {
            None => one,
            // What differs between them is not one value.
            Some(first) => Gpus {
                count: first.count.checked_add(one.count)?,
                model: first
                    .model
                    .filter(|model| one.model.as_ref() == Some(model)),
                memory_mib: first.memory_mib.filter(|mib| one.memory_mib == Some(*mib)),
            },
        });
    }
    all
}

/// The one that its servers get, because an image is chosen by it.
fn arch(item: Node<'_, '_>) -> Option<Arch> {
    let mut children = item.children();
    let info = children.find(|child| child.tag_name().name() == "processorInfo")?;
    let archs = xml::items(info, "supportedArchitectures").ok()?;
    archs.iter().find_map(|arch| match arch.text()?.trim() {
        "x86_64" => Some(Arch::X86),
        "arm64" => Some(Arch::Arm),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use roxmltree::Document;

    use super::*;

    fn of(fields: &str) -> Specs {
        let text = format!("<item>{fields}</item>");
        specs(Document::parse(&text).expect("XML").root_element())
    }

    #[test]
    fn what_aws_leaves_out_is_not_known() {
        assert_eq!(
            of(""),
            Specs {
                gpus: Some(Gpus::NONE),
                ..Specs::default()
            }
        );
        let specs = of("<vCpuInfo><defaultVCpus>0</defaultVCpus></vCpuInfo>\
                        <memoryInfo><sizeInMiB>much</sizeInMiB></memoryInfo>\
                        <processorInfo><supportedArchitectures><item>arm64_mac</item>\
                        </supportedArchitectures></processorInfo><gpuInfo/>");
        assert_eq!(specs, Specs::default());
    }

    #[test]
    fn gpus_are_counted_and_a_part_of_one_is_not() {
        let gpu = |count: &str, name: &str, more: &str| {
            format!(
                "<item><count>{count}</count><name>{name}</name><memoryInfo><sizeInMiB>24576</sizeInMiB>\
                 </memoryInfo>{more}</item>"
            )
        };
        let info = |gpus: &str| of(&format!("<gpuInfo><gpus>{gpus}</gpus></gpuInfo>")).gpus;
        let of_model = |count, model: Option<&str>| Gpus {
            count,
            model: model.map(str::to_owned),
            memory_mib: Some(24_576),
        };
        let one = gpu("4", "A10G", "");
        assert_eq!(info(&one), Some(of_model(4, Some("A10G"))));
        let two = format!("{one}{}", gpu("1", "L4", ""));
        assert_eq!(info(&two), Some(of_model(5, None)));
        let part = "<gpuPartitionSize>0.125</gpuPartitionSize>";
        assert_eq!(info(&gpu("1", "L4", part)), None);
        assert_eq!(info(&gpu("", "L4", "")), None);
        assert_eq!(info(""), None);
    }
}
