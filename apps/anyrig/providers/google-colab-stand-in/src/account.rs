//! The Google account behind the stand-in, and what `gcloud` and `colab` say of it.

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::{State, google::Reply, session::Spec};

/// How long a token of the account works.
const TOKEN: SignedDuration = SignedDuration::from_hours(1);
const SCOPES: [&str; 4] = [
    "openid",
    "https://www.googleapis.com/auth/userinfo.email",
    "https://www.googleapis.com/auth/cloud-platform",
    "https://www.googleapis.com/auth/colaboratory",
];

/// How the login stands that gcloud holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Login {
    Good,
    /// Nobody has signed in yet.
    None,
    /// Google ended it, as it does after 7 days with a client in "Testing".
    RunOut,
}

pub(crate) struct Account {
    pub(crate) id: String,
    pub(crate) email: String,
    pub(crate) project: Option<String>,
    pub(crate) tier: &'static str,
    pub(crate) login: Login,
    /// What the account may start, and whether Google calls it eligible.
    pub(crate) specs: Vec<(Spec, bool)>,
    pub(crate) at_once: usize,
    tokens: Vec<(String, Timestamp)>,
}

impl Account {
    pub(crate) fn new() -> Self {
        let spec = |accelerator: Option<&str>, shape: &str| Spec {
            variant: match accelerator {
                Some(_) => "VARIANT_GPU".to_owned(),
                None => "VARIANT_CPU".to_owned(),
            },
            // Google names it for every machine, and has a word for one without.
            accelerator: Some(accelerator.unwrap_or("NONE").to_owned()),
            shape: shape.to_owned(),
        };
        let (standard, high) = ("SHAPE_STANDARD", "SHAPE_HIGHMEM");
        let specs = [
            (None, standard, true),
            (None, high, true),
            (Some("T4"), standard, true),
            (Some("T4"), high, true),
            (Some("L4"), standard, true),
            (Some("A100"), standard, true),
            (Some("A100"), high, true),
            (Some("G4"), standard, true),
            (Some("H100"), standard, false),
        ];
        Self {
            id: "100000000000000000001".to_owned(),
            email: "somebody@example.com".to_owned(),
            project: Some("stand-in-project".to_owned()),
            tier: "SUBSCRIPTION_TIER_PRO",
            login: Login::Good,
            specs: specs
                .into_iter()
                .map(|(accelerator, shape, eligible)| (spec(accelerator, shape), eligible))
                .collect(),
            at_once: 1,
            tokens: Vec::new(),
        }
    }

    pub(crate) fn knows(&self, token: &str, now: Timestamp) -> bool {
        self.tokens
            .iter()
            .any(|(own, until)| own == token && now < *until)
    }

    pub(crate) fn forget_tokens(&mut self) {
        self.tokens.clear();
    }
}

/// What a program prints, and how it ends.
struct Said {
    out: String,
    error: String,
    code: u8,
}

fn good(out: impl Into<String>) -> Said {
    Said {
        out: out.into(),
        error: String::new(),
        code: 0,
    }
}

fn bad(code: u8, error: impl Into<String>) -> Said {
    Said {
        out: String::new(),
        error: error.into(),
        code,
    }
}

impl State {
    /// One call of a program. It says no to words that the real one would not know, and to a call for another
    /// login than the one of its own folder.
    pub(crate) fn program(&mut self, asked: &Value) -> Reply {
        let words = asked["words"].as_array().into_iter().flatten();
        let words: Vec<_> = words
            .filter_map(Value::as_str)
            .filter(|one| *one != "--quiet")
            .collect();
        let folder = asked["folder"].as_str().unwrap_or_default();
        let is_right = self.config.as_deref().is_none_or(|own| own == folder);
        let said = if asked["has_other_login"] == true {
            bad(
                70,
                "ERROR: (stand-in) GOOGLE_APPLICATION_CREDENTIALS names another login",
            )
        } else if !is_right {
            bad(
                71,
                format!("ERROR: (stand-in) CLOUDSDK_CONFIG is {folder:?}"),
            )
        } else if asked["program"] == "colab" {
            self.colab(&words)
        } else {
            self.gcloud(&words)
        };
        Reply::json(&json!({ "out": said.out, "error": said.error, "code": said.code }))
    }

    fn gcloud(&mut self, words: &[&str]) -> Said {
        match words {
            ["config", "list", "--format=json"] => {
                let mut core = json!({ "account": self.account.email });
                if let Some(project) = &self.account.project {
                    core["project"] = json!(project);
                }
                good(json!({ "core": core }).to_string())
            }
            ["auth", "application-default", "print-access-token"] => self.token(),
            ["auth", "application-default", "login", client, scopes]
                if client.starts_with("--client-id-file=") =>
            {
                let asked = scopes.trim_start_matches("--scopes=").split(',');
                let asked: Vec<_> = asked.collect();
                if !SCOPES.iter().all(|scope| asked.contains(scope)) {
                    return bad(1, "ERROR: (stand-in) a scope is missing");
                }
                self.account.login = Login::Good;
                good("")
            }
            _ => bad(2, format!("ERROR: (gcloud) Invalid choice: {words:?}")),
        }
    }

    fn token(&mut self) -> Said {
        const HOW: &str = "ERROR: (gcloud.auth.application-default.print-access-token)";
        match self.account.login {
            Login::Good => {
                self.count += 1;
                let token = format!("stand-in-account-token-{:08}", self.count);
                let until = self.clock.now() + TOKEN;
                self.account.tokens.push((token.clone(), until));
                good(format!("{token}\n"))
            }
            Login::None => bad(
                1,
                format!(
                    "{HOW} Your default credentials were not found. To set up Application Default \
                     Credentials, see https://cloud.google.com/docs/authentication/external/set-up-adc for more \
                     information."
                ),
            ),
            Login::RunOut => bad(
                1,
                format!(
                    "{HOW} There was a problem refreshing your current auth tokens: ('invalid_grant: Token has \
                     been expired or revoked.', {{'error': 'invalid_grant'}})"
                ),
            ),
        }
    }

    fn colab(&mut self, words: &[&str]) -> Said {
        match (words, self.account.login) {
            (["--auth=adc", "usage"], Login::Good) => {
                self.settle();
                let lines = self.units.lines(self.sessions.len(), self.rate());
                good(match self.switches.notice {
                    // The program tells of a new version between its lines.
                    true => lines.replacen('\n', "\nA new version of colab is out.\n", 1),
                    false => lines,
                })
            }
            (["--auth=adc", "usage"], _) => bad(1, "Error: no valid credentials were found"),
            _ => bad(2, format!("Error: No such command {words:?}")),
        }
    }
}
