//! Through which OAuth client a login came. gcloud does not say it, so Google is asked once about each new token, and
//! before that nothing is asked of Colab.
//!
//! Google goes by the client which program asks. One that came through the client of gcloud or of another program would
//! hide that it is anyrig.
//!
//! Only an end does not wait for that answer. What runs uses units until it ends, so an end goes on with the login as
//! it is when Google says nothing. It stops only when Google names another client, because the session is then no
//! work of this login.

use std::{fs::File, io::Read, path::Path, time::Duration};

use anyrig_base::clock::Clock;
use anyrig_http::{Client, Request};
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::SignedDuration;
use serde::Deserialize;
use tokio::time::timeout;

use crate::{
    google::call::{PAUSES, encoded},
    login::{Login, Purpose},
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
/// Where a person sees every session of their account and can end it.
const PAGE: &str = "https://colab.research.google.com";
/// More than any file of a client holds.
const MOST: u64 = 64 * 1024;
/// How long an end waits for the answer.
const SOON: Duration = Duration::from_secs(5);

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

/// What came back to the question about a token.
enum Word {
    This(Told),
    /// Google knows the question and not the token.
    NotKnown,
    Nothing,
}

impl Login {
    /// Whether this token came through the person's own client and has every right. For work everything else is a
    /// refusal. For an end only another client is, and it goes on with a token that nobody could tell anything
    /// about, because Colab itself says no to one that is not good for it.
    pub(crate) async fn came_through(
        &self,
        own: &str,
        client: &Client,
        clock: &dyn Clock,
        token: &str,
        purpose: Purpose,
    ) -> Result<bool, Failure> {
        let told = match purpose {
            Purpose::Work => self.what_it_is(client, clock, token).await?,
            Purpose::End => match timeout(SOON, self.ask_about(client, clock, token)).await {
                Ok(Word::This(told)) => told,
                _ => return Ok(false),
            },
        };
        let through = told.azp.or(told.aud);
        if through.is_none() && purpose == Purpose::End {
            return Ok(false);
        }
        if through.as_deref() != Some(own) {
            return Err(self.another_client(purpose));
        }
        let scope = told.scope.unwrap_or_default();
        let has = |needed: &&str| scope.split(' ').any(|one| one == *needed);
        let missing: Vec<_> = NEEDED.into_iter().filter(|one| !has(one)).collect();
        if missing.is_empty() || purpose == Purpose::End {
            return Ok(missing.is_empty());
        }
        let why = format!(
            "The Google login lacks a right, so anyrig asked nothing of Colab with it: {}. When Google asks, every \
             box has to be ticked",
            missing.join(", ")
        );
        Err(Failure::new(FailureKind::NoLogin, why).with_fix(self.how_to_log_in()))
    }

    fn another_client(&self, purpose: Purpose) -> Failure {
        let why = "The Google login did not come through your own OAuth client, so anyrig asked nothing of Colab \
                   with it";
        let again = self.how_to_log_in();
        Failure::new(FailureKind::NoLogin, why).with_fix(match purpose {
            Purpose::Work => again,
            Purpose::End => format!("{again}. Or end the session yourself, on {PAGE}"),
        })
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
            match self.ask_about(client, clock, token).await {
                Word::This(told) => return Ok(told),
                Word::NotKnown => {
                    let why = "Google does not take the login that gcloud gave";
                    let failure = Failure::new(FailureKind::LoginExpired, why);
                    return Err(failure.with_fix(self.how_to_log_in()));
                }
                Word::Nothing => {}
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

    async fn ask_about(&self, client: &Client, clock: &dyn Clock, token: &str) -> Word {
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
        match client.send(request).await {
            Ok(answer) if answer.is_good() => answer.json().map_or(Word::Nothing, Word::This),
            Ok(answer) if matches!(answer.status, 400 | 401) => Word::NotKnown,
            Ok(answer) => {
                if answer.status == 429 {
                    self.too_many(clock).await;
                }
                Word::Nothing
            }
            Err(_) => Word::Nothing,
        }
    }
}

fn read(file: &Path) -> std::io::Result<Vec<u8>> {
    let mut text = Vec::new();
    File::open(file)?.take(MOST).read_to_end(&mut text)?;
    Ok(text)
}
