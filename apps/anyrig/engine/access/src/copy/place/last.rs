//! The list of a push: what it has put into the folder on the server.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};

use anyrig_types::id::RecordId;

use super::super::{names::stays_inside, pick::Kind};

/// The first word of a list, and the version of its form.
const LIST: &str = "anyrig-copy 1";

/// What the last push put there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Last {
    /// The folder on this computer that it came from.
    pub(crate) from: Vec<u8>,
    pub(crate) entries: BTreeMap<PathBuf, Its>,
}

/// What a path in a list was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Its {
    Folder,
    File,
    Link,
}

impl Its {
    const fn letter(self) -> u8 {
        match self {
            Self::Folder => b'd',
            Self::File => b'f',
            Self::Link => b'l',
        }
    }

    pub(super) fn of(kind: &Kind) -> Self {
        match kind {
            Kind::Folder => Self::Folder,
            Kind::File { .. } => Self::File,
            Kind::Link { .. } => Self::Link,
        }
    }
}

impl Last {
    /// The list as a file.
    pub(super) fn text(&self, id: &RecordId) -> Vec<u8> {
        let mut text = format!("{LIST} {id}\n").into_bytes();
        text.extend(&self.from);
        text.push(0);
        for (path, its) in &self.entries {
            text.push(its.letter());
            text.extend(path.as_os_str().as_bytes());
            text.push(0);
        }
        text
    }

    /// Nothing when it is damaged. A path that leads out of the folder counts as that, because files are
    /// removed by this list.
    pub(super) fn read(text: &[u8]) -> Option<Self> {
        let end = text.iter().position(|byte| *byte == b'\n')?;
        let (first, rest) = text.split_at(end + 1);
        let id = first.strip_prefix(LIST.as_bytes())?;
        if !id.starts_with(b" ") || rest.last() != Some(&0) {
            return None;
        }
        let mut parts = rest[..rest.len() - 1].split(|byte| *byte == 0);
        let from = parts.next()?.to_vec();
        let entry = |part: &[u8]| {
            let (letter, path) = part.split_first()?;
            let its = [Its::Folder, Its::File, Its::Link];
            let its = its.into_iter().find(|its| its.letter() == *letter)?;
            let path = PathBuf::from(OsString::from_vec(path.to_vec()));
            stays_inside(&path).then_some((path, its))
        };
        let entries = parts.map(entry).collect::<Option<_>>()?;
        Some(Self { from, entries })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files are removed by a list, and the server's user may write what they like into it.
    #[test]
    fn a_list_that_is_damaged_or_leads_out_is_no_list() {
        let id: RecordId = "rec_01kd8v4d0hj8m1x3c5v7a9p2qr".parse().expect("an ID");
        let good = Last {
            from: b"/home/me/it's\nmine".to_vec(),
            entries: [("a", Its::Folder), ("a/b\n", Its::File), ("c", Its::Link)]
                .map(|(path, its)| (path.into(), its))
                .into(),
        };
        let text = good.text(&id);
        assert_eq!(Last::read(&text), Some(good));
        for cut in 1..text.len() {
            let read = Last::read(&text[..cut]);
            // Cut behind an entry it is a shorter list, which removes less.
            assert!(read.is_none() || text[cut - 1] == 0, "cut after {cut}");
        }
        for entry in [
            &b"f../out"[..],
            b"f/etc/passwd",
            b"fa/../../out",
            b"d..",
            b"f",
            b"",
            b"xa",
        ] {
            let text = [b"anyrig-copy 1 id\n/from\0", entry, b"\0"].concat();
            assert_eq!(
                Last::read(&text),
                None,
                "{}",
                String::from_utf8_lossy(entry)
            );
        }
        for version in [&b"2"[..], b"10"] {
            let text = [b"anyrig-copy ", version, b" id\n/from\0fa\0"].concat();
            assert_eq!(Last::read(&text), None);
        }
    }
}
