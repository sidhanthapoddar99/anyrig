//! A command in a container: which login its image needs, if any.

use anyrig_access::{Container, Host, Pass};
use anyrig_types::{cause::Refusal, record::Record};

use crate::Engine;

/// Whether the image's name begins with a registry's address. Without one it comes from the public one of docker.
fn names_a_registry(image: &str) -> bool {
    let first = image.split_once('/').map(|(first, _)| first);
    first.is_some_and(|first| first.contains(['.', ':']) || first == "localhost")
}

/// Brings the image to the server. The login for a registry is asked for only when the image lies in the registry of the
/// server's own account, and no other registry ever gets it.
pub async fn fetch(
    engine: &Engine,
    server: &Record,
    host: &Host<'_>,
    image: &str,
) -> Result<Container, Refusal> {
    // Before a login is asked for, which nobody would need.
    host.can_hold_containers()?;
    let region = server.server().map(|its| its.region.as_str());
    let region = region.filter(|_| names_a_registry(image));
    let Some(region) = region else {
        return host.fetch_image(image, None).await;
    };
    let account = &server.account;
    let provider = engine.provider(&account.provider, &account.profile)?;
    let login = match provider.registry() {
        Some(registry) => registry.registry_login(region).await.map(Some),
        None => Ok(None),
    };
    match login {
        Ok(login) => {
            let its = login
                .as_ref()
                .filter(|login| lies_in(image, &login.registry));
            let pass = its.map(|login| Pass {
                registry: &login.registry,
                user: &login.user,
                password: &login.password,
            });
            host.fetch_image(image, pass.as_ref()).await
        }
        // The image may be a public one, and then nobody needs the login. If it is not, both reasons are said.
        Err(failure) => host.fetch_image(image, None).await.map_err(|mut why| {
            let no_login = Refusal::from(failure);
            why.message = format!(
                "{}. The account's own registry gave no login either: {}",
                why.message, no_login.message
            );
            why
        }),
    }
}

/// The address has to end where the registry's does, or the login would go to somebody with a longer name.
fn lies_in(image: &str, registry: &str) -> bool {
    let registry = registry
        .trim_start_matches("https://")
        .trim_end_matches('/');
    !registry.is_empty()
        && image
            .strip_prefix(registry)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_goes_only_to_its_own_registry() {
        let registry = "123.dkr.ecr.us-east-1.amazonaws.com";
        assert!(lies_in(
            "123.dkr.ecr.us-east-1.amazonaws.com/trainer:v2",
            registry
        ));
        assert!(!lies_in(
            "123.dkr.ecr.us-east-1.amazonaws.com.example.net/trainer",
            registry
        ));
        assert!(!lies_in(
            "example.net/123.dkr.ecr.us-east-1.amazonaws.com/trainer",
            registry
        ));
        assert!(!lies_in("ubuntu:24.04", ""));
    }

    #[test]
    fn an_image_of_docker_itself_asks_for_no_login() {
        assert!(!names_a_registry("ubuntu:24.04"));
        assert!(!names_a_registry("team/trainer:v2"));
        assert!(names_a_registry("ghcr.io/team/trainer"));
        assert!(names_a_registry("localhost/trainer"));
    }
}
