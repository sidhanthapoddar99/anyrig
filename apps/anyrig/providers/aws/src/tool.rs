//! AWS's own command line, the program `aws`: how it uses this login, and what of it starts servers.

use std::ffi::OsString;

use anyrig_provider_contract::{Does, Tool};

/// What it still gets of its own variables. None of them chooses a login, a region or another place to ask.
const KEPT: &[&str] = &[
    "AWS_CA_BUNDLE",
    "AWS_CLI_FILE_ENCODING",
    "AWS_CLI_HISTORY_FILE",
    "AWS_CONFIG_FILE",
    "AWS_DATA_PATH",
    "AWS_DEFAULT_OUTPUT",
    "AWS_MAX_ATTEMPTS",
    "AWS_PAGER",
    "AWS_RETRY_MODE",
    "AWS_SHARED_CREDENTIALS_FILE",
];

/// The options that may stand before the service and take a value.
const WITH_VALUE: &[&str] = &[
    "--ca-bundle",
    "--cli-binary-format",
    "--cli-connect-timeout",
    "--cli-read-timeout",
    "--color",
    "--endpoint-url",
    "--output",
    "--query",
];
/// Those that take none.
const ALONE: &[&str] = &[
    "--debug",
    "--no-cli-auto-prompt",
    "--no-cli-pager",
    "--no-paginate",
    "--no-sign-request",
    "--no-verify-ssl",
];

/// Services that have no way to start a server.
const HARMLESS: &[&str] = &[
    "budgets",
    "ce",
    "cloudtrail",
    "configure",
    "cur",
    "ecr",
    "history",
    "iam",
    "kms",
    "login",
    "logout",
    "logs",
    "pricing",
    "route53",
    "s3",
    "s3api",
    "service-quotas",
    "sso",
    "sso-oidc",
    "sts",
    "support",
];

/// How a command begins that only looks, or that ends something.
const LOOKS_OR_ENDS: &[&str] = &[
    "batch-get-",
    "cancel-",
    "delete-",
    "deregister-",
    "describe-",
    "filter-",
    "get-",
    "list-",
    "lookup-",
    "release-",
    "search-",
    "stop-",
    "terminate-",
];

/// The well-known ways to a server. Everything that stands nowhere here cannot be told, so a way that is missing
/// is refused as well, only with other words.
const STARTS: &[(&str, &[&str])] = &[
    (
        "ec2",
        &[
            "create-capacity-reservation",
            "create-fleet",
            "modify-fleet",
            "modify-spot-fleet-request",
            "purchase-host-reservation",
            "purchase-reserved-instances-offering",
            "purchase-scheduled-instances",
            "request-spot-fleet",
            "request-spot-instances",
            "run-instances",
            "run-scheduled-instances",
            "start-instances",
        ],
    ),
    (
        "autoscaling",
        &[
            "create-auto-scaling-group",
            "execute-policy",
            "put-scheduled-update-group-action",
            "resume-processes",
            "set-desired-capacity",
            "start-instance-refresh",
            // Another one starts in its place, unless the group is made smaller with it.
            "terminate-instance-in-auto-scaling-group",
            "update-auto-scaling-group",
        ],
    ),
    ("batch", &["create-compute-environment", "submit-job"]),
    (
        "cloudformation",
        &[
            "create-stack",
            "deploy",
            "execute-change-set",
            "update-stack",
        ],
    ),
    ("ecs", &["create-service", "run-task", "update-service"]),
    ("eks", &["create-nodegroup", "update-nodegroup-config"]),
    ("emr", &["add-instance-groups", "create-cluster"]),
    (
        "lightsail",
        &[
            "create-instances",
            "create-instances-from-snapshot",
            "start-instance",
        ],
    ),
    ("rds", &["create-db-instance", "start-db-instance"]),
    (
        "sagemaker",
        &[
            "create-endpoint",
            "create-notebook-instance",
            "create-processing-job",
            "create-training-job",
            "start-notebook-instance",
        ],
    ),
];

pub(crate) fn tool(profile: &str, region: Option<&str>) -> Tool {
    let mut before = vec!["--profile".to_owned(), profile.to_owned()];
    if let Some(region) = region {
        before.extend(["--region".to_owned(), region.to_owned()]);
    }
    Tool {
        program: "aws",
        before,
        variables: "AWS_",
        kept: KEPT,
        // Otherwise the program could ask for other words than those that were looked at.
        set: &[("AWS_CLI_AUTO_PROMPT", "off")],
        install: "https://docs.aws.amazon.com/cli/latest/userguide/getting-started-install.html",
    }
}

