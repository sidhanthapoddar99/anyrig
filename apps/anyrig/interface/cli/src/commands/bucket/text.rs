//! What the answers about a bucket say in the terminal.

use anyrig_actions::kept::{
    copy::Copied,
    remove::{Cleaned, Contents, files_text},
};
use anyrig_types::words::{bytes, clean, cost};
use jiff::Timestamp;

use crate::{
    output::Answer,
    table::{facts, table},
};

impl Answer for Contents {
    fn text(&self) -> String {
        let at_least = if self.at_least { "at least " } else { "" };
        let mut lines = vec![
            ("Bucket", format!("{}, {}", self.name, self.id)),
            ("Files", format!("{at_least}{}", files_text(self.files))),
            ("Size", format!("{at_least}{}", bytes(self.bytes))),
            ("In a month", format!("{at_least}{}", cost(self.per_month))),
        ];
        let day =
            |at: Option<Timestamp>| at.map_or_else(|| "not known".to_owned(), |at| at.to_string());
        if self.files > 0 {
            lines.push(("Oldest", day(self.oldest)));
            lines.push(("Newest", day(self.newest)));
        }
        let mut text = facts(&lines);
        if !self.folders.is_empty() {
            let columns = [("Folder", false), ("Files", true), ("Size", true)];
            let rows: Vec<_> = self
                .folders
                .iter()
                .map(|one| {
                    let name = if one.name.is_empty() {
                        "(no folder)"
                    } else {
                        &one.name
                    };
                    [name.to_owned(), one.files.to_string(), bytes(one.bytes)]
                })
                .collect();
            text.push('\n');
            text.push_str(&table(columns, &rows));
        }
        text
    }
}

impl Answer for Copied {
    fn text(&self) -> String {
        format!("{}\n", self.says())
    }
}

impl Answer for Cleaned {
    fn text(&self) -> String {
        let all = format!("{} with {}", files_text(self.files), bytes(self.bytes));
        let name = clean(&self.name);
        if self.files == 0 && self.planned {
            return format!("Bucket {name} has no file that is that old.\n");
        }
        if self.planned {
            format!(
                "{all}, {} a month, would go from bucket {name}.\n",
                cost(self.per_month)
            )
        } else {
            format!(
                "{all} went from bucket {name}. That saves {} a month.\n",
                cost(self.per_month)
            )
        }
    }
}
