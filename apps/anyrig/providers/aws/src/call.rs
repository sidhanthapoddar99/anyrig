//! The calls to AWS: signed, read, and asked again where that is safe.

use std::time::Duration;

use anyrig_base::{budget::Budget, clock::Clock, random};
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use roxmltree::{Document, Node};
use serde_json::Value;

use crate::{
    http::{Client, Request},
    login::Login,
    refused::{Refused, refused, unreadable},
    sign::signed,
    xml::{self, Unreadable},
};

/// The first pause before a request is asked again. Each one after it is twice as long.
const PAUSE: Duration = Duration::from_millis(500);
/// More pages than any account fills.
const PAGES: usize = 500;

pub(crate) type Params = Vec<(String, String)>;

pub(crate) struct Caller {
    pub(crate) client: Client,
    pub(crate) login: Login,
    pub(crate) clock: Box<dyn Clock>,
    /// How long one request is asked again while AWS says that there are too many.
    pub(crate) patience: Duration,
    pub(crate) calls: Option<Budget>,
}

/// When a request may be asked again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Again {
    /// It changes nothing, or asking twice does the same as asking once.
    WhenBusy,
    /// Only when AWS says that it did not even look at it.
    WhenTooMany,
}

/// An answer of EC2 or STS, as text.
pub(crate) struct Said {
    pub(crate) date: Option<Timestamp>,
    action: &'static str,
    body: String,
}

impl Said {
    /// What `read` finds in it.
    pub(crate) fn read<T>(
        &self,
        read: impl FnOnce(Node<'_, '_>) -> Result<T, Unreadable>,
    ) -> Result<T, Refused> {
        let found = Document::parse(&self.body)
            .map_err(|e| e.to_string())
            .and_then(|document| read(xml::root(&document, self.action)?));
        found.map_err(|why| unreadable(self.action, &why))
    }
}

impl Caller {
    /// Which account these keys belong to, by AWS itself.
    pub(crate) async fn account(&self) -> Result<String, Refused> {
        let place = ("us-east-1", "sts");
        let body = form("GetCallerIdentity", "2011-06-15", &Vec::new());
        let right = "sts:GetCallerIdentity";
        let answer = self
            .ask(place, right, Vec::new(), FORM, body, Again::WhenBusy)
            .await?;
        let said = Said {
            date: answer.0,
            action: "GetCallerIdentity",
            body: answer.1,
        };
        said.read(|root| xml::needed(root, "GetCallerIdentityResult/Account").map(str::to_owned))
    }

    pub(crate) async fn ec2(
        &self,
        region: &str,
        action: &'static str,
        params: &Params,
        again: Again,
    ) -> Result<Said, Refused> {
        let region = known(region)?;
        let body = form(action, "2016-11-15", params);
        let right = format!("ec2:{action}");
        let answer = self
            .ask((region, "ec2"), &right, Vec::new(), FORM, body, again)
            .await?;
        Ok(Said {
            date: answer.0,
            action,
            body: answer.1,
        })
    }

    /// Everything on all pages of a list.
    pub(crate) async fn all<T>(
        &self,
        region: &str,
        action: &'static str,
        params: Params,
        read: impl Fn(Node<'_, '_>) -> Result<Vec<T>, Unreadable>,
    ) -> Result<Vec<T>, Refused> {
        let mut all = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..PAGES {
            let mut params = params.clone();
            params.extend(next.iter().map(|next| param("NextToken", next)));
            let said = self.ec2(region, action, &params, Again::WhenBusy).await?;
            let (page, after) = said.read(|root| {
                let after = xml::text(root, "nextToken").map(str::to_owned);
                Ok((read(root)?, after))
            })?;
            all.extend(page);
            if after.is_none() {
                return Ok(all);
            }
            if after == next {
                return Err(unreadable(action, "the same page comes again"));
            }
            next = after;
        }
        Err(unreadable(action, "it never ends"))
    }

    /// A call of a service that speaks JSON.
    pub(crate) async fn json(
        &self,
        (region, service): (&str, &str),
        target: &str,
        body: &Value,
    ) -> Result<Value, Refused> {
        let region = known(region)?;
        let action = target.rsplit('.').next().unwrap_or(target);
        let right = format!("{service}:{action}");
        let headers = vec![("x-amz-target", target.to_owned())];
        let (service, again) = ((region, service), Again::WhenBusy);
        let answer = self
            .ask(
                service,
                &right,
                headers,
                "application/x-amz-json-1.1",
                body.to_string(),
                again,
            )
            .await?;
        serde_json::from_str(&answer.1).map_err(|e| unreadable(&right, &e.to_string()))
    }

