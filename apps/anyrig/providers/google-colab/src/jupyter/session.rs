//! Requests to one session: where it answers, its token, and what an answer without a file in it means.

use std::{sync::Arc, time::Duration};

use anyrig_http::{Answer, Client, Lost, Place, Request, Stream};
use anyrig_provider_contract::{Failure, FailureKind};

use super::{Door, Doors, message::plain};

/// The names of the machines behind Colab's notebooks end with this. The token goes to no other host, because
/// whoever has it can work on the session. No page of Google promises these names, so another one ends in a
/// failure that shows its end, and then it can be added here.
const HOSTS: [&str; 1] = [".prod.colab.dev"];
/// The first pause before the session is asked again. Each one after it is twice as long.
pub(super) const SHORT: Duration = Duration::from_secs(1);
const TOKEN: &str = "X-Colab-Runtime-Proxy-Token";
/// How much of a foreign text stands in a message.
const WORDS: usize = 300;

pub(super) struct Session {
    doors: Arc<dyn Doors>,
    id: String,
    client: Client,
}

/// Where the session answers, taken apart. It has no `Debug`, because of the token.
pub(super) struct Address {
    pub(super) host: String,
    /// What stands before every path, without a slash at its end.
    pub(super) base: String,
    pub(super) token: String,
}

impl Address {
    fn of(door: Door) -> Result<Self, Failure> {
        let no = |why: &str| {
            let why =
                format!("Google gave an address of the session that {why}, so nothing was sent");
            Failure::new(FailureKind::NoAnswer, why)
        };
        let Some(rest) = door.url.strip_prefix("https://") else {
            return Err(no("is not https"));
        };
        let (host, base) = match rest.find('/') {
            Some(at) => rest.split_at(at),
            None => (rest, ""),
        };
        let host = host.strip_suffix(":443").unwrap_or(host);
        let letters = |byte: u8| byte.is_ascii_alphanumeric() || b"-.".contains(&byte);
        if !host.bytes().all(letters) || !base.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(no("cannot be read"));
        }
        if base.contains(['?', '#', '%']) {
            return Err(no("has more in it than a place"));
        }
        let host = host.to_ascii_lowercase();
        let is_known = |end: &&str| host.len() > end.len() && host.ends_with(*end);
        if !HOSTS.iter().any(is_known) {
            // The end of the name is enough to correct the list. The whole of it is the address.
            let labels: Vec<_> = host.rsplit('.').take(3).collect();
            let end: Vec<_> = labels.into_iter().rev().collect();
            let end = end.join(".");
            return Err(no(&format!(
                "ends with {end}, which anyrig does not know as Colab's"
            )));
        }
        if door.token.is_empty() || !door.token.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(no("comes without a token that can be sent"));
        }
        Ok(Self {
            host,
            base: base.trim_end_matches('/').to_owned(),
            token: door.token,
        })
    }

    pub(super) fn token(&self) -> (&'static str, String) {
        (TOKEN, self.token.clone())
    }
}

