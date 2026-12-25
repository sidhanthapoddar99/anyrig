//! A sign-in through IAM Identity Center. The person signs in with AWS's own tool, which leaves a token in a file.
//! With that token AWS hands out keys for one account and one role, for an hour or a few.

use std::{fs, path::PathBuf, time::Duration};

use anyrig_base::{clock::Clock, files, lock::Lock};
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Login, SPARE, sign_in_again};
use crate::{
    call::encoded,
    http::{Client, Request},
    refused::{Refused, refused, unreadable},
    sign::{Keys, Secret},
};

/// How long another program may take to renew the sign-in before this one tries by itself.
const RENEWAL: Duration = Duration::from_secs(20);

#[derive(Debug)]
pub(super) struct SignIn {
    pub(super) region: String,
    pub(super) account: String,
    pub(super) role: String,
    pub(super) file: PathBuf,
}

/// What AWS says to a request for keys.
#[derive(Deserialize)]
struct Given {
    #[serde(rename = "roleCredentials")]
    keys: GivenKeys,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GivenKeys {
    access_key_id: String,
    secret_access_key: String,
    session_token: String,
    /// In milliseconds.
    expiration: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Renewed {
    access_token: String,
    expires_in: i64,
    refresh_token: Option<String>,
}

impl SignIn {
    pub(super) async fn keys(
        &self,
        client: &Client,
        clock: &dyn Clock,
        login: &Login,
    ) -> Result<(Keys, Timestamp), Refused> {
        let profile = login.profile.as_str();
        let token = match self.kept(clock) {
            Some(token) => token,
            None => {
                // Several profiles often share one sign-in, and AWS takes each renewal only once. So one
                // program renews it, and the others find the new one. Without the lock it works as well, but
                // one of two at the same moment could be told to sign in again.
                let _renewing = Lock::wait_for(&login.renewing, RENEWAL).await;
                match self.kept(clock) {
                    Some(token) => token,
                    None => self.renewed(client, clock, profile).await?,
                }
            }
        };
        let path = format!(
            "/federation/credentials?role_name={}&account_id={}",
            encoded(&self.role),
            encoded(&self.account)
        );
        let request = Request {
            method: "GET",
            host: format!("portal.sso.{}.amazonaws.com", self.region),
            path,
            headers: vec![("x-amz-sso_bearer_token", token.0)],
            body: String::new(),
        };
        let action = "sso:GetRoleCredentials";
        let answer = client.send(request).await?;
        match answer.status {
            200 => {}
            // The token ran out sooner than the file says, or somebody signed out.
            401 => return Err(expired(profile).into()),
            _ => return Err(refused(action, &answer)),
        }
        let given: Given =
            serde_json::from_str(&answer.body).map_err(|e| unreadable(action, &shape(&e)))?;
        let until = Timestamp::from_millisecond(given.keys.expiration);
        let until = until.map_err(|e| unreadable(action, &e.to_string()))?;
        let keys = Keys {
            id: given.keys.access_key_id,
            secret: Secret(given.keys.secret_access_key),
            token: Some(Secret(given.keys.session_token)),
        };
        Ok((keys, until))
    }

    /// The token from the file, when it is good for a while.
    fn kept(&self, clock: &dyn Clock) -> Option<Secret> {
        let file: Value = serde_json::from_slice(&fs::read(&self.file).ok()?).ok()?;
        let word = |name: &str| file.get(name).and_then(Value::as_str);
        let until = word("expiresAt")?.parse::<Timestamp>().ok()?;
        let is_good = until > clock.now() + SPARE;
        word("accessToken")
            .filter(|_| is_good)
            .map(|token| Secret(token.to_owned()))
    }

    /// A new token, when the sign-in itself still holds. It goes back into the file, because AWS may take each
    /// renewal only once.
    async fn renewed(
        &self,
        client: &Client,
        clock: &dyn Clock,
        profile: &str,
    ) -> Result<Secret, Refused> {
        let gone = || Refused::from(expired(profile));
        let old = fs::read(&self.file).map_err(|_| gone())?;
        let mut file: Map<String, Value> = serde_json::from_slice(&old).map_err(|_| gone())?;
        let word = |name: &str| file.get(name).and_then(Value::as_str);
        let until = word("registrationExpiresAt").and_then(|time| time.parse::<Timestamp>().ok());
        let may_renew = until.is_some_and(|until| until > clock.now());
        let (Some(id), Some(secret), Some(refresh), true) = (
            word("clientId"),
            word("clientSecret"),
            word("refreshToken"),
            may_renew,
        ) else {
            return Err(gone());
        };
        let body = json!({
            "clientId": id,
            "clientSecret": secret,
            "grantType": "refresh_token",
            "refreshToken": refresh,
        });
        let request = Request {
            method: "POST",
            host: format!("oidc.{}.amazonaws.com", self.region),
            path: "/token".to_owned(),
            headers: vec![("content-type", "application/json".to_owned())],
            body: body.to_string(),
        };
        let action = "sso-oauth:CreateToken";
        let answer = client.send(request).await?;
        match answer.status {
            200 => {}
            // AWS's own tool does not know the lock, and may have renewed it a moment ago.
            400 | 401 => return self.kept(clock).ok_or_else(gone),
            _ => return Err(refused(action, &answer)),
        }
        let new: Renewed =
            serde_json::from_str(&answer.body).map_err(|e| unreadable(action, &shape(&e)))?;
        let until = clock.now() + SignedDuration::from_secs(new.expires_in);
        let until = until.strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
        file.insert("accessToken".to_owned(), json!(new.access_token));
        file.insert("expiresAt".to_owned(), json!(until));
        if let Some(refresh) = new.refresh_token {
            file.insert("refreshToken".to_owned(), json!(refresh));
        }
        let text = Value::Object(file).to_string();
        // Another program that was faster has a newer token in there, and this one is good as well. When the
        // file cannot be written, the person has to sign in again sooner, and this command still works.
        let _ = files::replace_private(&self.file, Some(&old), text.as_bytes());
        Ok(Secret(new.access_token))
    }
}

fn expired(profile: &str) -> Failure {
    Failure::new(
        FailureKind::LoginExpired,
        format!("The sign-in of AWS profile {profile:?} has run out, or there was none"),
    )
    .with_fix(sign_in_again(profile))
}

/// Where the answer is wrong, without what stands there.
fn shape(error: &serde_json::Error) -> String {
    format!("{:?} error at column {}", error.classify(), error.column())
}
