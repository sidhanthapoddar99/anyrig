//! Which sign-in a person means when they name a provider or an account.
//!
//! The login stays with the provider's own program. anyrig starts that program at the person's terminal and never
//! reads what it says or what is typed there.

use anyrig_base::home::Home;
use anyrig_config::{Account, Config};
use anyrig_provider_contract::{Provider, link::SignIn};
use anyrig_types::cause::{Cause, Refusal};

use crate::Providers;

/// The login of a config that has no account for the provider yet, as most tools call their usual one.
const USUAL: &str = "default";

/// One login at one provider, which a person can sign in to.
pub struct Login {
    /// What people call the provider.
    pub title: String,
    pub sign_in: SignIn,
    provider: Box<dyn Provider>,
}

impl Login {
    /// The login of this account in the config, or the only one of this provider.
    pub async fn named(
        providers: Providers,
        home: &Home,
        config: &Config,
        name: &str,
    ) -> Result<Self, Refusal> {
        let (title, provider) = open(providers, home, config, name)?;
        if let Some(sign_in) = provider.sign_in() {
            return Ok(Self {
                title,
                sign_in,
                provider,
            });
        }
        // What is missing before a sign-in can start is what the login itself lacks too.
        provider.account_id().await?;
        Err(Refusal::new(
            Cause::Unsupported,
            format!("{title} has a login already, and no sign-in that anyrig could start"),
            "See whether it works: anyrig status. To change it, use the provider's own tool",
        ))
    }

    /// Whether the provider takes the login now.
    pub async fn works(&self) -> Result<(), Refusal> {
        Ok(self.provider.account_id().await.map(drop)?)
    }
}

/// Opens the login that this name means, and says what people call its provider.
pub(crate) fn open(
    providers: Providers,
    home: &Home,
    config: &Config,
    name: &str,
) -> Result<(String, Box<dyn Provider>), Refusal> {
    let (provider, account) = whose(providers.names, config, name)?;
    let title = (providers.title)(provider).to_owned();
    let provider = match account {
        Some(account) => providers.of(account, home)?,
        None => (providers.open)(provider, USUAL, None, home.root())?,
    };
    Ok((title, provider))
}

/// The provider and the account that this name means, and no account when the config has none for that provider. An
/// account's name goes first, because it says more.
fn whose<'c>(
    names: &[&str],
    config: &'c Config,
    name: &'c str,
) -> Result<(&'c str, Option<&'c Account>), Refusal> {
    if let Some(account) = config.accounts.get(name) {
        return Ok((&account.provider, Some(account)));
    }
    if !names.contains(&name) {
        return Err(Refusal::new(
            Cause::Usage,
            format!("There is no provider and no account called {name:?}"),
            format!("Name one of these: {}", names.join(", ")),
        ));
    }
    let its = config
        .accounts
        .iter()
        .filter(|(_, account)| account.provider == name);
    let its: Vec<_> = its.collect();
    // No two accounts share a login, so two accounts are two logins.
    if its.len() > 1 {
        let accounts: Vec<_> = its.iter().map(|(account, _)| account.as_str()).collect();
        return Err(Refusal::new(
            Cause::Usage,
            format!("config.toml has several logins at {name}"),
            format!("Name the account: {}", accounts.join(", ")),
        ));
    }
    Ok((name, its.first().map(|(_, account)| *account)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Signing in to the wrong login would hand an account of somebody else to anyrig, so a doubt is a question.
    #[test]
    fn a_name_that_fits_several_logins_is_refused() {
        let account = |profile: &str| Account {
            provider: "cloud".to_owned(),
            profile: profile.to_owned(),
            region: None,
            day: None,
            month: None,
            units: None,
            client_file: None,
        };
        let names = ["cloud", "other"];
        let mut config = Config::default();
        let is = |config: &Config, name: &str| match whose(&names, config, name) {
            Ok(("cloud", account)) => Ok(account.map(|account| account.profile.clone())),
            Ok((other, _)) => panic!("{other} is another one"),
            Err(why) => Err(why.cause),
        };
        let login = |profile: &str| Ok(Some(profile.to_owned()));
        assert_eq!(is(&config, "cloud"), Ok(None));
        config.accounts.insert("mine".to_owned(), account("a"));
        assert_eq!(is(&config, "cloud"), login("a"));
        config.accounts.insert("work".to_owned(), account("b"));
        assert_eq!(is(&config, "cloud"), Err(Cause::Usage));
        assert_eq!(is(&config, "work"), login("b"));
        assert_eq!(is(&config, "nobody"), Err(Cause::Usage));
    }
}
