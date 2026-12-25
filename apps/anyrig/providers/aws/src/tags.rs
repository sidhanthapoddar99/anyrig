//! The tags of a server and its disk. AWS shows them to everybody on the account, and everybody can write
//! them, so nothing is ever decided by one alone.

use anyrig_provider_contract::{Label, Seen, Thing};
use anyrig_types::id::RecordId;
use jiff::Timestamp;
use roxmltree::Node;

use crate::{
    server::SERVER,
    xml::{self, Unreadable},
};

/// The project that a start named, in the letters that AWS takes everywhere.
pub(crate) const PROJECT: &str = "anyrig-project";
/// The end that a start planned. An extension does not change it, because the login may only change the mark
/// of a start.
pub(crate) const END: &str = "anyrig-planned-end";
/// The record of what is kept without a server: an image, a snapshot or a bucket. Its name is another one than that
/// of a server's record, so that a policy can tell the two apart.
pub(crate) const KEPT: &str = "anyrig-kept";
/// The day on which a person wants to be asked whether to delete it. Nothing deletes by it.
pub(crate) const UNTIL: &str = "anyrig-delete-after";
/// The longest value of a tag.
const LONGEST: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tags(Vec<(String, String)>);

impl Tags {
    /// Those of a server or a disk. One without a tag has no list of them.
    pub(crate) fn read(item: Node<'_, '_>) -> Result<Self, Unreadable> {
        let mut tags = Vec::new();
        for tag in xml::items(item, "tagSet").unwrap_or_default() {
            let value = xml::text(tag, "value").unwrap_or_default();
            tags.push((xml::needed(tag, "key")?.to_owned(), value.to_owned()));
        }
        Ok(Self(tags))
    }

    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        let tag = self.0.iter().find(|(key, _)| key == name);
        tag.map(|(_, value)| value.as_str())
    }

    pub(crate) fn record(&self) -> Option<RecordId> {
        self.get(SERVER)?.parse().ok()
    }

    /// The record of an image or a snapshot.
    pub(crate) fn kept(&self) -> Option<RecordId> {
        self.get(KEPT)?.parse().ok()
    }

    /// What the tags say of a thing with this ID.
    pub(crate) fn seen(&self, thing: Thing, id: String, state: String) -> Seen {
        let word = |name: &str| {
            let word = self.get(name).filter(|word| !word.is_empty());
            word.map(str::to_owned)
        };
        Seen {
            thing,
            id,
            tag: self.record(),
            pending: false,
            name: word("Name"),
            project: word(PROJECT),
            server_type: None,
            state,
            started_at: None,
            planned_end: self.get(END).and_then(|end| end.parse().ok()),
            bytes: None,
            price_per_hour: None,
        }
    }
}

/// The tags of what is kept without a server.
pub(crate) fn of_kept(label: &Label) -> Vec<(&'static str, String)> {
    let mut tags = vec![
        (KEPT, label.tag.as_str().to_owned()),
        ("Name", value(&label.name)),
    ];
    let project = label.project.as_deref().map(value);
    let project = project.filter(|project| !project.is_empty());
    tags.extend(project.map(|project| (PROJECT, project)));
    tags.extend(label.until.map(|until| (UNTIL, time(until))));
    tags
}

/// The text as a tag may hold it. EC2 takes every letter, but the bill and other services take only these, so
/// any other one becomes `_`. What begins with `aws:` belongs to AWS.
pub(crate) fn value(text: &str) -> String {
    let may_stand = |c: char| c.is_ascii_alphanumeric() || " +-=._:/@".contains(c);
    let letter = |c| if may_stand(c) { c } else { '_' };
    let text = text.trim();
    let is_reserved = text
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("aws:"));
    let front = is_reserved.then_some('_').into_iter();
    front
        .chain(text.chars().map(letter))
        .take(LONGEST)
        .collect()
}

pub(crate) fn time(at: Timestamp) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_has_only_the_letters_that_aws_takes_and_no_more_than_fit() {
        for (text, tag) in [
            ("loom bench/2 + a=b._-:@", "loom bench/2 + a=b._-:@"),
            ("größe <x> & 'y'", "gr__e _x_ _ _y_"),
            ("a\tb", "a_b"),
            ("aws:mine", "_aws:mine"),
            ("AWS:mine", "_AWS:mine"),
            (" aws:mine", "_aws:mine"),
        ] {
            assert_eq!(value(text), tag);
        }
        assert_eq!(value(&"é".repeat(300)), "_".repeat(256));
        let at = "2026-12-25T16:30:09.123Z".parse().expect("a time");
        assert_eq!(time(at), "2026-12-25T16:30:09Z");
        assert_eq!(value(&time(at)), time(at));
    }
}