pub(crate) fn does(words: &[OsString]) -> Does {
    let Some(words) = words
        .iter()
        .map(|word| word.to_str())
        .collect::<Option<Vec<_>>>()
    else {
        return Does::CannotTell;
    };
    if words
        .iter()
        .any(|word| is_short_for(word, &["--profile", "--region"]))
    {
        return Does::ChoosesAnother;
    }
    if words
        .iter()
        .any(|word| is_short_for(word, &["--cli-auto-prompt"]))
    {
        return Does::CannotTell;
    }
    let mut rest = words.iter().copied();
    let service = match next(&mut rest) {
        Next::Word(service) => service,
        Next::Nothing => return Does::StartsNothing,
        Next::CannotTell => return Does::CannotTell,
    };
    if service == "help" || HARMLESS.contains(&service) {
        return Does::StartsNothing;
    }
    let operation = match next(&mut rest) {
        Next::Word(operation) => operation,
        // The program only says that a word is missing.
        Next::Nothing => return Does::StartsNothing,
        Next::CannotTell => return Does::CannotTell,
    };
    let mut starts = STARTS.iter().filter(|(name, _)| *name == service);
    if starts.any(|(_, operations)| operations.contains(&operation)) {
        Does::Starts
    } else if ["help", "wait"].contains(&operation)
        || LOOKS_OR_ENDS
            .iter()
            .any(|begin| operation.starts_with(begin))
    {
        Does::StartsNothing
    } else {
        Does::CannotTell
    }
}

enum Next<'a> {
    Word(&'a str),
    Nothing,
    CannotTell,
}

/// The next word that is no option. An option that nobody here knows could take the word after it, and then
/// nobody knows which one counts.
fn next<'a>(words: &mut impl Iterator<Item = &'a str>) -> Next<'a> {
    while let Some(word) = words.next() {
        let name = word.split_once('=').map_or(word, |(name, _)| name);
        if !word.starts_with('-') {
            return Next::Word(word);
        } else if word == "--version" {
            return Next::Nothing;
        } else if WITH_VALUE.contains(&word) {
            words.next();
        } else if !ALONE.contains(&word) && !WITH_VALUE.contains(&name) {
            return Next::CannotTell;
        }
    }
    Next::Nothing
}

/// Whether the program takes this word for one of these options. It also takes the first letters of one.
fn is_short_for(word: &str, options: &[&str]) -> bool {
    let name = word.split_once('=').map_or(word, |(name, _)| name);
    name.len() > 2 && options.iter().any(|option| option.starts_with(name))
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStringExt;

    use super::*;

    /// The words of a person, as the shell gives them.
    fn said(line: &str) -> Vec<OsString> {
        line.split(' ').map(OsString::from).collect()
    }

    #[test]
    fn what_starts_a_server_is_told_from_what_does_not_and_the_rest_is_not_known() {
        for (does, lines) in [
            (
                Does::Starts,
                &[
                    "ec2 run-instances --instance-type t3.small",
                    "--output json ec2 run-instances",
                    "--output=json --debug ec2 --no-cli-pager run-instances",
                    "ec2 --query Instances run-instances",
                    "ec2 start-instances --instance-ids i-1",
                    "autoscaling set-desired-capacity --desired-capacity 3",
                    "autoscaling terminate-instance-in-auto-scaling-group --instance-id i-1",
                    "lightsail create-instances",
                    "cloudformation deploy --stack-name x",
                ][..],
            ),
            (
                Does::StartsNothing,
                &[
                    "--version",
                    "help",
                    "ec2",
                    "ec2 help",
                    "ec2 describe-instances --filters Name=x,Values=run-instances",
                    "ec2 describe-regions --region-names us-east-1",
                    "ec2 terminate-instances --instance-ids i-1",
                    "ec2 wait instance-terminated --instance-ids i-1",
                    "s3 cp a s3://b",
                    "sts get-caller-identity",
                    "sso login",
                    "autoscaling describe-auto-scaling-groups",
                ],
            ),
            (
                Does::CannotTell,
                &[
                    // A new option in front could take `describe-instances` for its value.
                    "--new describe-instances ec2 run-instances",
                    "ec2 --new describe-instances run-instances",
                    "ec2 modify-instance-attribute --instance-id i-1",
                    "ec2 hire-instances",
                    "newservice do-things",
                    "ssm start-automation-execution --document-name AWS-StartEC2Instance",
                    "ec2 describe-instances --cli-auto-prompt",
                    "ec2 describe-instances --cli-a",
                    "autoscaling detach-instances",
                ],
            ),
            (
                Does::ChoosesAnother,
                &[
                    "ec2 describe-instances --profile other",
                    "--profile=other ec2 describe-instances",
                    "--prof other ec2 describe-instances",
                    "ec2 describe-instances --region eu-west-1",
                    "ec2 describe-instances --reg=eu-west-1",
                ],
            ),
        ] {
            for line in lines {
                assert_eq!(super::does(&said(line)), does, "{line}");
            }
        }
        let unreadable = [OsString::from("ec2"), OsString::from_vec(vec![0xff])];
        assert_eq!(super::does(&unreadable), Does::CannotTell);
    }

    #[test]
    fn it_gets_the_chosen_login_and_no_variable_that_names_another() {
        let tool = super::tool("work", Some("us-east-1"));
        assert_eq!(tool.before, ["--profile", "work", "--region", "us-east-1"]);
        assert_eq!(super::tool("work", None).before, ["--profile", "work"]);
        for name in ["KEY", "SECRET", "TOKEN", "PROFILE", "REGION", "ROLE", "URL"] {
            assert!(tool.kept.iter().all(|kept| !kept.contains(name)), "{name}");
        }
    }
}
