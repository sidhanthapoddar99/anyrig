use anyrig_types::{answer::Version, cause::Refusal};

use crate::{
    VERSION,
    output::{Answer, Output},
};

impl Answer for Version {
    /// The installer and the update compare this line whole.
    fn text(&self) -> String {
        format!("{} {}", self.name, self.version)
    }
}

pub(crate) fn run(output: Output) -> Result<(), Refusal> {
    output.answer(&Version::of(VERSION))
}
