//! Through which OAuth client a login came. gcloud does not say it, so Google is asked once about each new token, and
//! before that nothing is asked of Colab.
//!
//! Google goes by the client which program asks. One that came through the client of gcloud or of another program would
//! hide that it is anyrig.

use std::{fs::File, io::Read, path::Path};

use anyrig_base::clock::Clock;
use anyrig_http::{Client, Request};
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::SignedDuration;
use serde::Deserialize;

use crate::{
    google::call::{PAUSES, encoded},
    login::Login,
};

/// Where Google says what a token is.
const TOKENS: &str = "oauth2.googleapis.com";
/// The rights that anyrig's own calls need. The mail address is asked for because gcloud wants it, and used for nothing.
const NEEDED: [&str; 3] = [
    "openid",
    "https://www.googleapis.com/auth/cloud-platform",
    "https://www.googleapis.com/auth/colaboratory",
];
/// The end of every ID of a client.
const CLIENTS: &str = ".apps.googleusercontent.com";
/// More than any file of a client holds.
const MOST: u64 = 64 * 1024;

/// The file of a client. Its secret stands beside the ID, and nothing here takes that up.
#[derive(Deserialize)]
struct ClientFile {
    /// Only a client of the type Desktop stands under this name.
    installed: Option<PublicPart>,
}

#[derive(Deserialize)]
struct PublicPart {
    client_id: String,
}

/// What Google says about a token. The person's mail address stands in it too, and is not read.
#[derive(Deserialize)]
struct Told {
    /// The client that asked for the token, and the one that it is meant for.
    azp: Option<String>,
    aud: Option<String>,
    scope: Option<String>,
}

impl Login {
    /// Refuses a token that did not come through the person's own client, or that lacks a right.
    pub(crate) async fn came_through(
        &self,
        own: &str,
        client: &Client,
        clock: &dyn Clock,
        token: &str,
    ) -> Result<(), Failure> {
        let told = self.what_it_is(client, clock, token).await?;
        let refused =
            |why: String| Failure::new(FailureKind::NoLogin, why).with_fix(self.how_to_log_in());
        if told.azp.or(told.aud).as_deref() != Some(own) {
            return Err(refused(
                "The Google login did not come through your own OAuth client, so anyrig asked nothing of Colab with it"
                    .to_owned(),
            ));
        }
        let scope = told.scope.unwrap_or_default();
        let has = |needed: &&str| scope.split(' ').any(|one| one == *needed);
        let missing: Vec<_> = NEEDED.into_iter().filter(|one| !has(one)).collect();
        if !missing.is_empty() {
            return Err(refused(format!(
                "The Google login lacks a right, so anyrig asked nothing of Colab with it: {}. When Google asks, \
                 every box has to be ticked",
                missing.join(", ")
            )));
        }
        Ok(())
    }

    /// The public ID in the file of the person's own client.
    pub(crate) fn own_client(&self) -> Result<String, Failure> {
        let file = self.client()?;
        let refused = |why: &str| {
            let why = format!("{} {why}", file.display());
            Failure::new(FailureKind::NotSetUp, why).with_fix(
                "In your own Google Cloud project, open APIs & Services, then Clients, and save the file of a client of \
                 the type Desktop app there",
            )
        };
        let text = read(&file).map_err(|why| refused(&format!("cannot be read: {why}")))?;
        // What the parser says is left out, because it can hold a part of the file.
        let whole: ClientFile = serde_json::from_slice(&text)
            .map_err(|_| refused("is not the file of an OAuth client"))?;
        let part = whole
            .installed
            .ok_or_else(|| refused("is not the file of an OAuth client of the type Desktop app"))?;
        let is_id = part.client_id.strip_suffix(CLIENTS).is_some_and(|name| {
            let plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
            !name.is_empty() && name.bytes().all(plain)
        });
        if !is_id {
            return Err(refused("names no OAuth client"));
        }
        Ok(part.client_id)
    }

    async fn what_it_is(
        &self,
        client: &Client,
        clock: &dyn Clock,
        token: &str,
    ) -> Result<Told, Failure> {
        let mut pauses = PAUSES.iter();
        loop {
            let request = Request {
                method: "POST",
                host: TOKENS.to_owned(),
                path: "/tokeninfo".to_owned(),
                headers: vec![(
                    "content-type",
                    "application/x-www-form-urlencoded".to_owned(),
                )],
                // Never in the address, because programs on the way write addresses down.
                body: format!("access_token={}", encoded(token)).into_bytes(),
            };
            let (is_no, told) = match client.send(request).await {
                Ok(answer) if answer.is_good() => (false, answer.json::<Told>().ok()),
                // Google knows the question and not the token.
                Ok(answer) => (matches!(answer.status, 400 | 401), None),
                Err(_) => (false, None),
            };
            if let Some(told) = told {
                return Ok(told);
            }
            if is_no {
                let why = "Google does not take the login that gcloud gave";
                return Err(
                    Failure::new(FailureKind::LoginExpired, why).with_fix(self.how_to_log_in())
                );
            }
            let Some(pause) = pauses.next() else {
                let why = "Google did not say through which OAuth client the login came, so anyrig asked nothing \
                           of Colab with it";
                let fix = format!(
                    "Look at this computer's network, then try again. If it stays so, sign in again: {}",
                    self.command_to_log_in()
                );
                return Err(Failure::new(FailureKind::Unreachable, why).with_fix(fix));
            };
            clock.sleep(SignedDuration::from_secs(*pause)).await;
        }
    }
}

fn read(file: &Path) -> std::io::Result<Vec<u8>> {
    let mut text = Vec::new();
    File::open(file)?.take(MOST).read_to_end(&mut text)?;
    Ok(text)
}
