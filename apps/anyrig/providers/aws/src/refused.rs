//! What it means when AWS says no.

use anyrig_provider_contract::{Failure, FailureKind as Kind};
use jiff::Timestamp;
use roxmltree::Document;
use serde_json::Value;

use crate::http::{Answer, Lost};

/// A request that did not go well.
#[derive(Debug)]
pub(crate) struct Refused {
    pub(crate) failure: Failure,
    /// AWS's own word for it. Empty when none came.
    pub(crate) code: String,
    /// When AWS said so, by its own clock.
    pub(crate) date: Option<Timestamp>,
    /// AWS is busy or broken for a moment, and did not say that it did anything.
    pub(crate) is_busy: bool,
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        refused.failure
    }
}

impl From<Failure> for Refused {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            code: String::new(),
            date: None,
            is_busy: false,
        }
    }
}

impl From<Lost> for Refused {
    fn from(lost: Lost) -> Self {
        match lost {
            Lost::NeverSent(why) => Failure::new(Kind::Unreachable, why),
            Lost::MaybeRead(why) => Failure::new(Kind::NoAnswer, why),
        }
        .into()
    }
}

/// An answer that is not what AWS documents says nothing about what happened.
pub(crate) fn unreadable(action: &str, why: &str) -> Refused {
    let message = format!("The answer of AWS to {action} cannot be read: {why}");
    Failure::new(Kind::NoAnswer, message).into()
}

/// The refusal in this answer, whose status is not 200. `right` is what the action needs, such as
/// `ec2:RunInstances`.
pub(crate) fn refused(right: &str, answer: &Answer) -> Refused {
    let Some((code, message)) = said(&answer.body) else {
        let mut refused = unreadable(
            right,
            &format!("it has status {} and no error", answer.status),
        );
        refused.is_busy = answer.status >= 500;
        return refused;
    };
    let kind = kind(answer.status, &code);
    // The rest is a coded text of thousands of letters.
    let message = message
        .split("Encoded authorization failure message")
        .next();
    let message = message.unwrap_or_default().trim();
    let shown = nameless(message);
    let mut failure = Failure::new(kind, format!("AWS refused {right}: {code}: {shown}"));
    if kind == Kind::NotAllowed {
        let right = missing(message).unwrap_or(right);
        failure = failure.with_fix(format!(
            "Give this login the right {right}, or ask whoever runs the account"
        ));
    }
    if kind == Kind::Unsupported {
        failure = failure.with_fix("Update anyrig, and report it if it stays: anyrig update");
    }
    Refused {
        failure,
        code,
        date: answer.date,
        is_busy: answer.status >= 500,
    }
}

/// The code and the message, in XML or in JSON.
fn said(body: &str) -> Option<(String, String)> {
    if let Ok(json) = serde_json::from_str::<Value>(body) {
        let word = |names: [&str; 2]| names.iter().find_map(|name| json.get(name)?.as_str());
        // It can be a whole name, such as `com.amazon.coral.service#ThrottlingException`.
        let code = word(["__type", "error"])?.rsplit('#').next()?;
        let message = word(["message", "Message"]).unwrap_or("it did not say why");
        return Some((code.to_owned(), message.to_owned()));
    }
    let document = Document::parse(body).ok()?;
    let error = document
        .descendants()
        .find(|node| node.has_tag_name_local("Error"))?;
    let word = |name: &str| {
        let child = error
            .children()
            .find(|child| child.has_tag_name_local(name))?;
        child.text().map(|text| text.trim().to_owned())
    };
    Some((word("Code")?, word("Message").unwrap_or_default()))
}

trait Local {
    fn has_tag_name_local(&self, name: &str) -> bool;
}
impl Local for roxmltree::Node<'_, '_> {
    /// Whatever namespace the answer uses.
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.tag_name().name() == name
    }
}

/// The right in a message such as `… is not authorized to perform: ec2:CreateTags on resource: …`.
fn missing(message: &str) -> Option<&str> {
    let (_, rest) = message.split_once("perform: ")?;
    let right = rest.split_whitespace().next()?;
    right.contains(':').then_some(right)
}

