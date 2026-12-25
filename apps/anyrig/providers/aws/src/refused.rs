//! What it means when AWS says no.

use anyrig_http::{Answer, Lost};
use anyrig_provider_contract::{Failure, FailureKind as Kind, names::nameless};
use jiff::Timestamp;
use roxmltree::Document;
use serde_json::Value;

use crate::rights;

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
    /// An earlier try of the same request may have been carried out, whatever AWS said to the last one.
    pub(crate) after_unclear: bool,
}

impl Refused {
    /// Whether any try of the request may have been carried out. For something new only this counts, because a refusal
    /// of the last try says nothing about the one before.
    pub(crate) fn any_may_have_happened(&self) -> bool {
        self.after_unclear || self.failure.may_have_happened()
    }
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
            after_unclear: false,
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
    let Some((code, message)) = said(answer) else {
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
        let file = rights::file_with(right).map_or_else(String::new, |(name, _)| {
            format!(" (anyrig status --policy aws/{name} prints all of them)")
        });
        failure = failure.with_fix(format!(
            "Give this login the right {right}{file}, or ask whoever runs the account"
        ));
    }
    if let Some(region) = answer
        .header("x-amz-bucket-region")
        .filter(|_| kind == Kind::WrongRegion)
    {
        failure = failure.with_fix(format!("The bucket is in {region}"));
    }
    if kind == Kind::Unsupported {
        failure = failure.with_fix(help(&code));
    }
    Refused {
        failure,
        code,
        date: answer.date,
        is_busy: answer.status >= 500,
        after_unclear: false,
    }
}

/// A question before the first request that makes something leaves nothing behind.
pub(crate) fn nothing_made(refused: Refused) -> Failure {
    let mut failure = refused.failure;
    if failure.may_have_happened() {
        failure.kind = Kind::Unreachable;
        failure.fix = Some("Nothing new was made. Try again in a few minutes".to_owned());
    }
    failure
}

/// What a person can do about a refusal that no kind stands for.
fn help(code: &str) -> &'static str {
    match code {
        "BucketNotEmpty" => "Delete what is in it first",
        "PreconditionFailed" | "ConditionalRequestConflict" => {
            "Use another name, because a file with this one is there"
        }
        "NoSuchBucket" | "NoSuchKey" | "NoSuchUpload" => "Look at what is there now",
        "InvalidSnapshot.InUse" => "Delete the image that needs it first",
        _ => "Update anyrig, and report it if it stays: anyrig update",
    }
}

/// The code and the message, in XML or in JSON.
fn said(answer: &Answer) -> Option<(String, String)> {
    let body = &answer.text();
    if let Ok(json) = serde_json::from_str::<Value>(body) {
        let word = |names: [&str; 2]| names.iter().find_map(|name| json.get(name)?.as_str());
        // A service with paths names the error in a header, with an address behind a colon.
        let header = answer.header("x-amzn-errortype");
        let header = header.and_then(|code| code.split(':').next());
        // It can be a whole name, such as `com.amazon.coral.service#ThrottlingException`.
        let code = word(["__type", "error"]).or(header)?.rsplit('#').next()?;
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

fn kind(status: u16, code: &str) -> Kind {
    match code {
        "RequestLimitExceeded"
        | "Throttling"
        | "ThrottlingException"
        | "TooManyRequestsException"
        | "LimitExceededException"
        | "SlowDown"
        | "SlowDownException" => Kind::RateLimited,
        "InsufficientInstanceCapacity"
        | "InsufficientVolumeCapacity"
        | "InsufficientAddressCapacity"
        | "InsufficientFreeAddressesInSubnet"
        | "SpotMaxPriceTooLow" => Kind::NoCapacity,
        "InstanceLimitExceeded"
        | "VcpuLimitExceeded"
        | "VolumeLimitExceeded"
        | "MaxSpotInstanceCountExceeded"
        | "SnapshotLimitExceeded"
        | "ResourceLimitExceeded"
        | "TooManyBuckets" => Kind::QuotaFull,
        "InvalidInstanceType"
        | "Unsupported"
        | "PermanentRedirect"
        | "TemporaryRedirect"
        | "AuthorizationHeaderMalformed" => Kind::WrongRegion,
        "AuthFailure"
        | "InvalidClientTokenId"
        | "InvalidAccessKeyId"
        | "UnrecognizedClientException"
        | "SignatureDoesNotMatch"
        | "MissingAuthenticationToken" => Kind::NoLogin,
        "RequestExpired" | "ExpiredToken" | "ExpiredTokenException" | "RequestTimeTooSkewed" => {
            Kind::LoginExpired
        }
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
    use anyrig_provider_contract::names::without_names;
    use anyrig_types::cause::Refusal;

    use super::*;

    fn answer(status: u16, body: &str) -> Answer {
        Answer {
            status,
            date: None,
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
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

    /// It is kept beside the price list, and whose account it is has no business there.
    #[test]
    fn a_kept_refusal_names_nobody() {
        let message = "You are not authorized. User: arn:aws:iam::123456789012:user/ada is not authorized to \
                       perform: ec2:DescribeInstanceTypes on account 123456789012";
        let body = ec2("UnauthorizedOperation", message);
        let failure = refused("ec2:DescribeInstanceTypes", &answer(403, &body)).failure;
        let kept = without_names(&Refusal::from(failure));
        let text = format!("{} {}", kept.message, kept.fix);
        for name in ["123456789012", "ada", "arn:"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
    }

    /// The name of a bucket has the number of the account in it.
    #[test]
    fn a_kept_refusal_of_a_bucket_names_no_account() {
        let bucket = "anyrig-0abc-123456789012-eu-central-1-an";
        let body = format!(
            "<?xml version=\"1.0\"?><Error><Code>AccessDenied</Code><Message>User: \
             arn:aws:iam::123456789012:user/ada is not authorized to perform: s3:PutObject on resource: \
             \"arn:aws:s3:::{bucket}/one\"</Message><BucketName>{bucket}</BucketName></Error>"
        );
        let failure = refused("s3:PutObject", &answer(403, &body)).failure;
        let there = Refusal::new(
            anyrig_types::cause::Cause::InTheWay,
            format!("The bucket {bucket} is not empty, so it stays"),
            format!("Look at https://{bucket}.s3.eu-central-1.amazonaws.com/one"),
        );
        for why in [Refusal::from(failure), there] {
            let kept = without_names(&why);
            let text = format!("{} {}", kept.message, kept.fix);
            for name in ["123456789012", "ada", "0abc"] {
                assert!(!text.contains(name), "{name}: {text}");
            }
        }
    }
}
