//! A login as AWS's own tools leave it, and the two services that turn it into keys. Every value is invented.

use std::{fs, path::Path};

use anyrig_aws::Logins;
use anyrig_base::clock::Clock;
use jiff::SignedDuration;
use serde_json::json;

use crate::{
    No, State, no,
    wire::{Answer, Asked},
};

/// The profile that signs in through IAM Identity Center.
pub const PROFILE: &str = "test";
/// The ID of the key of the profile `keys`.
pub(crate) const KEY: &str = "AKIAINVENTED00000000";
/// How long a sign-in works before it has to be renewed, and how long the keys do that it gives.
const TOKEN: SignedDuration = SignedDuration::from_hours(8);
const KEYS: SignedDuration = SignedDuration::from_hours(1);

const CONFIG: &str = "\
[profile test]
sso_session = invented
sso_account_id = 111122223333
sso_role_name = Invented Role
region = nowhere-1

[sso-session invented]
sso_region = nowhere-1
sso_start_url = https://invented.example/start
sso_registration_scopes = sso:account:access
";

pub(crate) fn files(home: &Path) -> Logins {
    let folder = home.with_file_name("aws");
    Logins {
        config: folder.join("config"),
        credentials: folder.join("credentials"),
        sign_ins: folder.join("cache"),
    }
}

pub(crate) fn write(home: &Path) {
    let files = files(home);
    fs::create_dir_all(&files.sign_ins).expect("made");
    fs::write(&files.config, CONFIG).expect("written");
    let keys = format!("[keys]\naws_access_key_id = {KEY}\naws_secret_access_key = invented\n");
    fs::write(&files.credentials, keys).expect("written");
    let sign_in = json!({
        "startUrl": "https://invented.example/start",
        "region": "nowhere-1",
        "accessToken": "token-0",
        "expiresAt": "2026-01-01T02:30:00Z",
        "clientId": "client",
        "clientSecret": "client-secret",
        "registrationExpiresAt": "2099-01-01T00:00:00Z",
        "refreshToken": "refresh-0",
    });
    // The SHA-1 of `invented`.
    let file = files
        .sign_ins
        .join("b76abea404a9aea3ab28bee3d5ee98c49de456f0.json");
    fs::write(&file, sign_in.to_string()).expect("written");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    fs::set_permissions(file, mode).expect("closed to others");
}

impl State {
    pub(crate) fn give_keys(&mut self, asked: &Asked) -> Result<Answer, No> {
        let token = asked.header("x-amz-sso_bearer_token").unwrap_or_default();
        if !token.starts_with("token-") {
            return Err(no(
                401,
                "UnauthorizedException",
                "Session token not found or invalid",
            ));
        }
        let asked_for = (asked.field("account_id"), asked.field("role_name"));
        if asked_for != (Some("111122223333"), Some("Invented Role")) {
            return Err(no(403, "ForbiddenException", "No access"));
        }
        let until = self.fake.now() + KEYS;
        let id = format!("ASIAINVENTED{:08}", self.keys.len());
        let session = format!("session-{}", self.keys.len());
        self.keys.insert(id.clone(), (session.clone(), until));
        let keys = json!({ "roleCredentials": {
            "accessKeyId": id,
            "secretAccessKey": "invented",
            "sessionToken": session,
            "expiration": until.as_millisecond(),
        }});
        Ok(Answer::text(200, keys.to_string()))
    }

    pub(crate) fn renew_token(&mut self, asked: &Asked) -> Result<Answer, No> {
        let word = |name: &str| asked.json.get(name).and_then(|value| value.as_str());
        let refresh = word("refreshToken").and_then(|token| token.strip_prefix("refresh-"));
        let number = refresh.and_then(|number| number.parse::<u32>().ok());
        let number = number.filter(|number| *number == self.renewals);
        let (Some(number), Some("refresh_token"), Some("client"), Some("client-secret")) = (
            number,
            word("grantType"),
            word("clientId"),
            word("clientSecret"),
        ) else {
            return Err(no(
                400,
                "InvalidGrantException",
                "Invalid refresh token provided",
            ));
        };
        self.renewals = number + 1;
        let token = json!({
            "accessToken": format!("token-{}", self.renewals),
            "refreshToken": format!("refresh-{}", self.renewals),
            "tokenType": "Bearer",
            "expiresIn": TOKEN.as_secs(),
        });
        Ok(Answer::text(200, token.to_string()))
    }
}
