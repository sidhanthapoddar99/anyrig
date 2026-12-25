//! A sign that a provider may have blocked an account, for the person who looks at it and lifts it.

use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_provider_contract::{Provider, link::Blocked};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};

use crate::{Providers, login};

/// An account on which nothing is started, and why.
pub struct Standstill {
    /// What people call the provider.
    pub title: String,
    sign: Blocked,
    provider: Box<dyn Provider>,
}

impl Standstill {
    /// The sign on this account in the config, or on the only one of this provider.
    pub async fn named(
        providers: Providers,
        home: &Home,
        config: &Config,
        name: &str,
    ) -> Result<Self, Refusal> {
        let (title, provider) = login::open(providers, home, config, name)?;
        let sign = provider.blocked().await?;
        let sign = sign.ok_or_else(|| {
            Refusal::new(
                Cause::NotFound,
                format!("anyrig knows of no block of {name}, so there is nothing to lift"),
                "See what keeps it from a start: anyrig status",
            )
        })?;
        Ok(Self {
            title,
            sign,
            provider,
        })
    }

    /// What a person reads before they are asked: what the provider said first of all, and where to look.
    pub fn says(&self) -> String {
        let since = self.sign.since.map_or_else(String::new, |since| {
            format!(" since {}", since.strftime("%Y-%m-%d %H:%M UTC"))
        });
        let why = clean(&self.sign.why);
        format!(
            "{} said: {}\n\nIt may have blocked this account, so anyrig starts nothing there{since}. {}, before you go \
             on. Starts after a block can make it last.",
            self.title,
            why.trim(),
            self.sign.look.trim_end_matches('.')
        )
    }

    /// Takes away the sign that this one tells of, and no later one.
    pub async fn lift(&self) -> Result<(), Refusal> {
        Ok(self.provider.unblock(&self.sign).await?)
    }
}