/// One request to the session, before anybody knows its address.
pub(super) struct Ask {
    pub(super) method: &'static str,
    /// From `/api` or `/files` on, encoded.
    pub(super) path: String,
    pub(super) headers: Vec<(&'static str, String)>,
    pub(super) body: Vec<u8>,
}

impl Ask {
    pub(super) fn new(method: &'static str, path: impl Into<String>) -> Self {
        Self {
            method,
            path: path.into(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub(super) fn with_json(self, body: &serde_json::Value) -> Self {
        Self {
            headers: vec![("Content-Type", "application/json".to_owned())],
            body: body.to_string().into_bytes(),
            ..self
        }
    }
}

impl Session {
    pub(super) fn new(doors: Arc<dyn Doors>, id: String, place: Place) -> Self {
        Self {
            doors,
            id,
            client: Client::new(place),
        }
    }

    pub(super) async fn address(&self) -> Result<Address, Failure> {
        Address::of(self.doors.door(&self.id, false).await?)
    }

    /// The address with a new token, after a 404. Without one, nobody knows what the 404 meant.
    pub(super) async fn renewed(&self) -> Result<Address, Failure> {
        let door = self.doors.door(&self.id, true).await;
        door.and_then(Address::of).map_err(|failure| Failure {
            kind: FailureKind::NoAnswer,
            message: format!(
                "The Colab session answered \"not found\", which it also does for an old token, and there is \
                 no new one: {}",
                failure.message
            ),
            ..failure
        })
    }

    /// Whether Google still has the session, before anybody waits for it any longer.
    pub(super) async fn is_still_there(&self) -> Result<(), Failure> {
        let door = self.doors.door(&self.id, true).await;
        door.and_then(Address::of).map(drop)
    }

    /// Sends it, and once more with a new token after a 404. A 404 that comes back from here is a real one: a
    /// request that got one was not carried out, so sending it again does nothing twice.
    pub(super) async fn ask(&self, ask: &Ask) -> Result<Answer, Failure> {
        let answer = self.send(&self.address().await?, ask).await?;
        if answer.status != 404 {
            return Ok(answer);
        }
        self.send(&self.renewed().await?, ask).await
    }

    async fn send(&self, address: &Address, ask: &Ask) -> Result<Answer, Failure> {
        let mut headers = ask.headers.clone();
        headers.push(address.token());
        let request = Request {
            method: ask.method,
            host: address.host.clone(),
            path: format!("{}{}", address.base, ask.path),
            headers,
            body: ask.body.clone(),
        };
        let answer = self.client.send(request).await;
        answer.map_err(|lost| missed(lost, &address.host))
    }

    /// A connection for a WebSocket.
    pub(super) async fn open(&self, address: &Address) -> Result<Box<dyn Stream>, Failure> {
        let stream = self.client.open(&address.host).await;
        stream.map_err(|lost| missed(lost, &address.host))
    }
}

/// The address of a session stands in no message, so its host is taken out.
fn missed(lost: Lost, host: &str) -> Failure {
    let (kind, why) = match lost {
        Lost::NeverSent(why) => (FailureKind::Unreachable, why),
        Lost::MaybeRead(why) => (FailureKind::NoAnswer, why),
    };
    Failure::new(kind, why.replace(host, "The Colab session"))
}

/// An answer that is none of those that were hoped for.
pub(super) fn unexpected(doing: &str, answer: &Answer) -> Failure {
    refused(doing, answer.status, &answer.body)
}

pub(super) fn refused(doing: &str, status: u16, body: &[u8]) -> Failure {
    let kind = match status {
        401 | 403 => FailureKind::NotAllowed,
        429 => FailureKind::RateLimited,
        _ => FailureKind::NoAnswer,
    };
    // Jupyter says why in JSON. Anything else, such as a web page, is not worth showing.
    let said: Option<serde_json::Value> = serde_json::from_slice(body).ok();
    let said = said.and_then(|said| Some(plain(said["message"].as_str()?, WORDS)));
    let said = said.filter(|said| !said.is_empty());
    let said = said.map(|said| format!(": {said}")).unwrap_or_default();
    let message = format!("The Colab session did not {doing}, with status {status}{said}");
    let failure = Failure::new(kind, message);
    if kind == FailureKind::NotAllowed {
        // The right is the token's, and no setting at Google changes it.
        return failure
            .with_fix("Try again. When it stays so, end the session and start another one");
    }
    failure
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(url: &str, token: &str) -> Result<Address, Failure> {
        Address::of(Door {
            url: url.to_owned(),
            token: token.to_owned(),
        })
    }

    #[test]
    fn the_token_goes_only_to_colab_and_only_over_tls() {
        let good = address("https://8080-m-s-1.us-east1-0.prod.colab.dev/base/", "abc");
        let good = good.unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(good.host, "8080-m-s-1.us-east1-0.prod.colab.dev");
        assert_eq!(good.base, "/base");
        for url in [
            "http://8080-m-s-1.prod.colab.dev",
            "https://prod.colab.dev.example.com",
            "https://.prod.colab.dev",
            "https://example.com/.prod.colab.dev",
            "https://somebody@8080-m-s-1.prod.colab.dev",
            "https://8080-m-s-1.prod.colab.dev:8443",
            "https://8080-m-s-1.prod.colab.dev/a?b=c",
            "https://8080-m-s-1.prod.colab.dev/a\r\nb",
            "",
        ] {
            assert!(address(url, "abc").is_err(), "{url}");
        }
        assert!(address("https://8080-m-s-1.prod.colab.dev", "a\r\nb").is_err());
        assert!(address("https://8080-m-s-1.prod.colab.dev", "").is_err());
    }

    #[test]
    fn an_unknown_host_shows_only_its_end() {
        let refused = address("https://8080-m-s-secret.eu.colab.example.net", "abc");
        let why = refused.err().expect("refused").message;
        assert!(why.contains("colab.example.net"), "{why}");
        assert!(!why.contains("secret"), "{why}");
    }
}
