//! The container registries of the accounts, to see what old images take up.

use std::cmp::Reverse;

use anyrig_storage::by_repository;
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::Engine;

/// The registry of one account.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Registry {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub region: Option<String>,
    pub repositories: Vec<Repository>,
    /// Why it cannot be told what is there. Then `repositories` is empty and says nothing.
    pub problem: Option<Refusal>,
    /// When the provider was asked.
    #[schemars(with = "String")]
    pub as_of: Timestamp,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Repository {
    pub name: String,
    pub images: usize,
    /// Nothing when the provider does not say it for each image.
    pub bytes: Option<u64>,
    #[schemars(with = "Option<String>")]
    pub oldest: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub newest: Option<Timestamp>,
}

/// One container image.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Image {
    pub account: String,
    pub repository: String,
    pub digest: String,
    pub tags: Vec<String>,
    pub bytes: Option<u64>,
    #[schemars(with = "Option<String>")]
    pub pushed_at: Option<Timestamp>,
}

/// The accounts that are asked: the one with this name, or all of them.
fn accounts<'a>(engine: &'a Engine, only: Option<&'a str>) -> Result<Vec<&'a str>, Refusal> {
    let all = engine.config.accounts.keys().map(String::as_str);
    let its: Vec<_> = all
        .filter(|name| only.is_none_or(|only| only == *name))
        .collect();
    if its.is_empty() {
        let message = only.map_or_else(
            || "config.toml has no account".to_owned(),
            |name| format!("config.toml has no account called {}", clean(name)),
        );
        return Err(Refusal::new(
            Cause::NotFound,
            message,
            "See the accounts with: anyrig status",
        ));
    }
    Ok(its)
}

/// What lies in the registries. An account that does not answer says so, and hides nothing of the others.
pub async fn list(engine: &Engine, only: Option<&str>) -> Result<Vec<Registry>, Refusal> {
    let mut all = Vec::new();
    for name in accounts(engine, only)? {
        let account = &engine.config.accounts[name];
        let mut its = Registry {
            account: name.to_owned(),
            provider: account.provider.clone(),
            region: account.region.clone(),
            repositories: Vec::new(),
            problem: None,
            as_of: engine.now(),
        };
        match images(engine, name).await {
            Ok(images) => {
                its.repositories = by_repository(&images)
                    .into_iter()
                    .map(|one| Repository {
                        name: one.name,
                        images: one.images,
                        bytes: one.bytes,
                        oldest: one.oldest,
                        newest: one.newest,
                    })
                    .collect();
            }
            // Without a name every account is asked, and one that has no registry is no problem.
            Err(why) if only.is_none() && why.cause == Cause::Unsupported => continue,
            Err(why) => its.problem = Some(why),
        }
        all.push(its);
    }
    Ok(all)
}

async fn images(
    engine: &Engine,
    name: &str,
) -> Result<Vec<anyrig_provider_contract::ContainerImage>, Refusal> {
    let account = &engine.config.accounts[name];
    let region = account.region.as_deref().ok_or_else(|| {
        Refusal::new(
            Cause::Usage,
            format!("Account {name} has no region"),
            format!("Set accounts.{name}.region in config.toml"),
        )
    })?;
    let provider = engine.provider(&account.provider, &account.profile)?;
    engine.keeping(&*provider).container_images(region).await
}

/// The images of one repository, the newest first.
pub async fn show(
    engine: &Engine,
    repository: &str,
    only: Option<&str>,
) -> Result<Vec<Image>, Refusal> {
    let mut found = Vec::new();
    let mut problem = None;
    for name in accounts(engine, only)? {
        match images(engine, name).await {
            Ok(images) => {
                let its = images
                    .into_iter()
                    .filter(|one| one.repository == repository);
                found.extend(its.map(|one| Image {
                    account: name.to_owned(),
                    repository: one.repository,
                    digest: one.digest,
                    tags: one.tags,
                    bytes: one.bytes,
                    pushed_at: one.pushed_at,
                }));
            }
            Err(why) if why.cause == Cause::Unsupported => {}
            Err(why) => problem = Some(why),
        }
    }
    if found.is_empty() {
        // An account that did not answer may have it.
        return Err(problem.unwrap_or_else(|| {
            Refusal::new(
                Cause::NotFound,
                format!("No account has a repository called {}", clean(repository)),
                "See them with: anyrig registry ls",
            )
        }));
    }
    found.sort_by_key(|one| Reverse(one.pushed_at));
    Ok(found)
}
