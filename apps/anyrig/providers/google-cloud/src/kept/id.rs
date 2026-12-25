//! The ID of an image or a snapshot.

use anyrig_provider_contract::{Failure, FailureKind, KeptKind};

use crate::call::words::{is_name, is_number, is_project};

/// `<project>/image/<name>/<number>`, or `snapshot`.
#[derive(Clone, Copy)]
pub(crate) struct KeptId<'a> {
    pub(crate) kind: KeptKind,
    pub(crate) project: &'a str,
    pub(crate) name: &'a str,
    pub(crate) number: &'a str,
}

impl<'a> KeptId<'a> {
    pub(crate) fn read(text: &'a str) -> Result<Self, Failure> {
        let parts: Vec<&str> = text.split('/').collect();
        let id = match parts.as_slice() {
            [project, kind, name, number] => {
                let kind = match *kind {
                    "image" => Some(KeptKind::Image),
                    "snapshot" => Some(KeptKind::Snapshot),
                    _ => None,
                };
                kind.map(|kind| Self {
                    kind,
                    project,
                    name,
                    number,
                })
            }
            _ => None,
        };
        let id = id.filter(|id| is_project(id.project) && is_name(id.name) && is_number(id.number));
        id.ok_or_else(|| {
            let why = format!("{text:?} is no image and no snapshot of Google Cloud");
            Failure::new(FailureKind::Unsupported, why)
        })
    }

    pub(crate) fn path(&self) -> String {
        format!(
            "projects/{}/global/{}/{}",
            self.project,
            list_of(self.kind),
            self.name
        )
    }

    pub(crate) const fn source_field(&self) -> &'static str {
        match self.kind {
            KeptKind::Image => "sourceImage",
            KeptKind::Snapshot => "sourceSnapshot",
        }
    }
}

pub(crate) const fn list_of(kind: KeptKind) -> &'static str {
    match kind {
        KeptKind::Image => "images",
        KeptKind::Snapshot => "snapshots",
    }
}

pub(crate) const fn word_of(kind: KeptKind) -> &'static str {
    match kind {
        KeptKind::Image => "image",
        KeptKind::Snapshot => "snapshot",
    }
}
