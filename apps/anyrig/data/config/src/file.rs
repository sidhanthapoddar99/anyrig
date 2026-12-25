//! The text of the file, and how a fault in it is said.

use std::path::Path;

use anyrig_base::files;
use anyrig_types::cause::{Cause, Refusal};

/// The file's text, and nothing when there is no file.
pub(crate) fn text_of(path: &Path) -> Result<Option<String>, Refusal> {
    let Some(bytes) = files::read_private(path)? else {
        return Ok(None);
    };
    String::from_utf8(bytes).map(Some).map_err(|_| {
        error(
            path,
            None,
            "it is not text in UTF-8",
            "Save it again as UTF-8",
        )
    })
}

pub(crate) fn error(path: &Path, line: Option<usize>, what: &str, fix: &str) -> Refusal {
    let place = line.map_or_else(String::new, |line| format!(":{line}"));
    Refusal::new(
        Cause::Config,
        format!("{}{place}: {what}", path.display()),
        fix,
    )
}
