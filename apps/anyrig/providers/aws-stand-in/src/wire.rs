//! One request over HTTP, and its answer, which may be cut or late.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    thread,
    time::Duration,
};

use serde_json::Value;

use crate::s3;

/// One request, taken apart.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
    /// Such as `ec2`, from the name of the host.
    pub(crate) service: String,
    pub(crate) region: String,
    /// Such as `RunInstances`.
    pub(crate) action: String,
    /// The fields of a form or a query.
    pub(crate) fields: Vec<(String, String)>,
    /// The body, where it is JSON.
    pub(crate) json: Value,
    /// The path without its first `/`, such as the key of an object.
    pub(crate) path: String,
    pub(crate) body: String,
    headers: Vec<(String, String)>,
}

impl Asked {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        let header = self.headers.iter().find(|(key, _)| key == name);
        header.map(|(_, value)| value.as_str())
    }

    pub(crate) fn field(&self, name: &str) -> Option<&str> {
        let field = self.fields.iter().find(|(key, _)| key == name);
        field.map(|(_, value)| value.as_str())
    }

    /// The values of all fields such as `InstanceId.1`, `InstanceId.2`.
    pub(crate) fn list(&self, name: &str) -> Vec<&str> {
        let own = |key: &str| {
            let number = key
                .strip_prefix(name)
                .and_then(|rest| rest.strip_prefix('.'));
            number.is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
        };
        let fields = self.fields.iter().filter(|(key, _)| own(key));
        fields.map(|(_, value)| value.as_str()).collect()
    }

    /// The values that this filter lets through, when there is one.
    pub(crate) fn filter(&self, name: &str) -> Option<Vec<&str>> {
        let (key, _) = self.fields.iter().find(|(key, value)| {
            key.starts_with("Filter.") && key.ends_with(".Name") && value == name
        })?;
        Some(self.list(&format!("{}.Value", key.trim_end_matches(".Name"))))
    }

    /// The right that a login needs for it.
    pub(crate) fn right(&self) -> String {
        let service = match self.service.as_str() {
            "api.pricing" => "pricing",
            "portal.sso" => "sso",
            "oidc" => "sso-oauth",
            "api.ecr" => "ecr",
            bucket if bucket.ends_with(".s3") => "s3",
            other => other,
        };
        format!("{service}:{}", self.action)
    }

    fn read(stream: &TcpStream) -> Option<Self> {
        let mut reader = BufReader::new(stream);
        let mut line = || {
            let mut line = String::new();
            reader.read_line(&mut line).ok()?;
            Some(line.trim_end().to_owned())
        };
        let first = line()?;
        let target = first.split(' ').nth(1)?.to_owned();
        let mut headers = Vec::new();
        while let Some(line) = line().filter(|line| !line.is_empty()) {
            let (name, value) = line.split_once(':')?;
            headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
        }
        let header = |name: &str| {
            let header = headers.iter().find(|(key, _)| key == name);
            header.map(|(_, value)| value.clone()).unwrap_or_default()
        };
        let mut body = vec![0; header("content-length").parse().unwrap_or(0)];
        reader.read_exact(&mut body).ok()?;
        let body = String::from_utf8(body).ok()?;
        let host = header("host");
        let name = host.strip_suffix(".amazonaws.com")?;
        // One service has a single place for all regions.
        let (service, region) = name.rsplit_once('.').unwrap_or((name, "us-east-1"));
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        let is_form = header("content-type").contains("form");
        let fields = parts(if is_form { &body } else { query });
        let named = header("x-amz-target");
        let action = match path {
            "/federation/credentials" => "GetRoleCredentials".to_owned(),
            "/token" => "CreateToken".to_owned(),
            _ if service == "s3" || service.ends_with(".s3") => {
                let method = first.split(' ').next()?;
                s3::action(service, method, path, &fields)?.to_owned()
            }
            "/DescribeSavingsPlans" => "DescribeSavingsPlans".to_owned(),
            _ if is_form => fields.iter().find(|(key, _)| key == "Action")?.1.clone(),
            _ => named.rsplit('.').next()?.to_owned(),
        };
        Some(Self {
            service: service.to_owned(),
            region: region.to_owned(),
            action,
            fields,
            json: serde_json::from_str(&body).unwrap_or_default(),
            path: plain(path.trim_start_matches('/')),
            body,
            headers,
        })
    }
}

/// `a%2Fb` as the text that it stands for.
fn plain(text: &str) -> String {
    let mut bytes = text.bytes();
    let mut all = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let code = [bytes.next(), bytes.next()].map(|b| char::from(b.unwrap_or(b'0')));
            let code = String::from_iter(code);
            all.push(u8::from_str_radix(&code, 16).unwrap_or(b'?'));
        } else {
            all.push(byte);
        }
    }
    String::from_utf8_lossy(&all).into_owned()
}

/// `a=1&b=%2F`, taken apart.
fn parts(text: &str) -> Vec<(String, String)> {
    let fields = text.split('&').filter_map(|part| part.split_once('='));
    fields
        .map(|(key, value)| (plain(key), plain(value)))
        .collect()
}

pub(crate) enum Answer {
    Text {
        status: u16,
        date: String,
        body: String,
    },
    /// The connection ends in the middle of it.
    Half(Box<Answer>),
    Late(Duration, Box<Answer>),
    /// The connection ends without a word.
    Nothing,
}

impl Answer {
    pub(crate) fn text(status: u16, body: impl Into<String>) -> Self {
        Self::Text {
            status,
            date: String::new(),
            body: body.into(),
        }
    }

    pub(crate) fn with_date(self, now: &str) -> Self {
        match self {
            Self::Text { status, body, .. } => Self::Text {
                status,
                date: format!("Date: {now}\r\n"),
                body,
            },
            other => other,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let Self::Text { status, date, body } = self else {
            return Vec::new();
        };
        let length = body.len();
        format!("HTTP/1.1 {status} X\r\n{date}Content-Length: {length}\r\n\r\n{body}").into_bytes()
    }

    fn write(&self, stream: &mut TcpStream) {
        // Whoever asked may be gone by now.
        let _ = match self {
            Self::Half(whole) => {
                let bytes = whole.bytes();
                stream.write_all(&bytes[..bytes.len() - bytes.len() / 4])
            }
            Self::Late(by, answer) => {
                thread::sleep(*by);
                stream.write_all(&answer.bytes())
            }
            whole => stream.write_all(&whole.bytes()),
        };
    }
}

pub(crate) fn serve(mut stream: TcpStream, answer: impl FnOnce(Asked) -> Answer) {
    if let Some(asked) = Asked::read(&stream) {
        answer(asked).write(&mut stream);
    }
}