/// The message without the names of things in the account. Each one holds the number of the account and often the
/// name of a person, and a refusal is kept beside the price list and shown on pages.
fn nameless(message: &str) -> String {
    const LEFT_OUT: &str = "(left out)";
    let is_number = |part: &str| part.len() == 12;
    let words = message.split_whitespace().map(|word| {
        let mut digits = word.split(|c: char| !c.is_ascii_digit());
        match word.split_once("arn:") {
            Some((before, _)) => format!("{before}{LEFT_OUT}"),
            None if digits.any(is_number) => LEFT_OUT.to_owned(),
            None => word.to_owned(),
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

fn kind(status: u16, code: &str) -> Kind {
    match code {
        "RequestLimitExceeded"
        | "Throttling"
        | "ThrottlingException"
        | "TooManyRequestsException"
        | "SlowDownException" => Kind::RateLimited,
        "InsufficientInstanceCapacity"
        | "InsufficientVolumeCapacity"
        | "InsufficientAddressCapacity"
        | "InsufficientFreeAddressesInSubnet"
        | "SpotMaxPriceTooLow" => Kind::NoCapacity,
        "InstanceLimitExceeded"
        | "VcpuLimitExceeded"
        | "VolumeLimitExceeded"
        | "MaxSpotInstanceCountExceeded" => Kind::QuotaFull,
        "InvalidInstanceType" | "Unsupported" => Kind::WrongRegion,
        "AuthFailure"
        | "InvalidClientTokenId"
        | "UnrecognizedClientException"
        | "SignatureDoesNotMatch"
        | "MissingAuthenticationToken" => Kind::NoLogin,
        "RequestExpired" | "ExpiredToken" | "ExpiredTokenException" => Kind::LoginExpired,
        "UnauthorizedOperation" | "AccessDenied" | "AccessDeniedException" | "Blocked" => {
            Kind::NotAllowed
        }
        "OptInRequired" | "PendingVerification" | "DefaultVpcDoesNotExist" => Kind::NotSetUp,
        // The token belongs to an earlier start, so something of that one may run.
        "IdempotentParameterMismatch" | "IdempotentInstanceTerminated" => Kind::NoAnswer,
        // AWS documents the codes of the 400s as requests that it did not carry out, and says nothing
        // about the others.
        _ if (400..500).contains(&status) => Kind::Unsupported,
        _ => Kind::NoAnswer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(status: u16, body: &str) -> Answer {
        Answer {
            status,
            date: None,
            body: body.to_owned(),
        }
    }

    fn ec2(code: &str, message: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?><Response><Errors><Error><Code>{code}</Code><Message>{message}\
             </Message></Error></Errors><RequestID>x</RequestID></Response>"
        )
    }

    #[test]
    fn a_refusal_is_read_in_every_form() {
        let sts = "<ErrorResponse xmlns=\"https://sts.amazonaws.com/doc/2011-06-15/\"><Error>\
                   <Type>Sender</Type><Code>ExpiredToken</Code><Message>old</Message></Error>\
                   </ErrorResponse>";
        let json =
            r#"{"__type":"com.amazonaws.ssm#ThrottlingException","message":"Rate exceeded"}"#;
        for (status, body, code, kind) in [
            (
                503,
                ec2("RequestLimitExceeded", "slow"),
                "RequestLimitExceeded",
                Kind::RateLimited,
            ),
            (403, sts.to_owned(), "ExpiredToken", Kind::LoginExpired),
            (
                400,
                json.to_owned(),
                "ThrottlingException",
                Kind::RateLimited,
            ),
            (
                500,
                ec2("InsufficientInstanceCapacity", "none"),
                "InsufficientInstanceCapacity",
                Kind::NoCapacity,
            ),
            (
                400,
                ec2("SomethingNew", "no"),
                "SomethingNew",
                Kind::Unsupported,
            ),
        ] {
            let refused = refused("ec2:RunInstances", &answer(status, &body));
            assert_eq!((refused.code.as_str(), refused.failure.kind), (code, kind));
            assert!(!refused.failure.may_have_happened(), "{code}");
        }
    }

    #[test]
    fn what_is_not_said_to_have_failed_may_have_happened() {
        for (status, body) in [
            (500, ec2("InternalError", "broken")),
            (503, ec2("Unavailable", "later")),
            (400, ec2("IdempotentParameterMismatch", "another")),
            (502, "<html>Bad gateway</html>".to_owned()),
            (403, "no".to_owned()),
            (400, String::new()),
            (400, "<Response><Errors><Error><Code>Auth".to_owned()),
        ] {
            let refused = refused("ec2:RunInstances", &answer(status, &body));
            assert!(refused.failure.may_have_happened(), "{status} {body}");
        }
    }

    #[test]
    fn a_missing_right_is_named_and_the_coded_text_is_not_shown() {
        let message = "You are not authorized to perform this operation. User: arn:aws:iam::123456789012:user/ann \
                       is not authorized to perform: ec2:CreateTags on resource: \
                       arn:aws:ec2:us-east-1:123456789012:instance/* in account 123456789012. Encoded \
                       authorization failure message: AbCdEf";
        let refused = refused(
            "ec2:RunInstances",
            &answer(403, &ec2("UnauthorizedOperation", message)),
        );
        assert_eq!(refused.failure.kind, Kind::NotAllowed);
        for hidden in ["AbCdEf", "123456789012", "ann"] {
            assert!(!refused.failure.message.contains(hidden), "{hidden}");
        }
        let fix = refused.failure.fix.expect("a fix");
        assert!(fix.contains("ec2:CreateTags"), "{fix}");
    }
}
