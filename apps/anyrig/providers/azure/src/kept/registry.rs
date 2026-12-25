//! The container registry that a person has at Azure already. anyrig makes none, because even the smallest one
//! bills every day.

use anyrig_provider_contract::{ContainerImage, Failure, FailureKind, Registry, RegistryLogin};
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    Azure,
    call::{Caller, Sent},
    group::{region, tags_of},
    login::Audience,
    refused::{Refused, unreadable},
    value::{at, encode, needed, text, time},
};

/// The tag by which a person says which of several registries anyrig uses.
const MARK: &str = "anyrig-registry";
/// The user that goes with every token of a registry.
const USER: &str = "00000000-0000-0000-0000-000000000000";
const PAGES: usize = 200;

/// The host of a registry, and only that: the token of the login is sent there.
fn host(value: &Value) -> Result<String, Refused> {
    let what = "show the registry";
    let host = needed(value, "properties/loginServer", what)?.to_ascii_lowercase();
    let is_name = |name: &str| {
        !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    match host.strip_suffix(".azurecr.io") {
        Some(name) if is_name(name) => Ok(host),
        _ => Err(unreadable(
            what,
            "its host is not one of Azure's registries",
        )),
    }
}

/// When a token ends, as it says itself. Nobody has to trust that: a registry refuses it after that time.
fn ends(token: &str) -> Option<Timestamp> {
    let body = token.split('.').nth(1)?;
    let body = URL_SAFE_NO_PAD.decode(body.trim_end_matches('=')).ok()?;
    let body: Value = serde_json::from_slice(&body).ok()?;
    Timestamp::from_second(body.get("exp")?.as_i64()?).ok()
}

/// The path of the next page, out of a header such as `</acr/v1/_catalog?last=a&n=100>; rel="next"`.
fn next(header: Option<&str>) -> Option<String> {
    let (address, rest) = header?.trim().strip_prefix('<')?.split_once('>')?;
    let is_path = address.starts_with('/')
        && !address.starts_with("//")
        && address.bytes().all(|byte| byte.is_ascii_graphic());
    (rest.contains("next") && is_path).then(|| address.to_owned())
}

/// The name of a repository goes into a path and into the scope of a token.
fn is_repository(name: &str) -> bool {
    let is_one =
        |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-/".contains(&byte);
    !name.is_empty()
        && name.bytes().all(is_one)
        && !name.split('/').any(|part| part.is_empty() || part == "..")
}

impl Caller {
    async fn registry(&self, place: &str) -> Result<String, Failure> {
        let place = region(place)?;
        let path = format!(
            "{}/providers/Microsoft.ContainerRegistry/registries?api-version=2023-07-01",
            self.subscription()
        );
        let mut here = self.all(&path, "list the registries").await?;
        here.retain(|one| text(one, "location") == Some(place));
        if here.len() > 1 {
            here.retain(|one| tags_of(one).contains_key(MARK));
        }
        match here.as_slice() {
            [one] => Ok(host(one)?),
            [] => Err(Failure::new(
                FailureKind::NotSetUp,
                format!("Nobody can tell which container registry in {place} to use, or there is none"),
            )
            .with_fix(format!(
                "Give the one that you use the tag {MARK}. anyrig makes no registry, because each bills every day"
            ))),
            _ => Err(Failure::new(
                FailureKind::NotSetUp,
                format!("Several registries in {place} have the tag {MARK}, and one has to be chosen"),
            )
            .with_fix("Leave the tag on one of them")),
        }
    }

    async fn form(
        &self,
        host: &str,
        path: &str,
        fields: &[(&str, &str)],
        answer: &str,
    ) -> Result<String, Refused> {
        let what = "log in to the registry";
        let body: Vec<_> = fields
            .iter()
            .map(|(name, value)| format!("{name}={}", encode(value)))
            .collect();
        let said = self
            .send(Sent {
                method: "POST",
                host,
                path: path.to_owned(),
                headers: vec![(
                    "content-type",
                    "application/x-www-form-urlencoded".to_owned(),
                )],
                body: body.join("&").into_bytes(),
                audience: None,
                what,
                is_once: false,
            })
            .await?;
        let said: Value = said.json().map_err(|_| unreadable(what, "it is no JSON"))?;
        Ok(needed(&said, answer, what)?.to_owned())
    }

    /// A token for the whole registry, with what the login may do there. It ends by itself within hours.
    async fn long_token(&self, host: &str) -> Result<String, Failure> {
        let own = self.login.token(Audience::Manage, self.clock.now()).await?;
        let fields = [
            ("grant_type", "access_token"),
            ("service", host),
            ("access_token", own.text()),
        ];
        Ok(self
            .form(host, "/oauth2/exchange", &fields, "refresh_token")
            .await?)
    }

    /// A token for one thing in the registry and for minutes.
    async fn short_token(&self, host: &str, long: &str, scope: &str) -> Result<String, Refused> {
        let fields = [
            ("grant_type", "refresh_token"),
            ("service", host),
            ("scope", scope),
            ("refresh_token", long),
        ];
        self.form(host, "/oauth2/token", &fields, "access_token")
            .await
    }

    /// Every item of a list of the registry, over all its pages.
    async fn listed(
        &self,
        host: &str,
        start: String,
        field: &str,
        token: &str,
    ) -> Result<Vec<Value>, Refused> {
        let what = "list what is in the registry";
        let (mut path, mut all) = (start, Vec::new());
        for _ in 0..PAGES {
            let answer = self
                .send(Sent {
                    method: "GET",
                    host,
                    path,
                    headers: vec![("authorization", format!("Bearer {token}"))],
                    body: Vec::new(),
                    audience: None,
                    what,
                    is_once: false,
                })
                .await?;
            let said: Value = answer
                .json()
                .map_err(|_| unreadable(what, "it is no JSON"))?;
            match said.get(field) {
                Some(Value::Array(items)) => all.extend(items.iter().cloned()),
                // An empty registry has a null here.
                Some(Value::Null) => {}
                _ => return Err(unreadable(what, &format!("it has no {field}"))),
            }
            match next(answer.header("link")) {
                None if answer.header("link").is_some() => {
                    return Err(unreadable(what, "its next page is at another place"));
                }
                None => return Ok(all),
                Some(next) => path = next,
            }
        }
        Err(unreadable(what, "its list has no end"))
    }

    async fn pushed(&self, place: &str) -> Result<Vec<ContainerImage>, Failure> {
        let what = "list what is in the registry";
        let host = self.registry(place).await?;
        let long = self.long_token(&host).await?;
        let token = self.short_token(&host, &long, "registry:catalog:*").await?;
        let start = "/acr/v1/_catalog?n=100".to_owned();
        let mut images = Vec::new();
        for name in self.listed(&host, start, "repositories", &token).await? {
            let name = name.as_str().filter(|name| is_repository(name));
            let name = name.ok_or_else(|| unreadable(what, "a repository has a broken name"))?;
            let scope = format!("repository:{name}:metadata_read");
            let token = self.short_token(&host, &long, &scope).await?;
            let start = format!("/acr/v1/{name}/_manifests?n=100");
            for one in self.listed(&host, start, "manifests", &token).await? {
                let tags = one.get("tags").and_then(Value::as_array);
                let tags = tags.into_iter().flatten().filter_map(Value::as_str);
                images.push(ContainerImage {
                    repository: format!("{host}/{name}"),
                    digest: needed(&one, "digest", what)?.to_owned(),
                    tags: tags.map(str::to_owned).collect(),
                    bytes: at(&one, "imageSize").and_then(Value::as_u64),
                    pushed_at: time(&one, "createdTime"),
                });
            }
        }
        Ok(images)
    }
}

#[async_trait]
impl Registry for Azure {
    /// The token opens the whole registry with the rights of the login, because the one for a single repository
    /// is no password for `docker login`, and nobody names a repository here. So a login with only the right to
    /// pull is the safe one for a server.
    async fn registry_login(&self, region: &str) -> Result<RegistryLogin, Failure> {
        let registry = self.caller.registry(region).await?;
        let password = self.caller.long_token(&registry).await?;
        let until = ends(&password).ok_or_else(|| {
            // One that may never end must not go to a server.
            unreadable(
                "log in to the registry",
                "the token does not say when it ends",
            )
        })?;
        Ok(RegistryLogin {
            registry,
            user: USER.to_owned(),
            password,
            until: Some(until),
        })
    }

    async fn container_images(&self, region: &str) -> Result<Vec<ContainerImage>, Failure> {
        self.caller.pushed(region).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_token_goes_only_to_a_registry_of_azure() {
        let of = |host: &str| json!({ "properties": { "loginServer": host } });
        assert_eq!(
            host(&of("Mine.azurecr.io")).ok().as_deref(),
            Some("mine.azurecr.io")
        );
        for wrong in [
            "mine.example.com",
            "azurecr.io",
            "a.b.azurecr.io",
            "x/.azurecr.io",
            "",
        ] {
            assert!(host(&of(wrong)).is_err(), "{wrong}");
        }
        let link = |text| next(Some(text));
        assert_eq!(
            link("</acr/v1/_catalog?last=a>; rel=\"next\"").as_deref(),
            Some("/acr/v1/_catalog?last=a")
        );
        assert_eq!(link("<https://example.com/>; rel=\"next\""), None);
        assert_eq!(link("<//example.com/>; rel=\"next\""), None);
    }

    #[test]
    fn a_token_says_when_it_ends() {
        let body = URL_SAFE_NO_PAD.encode(json!({ "exp": 1_767_225_600 }).to_string());
        let end = ends(&format!("head.{body}.signature")).expect("a time");
        assert_eq!(end.as_second(), 1_767_225_600);
        assert_eq!(ends("no token"), None);
    }
}
