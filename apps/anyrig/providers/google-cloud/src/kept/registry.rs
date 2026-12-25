//! The container images of the project, and a login for a server that can only read them.
//!
//! The person's own token opens everything at Google, so it never goes to a server. Google cuts a token down only
//! for buckets. So a server gets the token of an account of its own, which a person makes once with nothing but
//! the right to read container images. It ends after an hour.

use anyrig_provider_contract::{ContainerImage, Failure, FailureKind, Registry, RegistryLogin};
use async_trait::async_trait;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    GoogleCloud,
    call::{
        Again, Ask,
        lists::read_all,
        refused::unreadable,
        words::{encoded, is_name, last, word},
    },
};

const HOST: &str = "artifactregistry.googleapis.com";
/// The name of the account that only reads container images.
const READER: &str = "anyrig-registry";
/// The user that Google's registry takes together with a token.
const USER: &str = "oauth2accesstoken";

#[derive(Deserialize)]
struct Repository {
    /// The whole path of it.
    name: String,
    format: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Image {
    /// Its address, with the digest after an `@`.
    uri: String,
    #[serde(default)]
    tags: Vec<String>,
    image_size_bytes: Option<String>,
    upload_time: Option<Timestamp>,
}

fn checked(region: &str) -> Result<&str, Failure> {
    if is_name(region) {
        return Ok(region);
    }
    let why = format!("{region:?} is no region of Google Cloud");
    Err(Failure::new(FailureKind::WrongRegion, why))
}

#[async_trait]
impl Registry for GoogleCloud {
    async fn registry_login(&self, region: &str) -> Result<RegistryLogin, Failure> {
        let region = checked(region)?;
        let about = self.caller.login.about().await?;
        let project = &about.project;
        // A project under a domain writes it the other way round in such an address.
        let host = match project.split_once(':') {
            Some((domain, name)) => format!("{name}.{domain}"),
            None => project.clone(),
        };
        let account = format!("{READER}@{host}.iam.gserviceaccount.com");
        let right = "iam.serviceAccounts.getAccessToken";
        let ask = Ask::send(
            "POST",
            "iamcredentials.googleapis.com",
            format!(
                "/v1/projects/-/serviceAccounts/{}:generateAccessToken",
                encoded(&account)
            ),
            right,
            &json!({
                "scope": ["https://www.googleapis.com/auth/cloud-platform"],
                "lifetime": "3600s",
            }),
            Again::SameTwice,
        );
        let said = match self.caller.json(&ask).await {
            Ok(said) => said,
            Err(no) if matches!(no.status, 403 | 404) => {
                let me = about.account.as_deref().unwrap_or("<account>");
                let why = format!(
                    "The project {project} has no account {READER} that this login may use, and a server gets no \
                     other login for its container images"
                );
                let fix = format!(
                    "Make it once: gcloud services enable iamcredentials.googleapis.com --project={project} && \
                     gcloud iam service-accounts create {READER} --project={project} && gcloud projects \
                     add-iam-policy-binding {project} --member=serviceAccount:{account} \
                     --role=roles/artifactregistry.reader && gcloud iam service-accounts \
                     add-iam-policy-binding {account} --project={project} --member={} \
                     --role=roles/iam.serviceAccountTokenCreator",
                    word(&format!("user:{me}"))
                );
                return Err(Failure::new(FailureKind::NotSetUp, why).with_fix(fix));
            }
            Err(no) => return Err(no.into()),
        };
        let token = said["accessToken"]
            .as_str()
            .filter(|token| !token.is_empty());
        let until = said["expireTime"].as_str().and_then(|at| at.parse().ok());
        // A login that nobody knows the end of may never end.
        let (Some(token), Some(until)) = (token, until) else {
            return Err(unreadable(right, "it has no token with an end").into());
        };
        Ok(RegistryLogin {
            registry: format!("{region}-docker.pkg.dev"),
            user: USER.to_owned(),
            password: token.to_owned(),
            until: Some(until),
        })
    }

    async fn container_images(&self, region: &str) -> Result<Vec<ContainerImage>, Failure> {
        let region = checked(region)?;
        let project = self.caller.login.project().await?;
        let right = "artifactregistry.repositories.list";
        let path = format!("/v1/projects/{project}/locations/{region}/repositories?pageSize=500");
        let mut repositories: Vec<Repository> = Vec::new();
        let take = |page: &Value| read_all(&page["repositories"], right, &mut repositories);
        self.caller.pages(HOST, &path, right, take).await?;
        let mut all = Vec::new();
        for repository in repositories {
            if repository.format.as_deref() != Some("DOCKER") {
                continue;
            }
            let right = "artifactregistry.dockerimages.list";
            let place = last(&repository.name);
            let path = format!(
                "/v1/projects/{project}/locations/{region}/repositories/{}/dockerImages?pageSize=500",
                encoded(place)
            );
            let mut images: Vec<Image> = Vec::new();
            let take = |page: &Value| read_all(&page["dockerImages"], right, &mut images);
            self.caller.pages(HOST, &path, right, take).await?;
            for image in images {
                let (address, digest) = image
                    .uri
                    .split_once('@')
                    .ok_or_else(|| unreadable(right, "an image in it has no digest"))?;
                all.push(ContainerImage {
                    repository: address.to_owned(),
                    digest: digest.to_owned(),
                    tags: image.tags,
                    bytes: image.image_size_bytes.and_then(|size| size.parse().ok()),
                    pushed_at: image.upload_time,
                });
            }
        }
        Ok(all)
    }
}
