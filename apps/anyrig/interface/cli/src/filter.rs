//! The options that narrow a list of servers.

use std::collections::BTreeMap;

use anyrig_actions::{find::carries, given};
use anyrig_inventory::view::ServerView;
use anyrig_types::cause::Refusal;

#[derive(Debug, clap::Args)]
pub(crate) struct Filter {
    /// Only servers with this label. Give the option again for another one, and every one has to match
    #[arg(long = "label", value_name = "NAME=VALUE", value_parser = given::label)]
    labels: Vec<(String, String)>,
    /// Only servers of this project
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    project: Option<String>,
    /// Only servers that this account in config.toml pays for
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
}

/// The same, with every label once.
pub(crate) struct Checked<'a> {
    labels: BTreeMap<String, String>,
    project: Option<&'a str>,
    account: Option<&'a str>,
}

impl Filter {
    pub(crate) fn checked(&self) -> Result<Checked<'_>, Refusal> {
        Ok(Checked {
            labels: given::labels(&self.labels)?,
            project: self.project.as_deref(),
            account: self.account.as_deref(),
        })
    }
}

impl Checked<'_> {
    pub(crate) fn takes(&self, server: &ServerView) -> bool {
        let project = server.project.as_deref();
        carries(&server.labels, &self.labels)
            && self.project.is_none_or(|asked| project == Some(asked))
            && self
                .account
                .is_none_or(|asked| server.account_or_profile() == asked)
    }

    pub(crate) const fn account(&self) -> Option<&str> {
        self.account
    }

    /// Whether it takes every server there is.
    pub(crate) fn is_empty(&self) -> bool {
        self.labels.is_empty() && self.project.is_none() && self.account.is_none()
    }
}
