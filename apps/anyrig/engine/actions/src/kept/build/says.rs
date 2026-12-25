//! What the plan of an image and its result say to a person.

use anyrig_types::words::cost;

use super::{BuildPlan, BuiltImage};
use crate::{
    CapLeft,
    room::{Line, caps},
};

impl BuildPlan {
    pub fn facts(&self) -> Vec<Line> {
        let servers = if self.tries {
            "One server builds, and a second one tries the image. Both are ended again"
        } else {
            "One server builds and is ended again. Nobody tries the image"
        };
        let mut lines = vec![
            ("Image", self.name.clone()),
            (
                "Where",
                format!(
                    "{}, {}, account {}",
                    self.provider, self.region, self.account
                ),
            ),
            ("Type", self.server_type.clone()),
            ("It does", servers.to_owned()),
            ("They cost at most", cost(self.servers_cost_at_most)),
            (
                "The image costs",
                format!("{} for each GiB of the disk and month", self.per_gib_month),
            ),
            (
                "Beware",
                "Whatever setup.sh leaves on the disk is in the image, also a password".to_owned(),
            ),
        ];
        lines.extend(caps(&self.caps, CapLeft::text));
        lines
    }
}

impl BuiltImage {
    pub fn says(&self) -> String {
        let tried = if self.is_tried {
            "A server from it has worked."
        } else {
            "No server from it was tried."
        };
        format!("{} {tried}", self.image.says())
    }
}
