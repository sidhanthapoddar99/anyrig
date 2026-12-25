//! The one label of a rental. Vast.ai has no tags, so the label holds all that anyrig writes there:
//! `anyrig/<record>/<pending or proved>/<latest end in seconds>/<project>`.
//!
//! It finds a rental again when the answer to its start was lost, and a person who reads the list on the web
//! understands it. It is never a proof, because everybody on the account can write one.

use anyrig_types::{id::RecordId, words::clean};
use jiff::Timestamp;

const FIRST: &str = "anyrig";
const PENDING: &str = "pending";
const PROVED: &str = "proved";
/// Vast.ai takes 1024 letters for the whole label.
const LONGEST_PROJECT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Label {
    pub(crate) tag: RecordId,
    pub(crate) pending: bool,
    /// The latest end that it was given. It is written before the end inside is moved, so it is never too early,
    /// and what the rental may still cost is counted by it.
    pub(crate) end: Timestamp,
    pub(crate) project: Option<String>,
}

impl Label {
    /// The same label with this end, unless it has a later one.
    pub(crate) fn until(self, end: Timestamp) -> Self {
        Self {
            end: self.end.max(whole_second(end)),
            ..self
        }
    }

    pub(crate) fn new(tag: &RecordId, end: Timestamp, project: Option<&str>) -> Self {
        // Without spaces at its ends, because the text has to come back exactly as it was sent.
        let project = project.map(|name| {
            let name: String = clean(name.trim()).chars().take(LONGEST_PROJECT).collect();
            name.trim_end().to_owned()
        });
        Self {
            tag: tag.clone(),
            pending: true,
            end: whole_second(end),
            project: project.filter(|name: &String| !name.is_empty()),
        }
    }

    /// Nothing when any part of it is something else. Then it is somebody else's.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let parts: Vec<_> = text.splitn(5, '/').collect();
        let [FIRST, tag, state, end, project] = parts.as_slice() else {
            return None;
        };
        if end.is_empty() || !end.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        Some(Self {
            tag: tag.parse().ok()?,
            pending: match *state {
                PENDING => true,
                PROVED => false,
                _ => return None,
            },
            end: Timestamp::from_second(end.parse().ok()?).ok()?,
            project: (!project.is_empty()).then(|| (*project).to_owned()),
        })
    }

    pub(crate) fn text(&self) -> String {
        format!(
            "{FIRST}/{}/{}/{}/{}",
            self.tag,
            if self.pending { PENDING } else { PROVED },
            self.end.as_second(),
            self.project.as_deref().unwrap_or_default()
        )
    }
}

/// As it stands in the text.
fn whole_second(end: Timestamp) -> Timestamp {
    Timestamp::from_second(end.as_second()).unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_comes_back_as_it_was_written() {
        let tag = RecordId::from_parts(1_767_225_600_000, [7; 10]);
        let end = Timestamp::from_second(1_767_240_000).expect("a time");
        let long = "é".repeat(500);
        for project in [None, Some("web"), Some("a/b/c"), Some(&*long)] {
            let label = Label::new(&tag, end, project);
            let text = label.text();
            assert!(text.len() < 1024, "{}", text.len());
            assert_eq!(Label::read(&text), Some(label), "{project:?}");
        }
    }

    #[test]
    fn any_other_text_is_somebody_elses() {
        let id = "rec_00000000000000000000000000";
        for other in [
            String::new(),
            "my box".to_owned(),
            format!("anyrig/{id}/pending/1767240000"),
            format!("Anyrig/{id}/pending/1767240000/"),
            "anyrig/rec_0/pending/1767240000/".to_owned(),
            format!("anyrig/{id}/ready/1767240000/"),
            format!("anyrig/{id}/pending//"),
            format!("anyrig/{id}/pending/-5/"),
            format!("anyrig/{id}/pending/soon/"),
            format!("anyrig/{id}/pending/99999999999999999999/"),
        ] {
            assert_eq!(Label::read(&other), None, "{other}");
        }
    }
}
