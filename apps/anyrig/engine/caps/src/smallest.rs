//! The room for something that no record stands for yet, so that a choice between accounts sees the same room
//! that a start finds later.

use anyrig_types::cause::Refusal;

use crate::{Book, Room, taken::Taken};

impl Book<'_> {
    /// Every cap that covers a server of this account and this project.
    pub(crate) fn covering<'r>(
        rows: &'r [Taken],
        account: &str,
        project: Option<&str>,
    ) -> impl Iterator<Item = &'r Taken> {
        rows.iter().filter(move |row| {
            let is_its = row.account.as_deref().is_none_or(|its| its == account);
            is_its && (row.project.is_none() || row.project.as_deref() == project)
        })
    }

    /// The cap with the least left of all that cover a server of this account and this project. Nothing when no cap
    /// of the person's own covers it, because a start is refused then. It refuses when nobody can tell what is left,
    /// as a start does.
    pub fn smallest(&self, account: &str, project: Option<&str>) -> Result<Option<Room>, Refusal> {
        let rows = self.taken()?;
        let caps: Vec<_> = Self::covering(&rows, account, project)
            .filter_map(|row| Some((row, row.cap?)))
            .collect();
        // The one of a project does not count here, because somebody else may have written its file.
        if caps.iter().all(|(row, _)| row.project.is_some()) {
            return Ok(None);
        }
        let mut rooms = Vec::new();
        for (row, cap) in caps {
            row.sure(cap)?;
            rooms.extend(row.left().map(|left| Room {
                account: row.account.clone(),
                project: row.project.clone(),
                span: row.span,
                cap,
                left,
            }));
        }
        Ok(rooms.into_iter().min_by_key(|room| room.left))
    }
}
