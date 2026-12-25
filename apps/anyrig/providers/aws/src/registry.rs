//! The account's container registry: a login that ends by itself, and what images it holds. anyrig makes and deletes
//! nothing there.

use anyrig_provider_contract::{ContainerImage, Failure, FailureKind, Registry, RegistryLogin};
use async_trait::async_trait;
use base64::{Engine, prelude::BASE64_STANDARD};
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::{
    Aws,
    call::Caller,
    refused::{Refused, unreadable},
};

const TARGET: &str = "AmazonEC2ContainerRegistry_V20150921";
const PAGES: usize = 500;
/// The user that every login of this registry has.
const USER: &str = "AWS";

#[async_trait]
impl Registry for Aws {
    async fn registry_login(&self, region: &str) -> Result<RegistryLogin, Failure> {
        let caller = &self.caller;
        let target = format!("{TARGET}.GetAuthorizationToken");
        let none = json!({});
        let asked = caller.json((region, "ecr"), &target, &none);
        let (account, answer) = tokio::try_join!(caller.account(), asked)?;
        let login = login(&answer).map_err(|why| unreadable("ecr:GetAuthorizationToken", why))?;
        let own = format!("{account}.dkr.ecr.{region}.amazonaws.com");
        // The password goes to this host, so it has to be the one of this account.
        if login.registry != own {
            let why = format!(
                "AWS gave a login for {:?}, and this account has {own}",
                login.registry
            );
            return Err(Failure::new(FailureKind::NoAnswer, why));
        }
        if login.until.is_some_and(|until| until <= caller.clock.now()) {
            let why = "AWS gave a login for its registry that has already run out";
            return Err(Failure::new(FailureKind::LoginExpired, why)
                .with_fix("Check this computer's clock, then try again"));
        }
        Ok(login)
    }

    async fn container_images(&self, region: &str) -> Result<Vec<ContainerImage>, Failure> {
        let caller = &self.caller;
        let all = json!({});
        let repositories = caller.pages(region, "DescribeRepositories", &all, "repositories");
        let mut images = Vec::new();
        for repository in repositories.await? {
            let name = repository.get("repositoryName").and_then(Value::as_str);
            let name = name.ok_or_else(|| {
                unreadable("ecr:DescribeRepositories", "a repository in it has no name")
            })?;
            let asked = json!({ "repositoryName": name });
            let details = caller.pages(region, "DescribeImages", &asked, "imageDetails");
            for one in details.await? {
                let image = image(name, &one).ok_or_else(|| {
                    unreadable("ecr:DescribeImages", "an image in it has no digest")
                })?;
                images.push(image);
            }
        }
        Ok(images)
    }
}

/// The message never holds a part of the token.
fn login(answer: &Value) -> Result<RegistryLogin, &'static str> {
    let data = answer.pointer("/authorizationData/0");
    let data = data.ok_or("it has no login")?;
    let word = |name: &str| data.get(name).and_then(Value::as_str);
    let token = word("authorizationToken").ok_or("it has no token")?;
    let token = BASE64_STANDARD.decode(token).ok();
    let token = token.and_then(|token| String::from_utf8(token).ok());
    let token = token.ok_or("its token has another form")?;
    let (user, password) = token.split_once(':').ok_or("its token has no password")?;
    if user != USER || password.is_empty() {
        return Err("its token is for another user");
    }
    let host = word("proxyEndpoint").and_then(|place| place.strip_prefix("https://"));
    let until = data.get("expiresAt").and_then(time);
    Ok(RegistryLogin {
        registry: host.ok_or("it names no registry")?.to_owned(),
        user: user.to_owned(),
        password: password.to_owned(),
        until: Some(until.ok_or("it does not say when it ends")?),
    })
}

fn image(repository: &str, one: &Value) -> Option<ContainerImage> {
    let tags = one.get("imageTags").and_then(Value::as_array);
    let tags = tags.into_iter().flatten().filter_map(Value::as_str);
    Some(ContainerImage {
        repository: repository.to_owned(),
        digest: one.get("imageDigest")?.as_str()?.to_owned(),
        tags: tags.map(str::to_owned).collect(),
        bytes: one.get("imageSizeInBytes").and_then(Value::as_u64),
        pushed_at: one.get("imagePushedAt").and_then(time),
    })
}

/// A time as the services with JSON write it, in seconds since 1970 with a part.
pub(crate) fn time(value: &Value) -> Option<Timestamp> {
    if let Some(text) = value.as_str() {
        return text.parse().ok();
    }
    if let Some(seconds) = value.as_i64() {
        return Timestamp::from_second(seconds).ok();
    }
    let millis = value.as_f64()? * 1000.0;
    // Beyond this a number has no whole thousandths any more, and no time of this century is near it.
    let is_time = millis.is_finite() && millis.abs() < 1e15;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "it was checked just before"
    )]
    is_time.then(|| Timestamp::from_millisecond(millis as i64).ok())?
}

impl Caller {
    /// Everything on all pages of a list of the registry.
    async fn pages(
        &self,
        region: &str,
        action: &str,
        asked: &Value,
        list: &str,
    ) -> Result<Vec<Value>, Refused> {
        let right = format!("ecr:{action}");
        let target = format!("{TARGET}.{action}");
        let mut asked = asked.clone();
        asked["maxResults"] = json!(1000);
        let mut all = Vec::new();
        for _ in 0..PAGES {
            let answer = self.json((region, "ecr"), &target, &asked).await?;
            let page = answer.get(list).and_then(Value::as_array);
            let page = page.ok_or_else(|| unreadable(&right, &format!("it has no {list}")))?;
            all.extend(page.iter().cloned());
            let next = answer.get("nextToken").filter(|next| !next.is_null());
            let Some(next) = next else { return Ok(all) };
            if asked.get("nextToken") == Some(next) {
                return Err(unreadable(&right, "the same page comes again"));
            }
            asked["nextToken"] = next.clone();
        }
        Err(unreadable(&right, "it never ends"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_split_and_its_password_is_never_shown() {
        let answer = |token: &str| {
            json!({ "authorizationData": [{
                "authorizationToken": BASE64_STANDARD.encode(token),
                "expiresAt": 1_798_000_000.5,
                "proxyEndpoint": "https://1.dkr.ecr.eu-west-1.amazonaws.com",
            }]})
        };
        let good = login(&answer("AWS:pass:word")).expect("a login");
        assert_eq!(
            (good.user.as_str(), good.password.as_str()),
            ("AWS", "pass:word")
        );
        assert_eq!(good.registry, "1.dkr.ecr.eu-west-1.amazonaws.com");
        assert!(!format!("{good:?}").contains("pass"));
        for broken in ["AWS", "AWS:", "me:pass"] {
            let why = login(&answer(broken)).expect_err("no login");
            assert!(!why.contains("pass:"), "{why}");
        }
    }
}
