//! What anyrig writes into the name of a deployment. Akash has no tags, so the name carries them. A name can be
//! searched for, and it can be changed without touching the container.
//!
//! It is only a hint, because everybody on the account can write one.

use anyrig_types::id::RecordId;
use jiff::Timestamp;

const FIRST: &str = "anyrig";
const PENDING: &str = "pending";
const PROVED: &str = "proved";
/// A name has at most 256 letters, and the rest of it takes about 80.
const LONGEST_PROJECT: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) tag: RecordId,
    pub(crate) is_pending: bool,
    /// The end that the start planned, to the second.
    pub(crate) end: Timestamp,
    pub(crate) project: Option<String>,
}

impl Name {
    pub(crate) fn new(tag: &RecordId, end: Timestamp, project: Option<&str>) -> Self {
        let is_plain = |project: &&str| {
            !project.is_empty()
                && project
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        };
        Self {
            tag: tag.clone(),
            is_pending: true,
            end: Timestamp::from_second(end.as_second()).unwrap_or(end),
            project: project
                .filter(is_plain)
                .map(|project| project.chars().take(LONGEST_PROJECT).collect()),
        }
    }

    pub(crate) fn text(&self) -> String {
        let state = if self.is_pending { PENDING } else { PROVED };
        let project = self.project.as_deref().unwrap_or_default();
        format!("{FIRST}/{}/{state}/{}/{project}", self.tag, self.end)
    }

    /// `None` for a name that anyrig would not write exactly so.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('/').collect();
        let [FIRST, tag, state, end, project] = parts.as_slice() else {
            return None;
        };
        let name = Self {
            is_pending: *state == PENDING,
            ..Self::new(&tag.parse().ok()?, end.parse().ok()?, Some(project))
        };
        (name.text() == text).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_read_back_only_as_it_was_written() {
        let tag: RecordId = "rec_00000000000000000000000000".parse().expect("an ID");
        let end = "2026-01-01T04:00:00.9Z".parse().expect("a time");
        let name = Name::new(&tag, end, Some("web-app"));
        let text = "anyrig/rec_00000000000000000000000000/pending/2026-01-01T04:00:00Z/web-app";
        assert_eq!(name.text(), text);
        assert_eq!(Name::read(text), Some(name));
        assert_eq!(Name::new(&tag, end, Some("a/b")).project, None);
        let bare = Name::new(&tag, end, None);
        assert_eq!(Name::read(&bare.text()), Some(bare));
        for wrong in [
            "",
            "rec_00000000000000000000000000",
            &text.replace("pending", "other"),
            &format!("{text}/more"),
            &format!("x{text}"),
            &text.replace("04:00:00Z", "04:00Z"),
        ] {
            assert_eq!(Name::read(wrong), None, "{wrong:?}");
        }
    }
}