    /// One request, asked again with longer and longer pauses while that is safe and may help.
    async fn ask(
        &self,
        place: (&str, &str),
        right: &str,
        mut headers: Vec<(&'static str, String)>,
        content: &str,
        body: String,
        again: Again,
    ) -> Result<(Option<Timestamp>, String), Refused> {
        headers.push(("content-type", content.to_owned()));
        let (mut pause, mut waited) = (PAUSE.min(self.patience / 8), Duration::ZERO);
        loop {
            self.spend(place.0, right, &body).await;
            let refused = match self.ask_once(place, right, headers.clone(), &body).await {
                Ok(answer) => return Ok(answer),
                Err(refused) => refused,
            };
            if refused.failure.kind == FailureKind::RateLimited {
                self.too_many(place.0, right, &body).await;
            }
            let is_worth_it = refused.failure.kind == FailureKind::RateLimited
                || refused.is_busy && again == Again::WhenBusy;
            if !is_worth_it || waited >= self.patience {
                return Err(refused);
            }
            // Programs that were refused together do not come back together.
            let part = random::bytes::<1>().map_or(255, |[byte]| byte);
            let now = pause / 2 + pause.mul_f64(f64::from(part) / 510.0);
            tokio::time::sleep(now).await;
            waited += now;
            pause *= 2;
        }
    }

    async fn ask_once(
        &self,
        (region, service): (&str, &str),
        right: &str,
        headers: Vec<(&'static str, String)>,
        body: &str,
    ) -> Result<(Option<Timestamp>, String), Refused> {
        let keys = self.login.keys(&self.client, &*self.clock).await?;
        let name = if service == "pricing" {
            "api.pricing"
        } else {
            service
        };
        let host = format!("{name}.{region}.amazonaws.com");
        let headers = signed(
            &keys,
            self.clock.now(),
            (region, service),
            &host,
            headers,
            body,
        );
        let request = Request {
            method: "POST",
            host,
            path: "/".to_owned(),
            headers,
            body: body.to_owned(),
        };
        let answer = self.client.send(request).await?;
        if answer.status != 200 {
            let mut refused = refused(right, &answer);
            if [FailureKind::LoginExpired, FailureKind::NoLogin].contains(&refused.failure.kind) {
                let failure = refused.failure.with_fix(self.login.how_to_log_in());
                refused.failure = off_by(answer.date, self.clock.now(), failure);
            }
            return Err(refused);
        }
        Ok((answer.date, answer.body))
    }
}

/// AWS takes a wrong clock on this computer for a login that has run out.
fn off_by(date: Option<Timestamp>, now: Timestamp, failure: Failure) -> Failure {
    let off = date.map(|date| date.duration_since(now).abs());
    if off.is_none_or(|off| off < SignedDuration::from_mins(5)) {
        return failure;
    }
    Failure::new(
        failure.kind,
        format!(
            "{}. This computer's clock is wrong, which AWS refuses",
            failure.message
        ),
    )
    .with_fix("Set this computer's clock, then try again")
}

const FORM: &str = "application/x-www-form-urlencoded; charset=utf-8";

pub(crate) fn param(name: impl Into<String>, value: impl Into<String>) -> (String, String) {
    (name.into(), value.into())
}

/// `Filter.1.Name=…&Filter.1.Value.1=…`, for each of these.
pub(crate) fn filters(all: &[(&str, &[&str])]) -> Params {
    let mut params = Vec::new();
    for (i, (name, values)) in (1..).zip(all) {
        params.push(param(format!("Filter.{i}.Name"), *name));
        for (j, value) in (1..).zip(*values) {
            params.push(param(format!("Filter.{i}.Value.{j}"), *value));
        }
    }
    params
}

fn form(action: &str, version: &str, params: &Params) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push_str(&format!("&{}={}", encoded(name), encoded(value)));
    }
    body
}

/// A text as a part of a query or a form.
pub(crate) fn encoded(text: &str) -> String {
    text.bytes().fold(String::new(), |mut all, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            all.push(char::from(byte));
        } else {
            all.push_str(&format!("%{byte:02X}"));
        }
        all
    })
}

/// The region, when its name can be a part of a host's name and belongs to the AWS that these logins open.
pub(crate) fn known(region: &str) -> Result<&str, Refused> {
    let is_plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    if region.is_empty() || region.len() > 40 || !region.bytes().all(is_plain) {
        let why = format!("{region:?} is no region of AWS");
        return Err(Failure::new(FailureKind::WrongRegion, why).into());
    }
    if ["cn-", "us-gov-", "us-iso", "eusc-"]
        .iter()
        .any(|other| region.starts_with(other))
    {
        let why = format!("{region} belongs to an AWS of its own, which anyrig cannot use");
        return Err(Failure::new(FailureKind::WrongRegion, why).into());
    }
    Ok(region)
}
