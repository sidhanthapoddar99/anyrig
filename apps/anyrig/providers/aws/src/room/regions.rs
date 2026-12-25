//! The regions, and whether this account can use each one right now. anyrig never switches one on.

use anyrig_provider_contract::Region;
use roxmltree::Node;

use super::places::PLACES;
use crate::{
    call::{Caller, known, param},
    refused::Refused,
    xml,
};

/// Every account can ask there.
const FIRST: &str = "us-east-1";

impl Caller {
    pub(crate) async fn regions(&self) -> Result<Vec<Region>, Refused> {
        let params = vec![param("AllRegions", "true")];
        let read = |root: Node<'_, '_>| {
            let mut all = Vec::new();
            for item in xml::items(root, "regionInfo")? {
                let name = xml::needed(item, "regionName")?;
                all.push((name.to_owned(), is_on(xml::text(item, "optInStatus"))));
            }
            Ok(all)
        };
        let found = self.all(FIRST, "DescribeRegions", params, read).await?;
        let usable = found.into_iter().filter(|(name, _)| known(name).is_ok());
        Ok(usable.map(|(name, is_on)| region(name, is_on)).collect())
    }
}

/// Another word than these is one that AWS did not document, and nobody can tell what it means.
fn is_on(word: Option<&str>) -> Option<bool> {
    match word? {
        "opt-in-not-required" | "opted-in" => Some(true),
        "not-opted-in" => Some(false),
        _ => None,
    }
}

fn region(name: String, is_on: Option<bool>) -> Region {
    let place = PLACES.iter().find(|place| place.0 == name);
    Region {
        place: place.map(|place| place.1.to_owned()),
        country: place.map(|place| place.2.to_owned()),
        at: place.map(|place| place.3),
        is_on,
        name,
    }
}
