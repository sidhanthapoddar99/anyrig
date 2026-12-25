//! The calls to AWS: signed, read, and asked again where that is safe.

use std::time::Duration;

use anyrig_base::{clock::Clock, pace::Pace, random};
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::Timestamp;
use roxmltree::{Document, Node};
use serde_json::Value;

use crate::{
    images::Deleted,
    login::Login,
    refused::{Refused, unreadable},
    request::{Call, host},
    xml::{self, Unreadable},
};

/// The first pause before a request is asked again. Each one after it is twice as long.
const PAUSE: Duration = Duration::from_millis(500);
/// More pages than any account fills.
const PAGES: usize = 500;

pub(crate) type Params = Vec<(String, String)>;

pub(crate) struct Caller {
    pub(crate) client: anyrig_http::Client,
    pub(crate) login: Login,
    pub(crate) clock: Box<dyn Clock>,
    /// How long one request is asked again while AWS says that there are too many.
    pub(crate) patience: Duration,
    pub(crate) pace: Option<Pace>,
    pub(crate) deleted: Deleted,
}

/// When a request may be asked again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Again {
    /// It changes nothing, or asking twice does the same as asking once.
    WhenBusy,
    /// Only when AWS says that it did not even look at it.
    WhenTooMany,
    /// Not even then, because the question itself costs money.
    Never,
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
        // Each question to Cost Explorer costs a cent, one that failed perhaps too.
        let again = if service == "ce" {
            Again::Never
        } else {
            Again::WhenBusy
        };
        let content = if service == "billing" {
            "application/x-amz-json-1.0"
        } else {
            "application/x-amz-json-1.1"
        };
        let answer = self
            .ask(
                (region, service),
                &right,
                headers,
                content,
                body.to_string(),
                again,
            )
            .await?;
        serde_json::from_str(&answer.1).map_err(|e| unreadable(&right, &e.to_string()))
    }

    /// A form or JSON for a service that takes everything as a `POST` to `/`.
    async fn ask(
        &self,
        (region, service): (&str, &str),
        right: &str,
        mut headers: Vec<(&'static str, String)>,
        content: &str,
        body: String,
        again: Again,
    ) -> Result<(Option<Timestamp>, String), Refused> {
        headers.push(("content-type", content.to_owned()));
        let (host, region) = host(service, region);
        let call = Call {
            headers,
            body: body.into_bytes(),
            again,
            ..Call::new("POST", host, (region, service), right)
        };
        let answer = self.send(&call).await?;
        let body = String::from_utf8(answer.body);
        let body = body.map_err(|_| unreadable(right, "it is no text"))?;
        Ok((answer.date, body))
    }

    /// One request, asked again with longer and longer pauses while that is safe and may help.
    pub(crate) async fn send(&self, call: &Call<'_>) -> Result<anyrig_http::Answer, Refused> {
        let again = call.again;
        if again == Again::Never {
            return self.send_once(call).await;
        }
        let (mut pause, mut waited) = (PAUSE.min(self.patience / 8), Duration::ZERO);
        let mut is_unclear = false;
        loop {
            let mut refused = match self.send_once(call).await {
                Ok(answer) => return Ok(answer),
                Err(refused) => refused,
            };
            refused.after_unclear = is_unclear;
            is_unclear = refused.any_may_have_happened();
            let is_worth_it = refused.failure.kind == FailureKind::RateLimited
                || refused.is_busy && again == Again::WhenBusy;
            if refused.failure.kind == FailureKind::RateLimited {
                self.pace.iter().for_each(Pace::told);
            }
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
