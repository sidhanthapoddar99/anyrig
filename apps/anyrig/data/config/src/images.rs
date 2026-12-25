//! `[images.<name>]`: the images that the person builds, each from a recipe of their own.

use std::path::PathBuf;

use anyrig_types::cause::Refusal;
use serde::{Deserialize, Serialize};

use crate::Config;

/// Older than this, and a list of images says so.
const REFRESH_DAYS: u32 = 30;

/// One image of the person's own list. The provider's ID never stands here, because an image from somebody else
/// is never used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnImage {
    /// The name of an account in this file. Without one it is the default account.
    pub account: Option<String>,
    /// Without one it is the account's own region.
    pub region: Option<String>,
    /// The folder on this computer with `setup.sh` and what that needs.
    pub recipe: PathBuf,
    /// The type of the server that builds it.
    #[serde(rename = "type")]
    pub server_type: String,
    /// A command that ends with 0 when everything is in place.
    pub check: Option<String>,
    /// How many days it is kept when nobody says.
    pub keep_days: Option<u32>,
    /// How old it may get before a list says so.
    #[serde(default = "refresh_days")]
    pub refresh_days: u32,
}

const fn refresh_days() -> u32 {
    REFRESH_DAYS
}

/// What the file's shape alone cannot say. `wrong` makes the refusal for a key.
pub(crate) fn check(
    config: &Config,
    wrong: impl Fn(&str, String, String) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    for (name, image) in &config.images {
        let key = |part: &str| format!("images.{name}.{part}");
        if let Some(account) = &image.account
            && !config.accounts.contains_key(account)
        {
            return wrong(
                &key("account"),
                format!("names an account that is not in this file: {account}"),
                format!("Add a table [accounts.{account}], or name another"),
            );
        }
        // A path from the folder that anyrig was started in would be another recipe in each folder.
        if !image.recipe.is_absolute() {
            return wrong(
                &key("recipe"),
                format!("is no full path: {}", image.recipe.display()),
                "Write the whole path of the folder, from / on".to_owned(),
            );
        }
        if image
            .keep_days
            .is_some_and(|days| days == 0 || days > config.caps.keep_days)
        {
            return wrong(
                &key("keep_days"),
                "is no number of days that something may be kept".to_owned(),
                format!(
                    "Use 1 to {}, or raise caps.keep_days",
                    config.caps.keep_days
                ),
            );
        }
    }
    Ok(())
}
