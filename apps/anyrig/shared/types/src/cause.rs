//! Why anyrig refused, or could not do, what was asked. Other programs branch on these names and on
//! the exit codes, so neither ever changes its meaning.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

macro_rules! causes {
    ($(#[doc = $doc:literal] $variant:ident = $code:literal, $name:literal;)+) => {
        /// One reason, with a stable name and an exit code of its own.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
        pub enum Cause {
            $(#[doc = $doc] #[serde(rename = $name)] $variant,)+
        }

        impl Cause {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The name in a JSON answer.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)+ }
            }

            /// The exit code of the program.
            pub const fn exit_code(self) -> u8 {
                match self { $(Self::$variant => $code,)+ }
            }

            /// One line for the help.
            pub const fn meaning(self) -> &'static str {
                match self { $(Self::$variant => $doc.trim_ascii_start(),)+ }
            }
        }
    };
}

causes! {
    /// anyrig itself failed. Please report it.
    Internal = 1, "internal";
    /// The command or one of its options is wrong.
    Usage = 2, "usage";
    /// The home folder is not safe to use, or cannot be used.
    Home = 10, "home";
    /// The config file has an error, or holds something it must not.
    Config = 11, "config";
    /// The database could not be read or written.
    Database = 12, "database";
    /// The database was written by a newer anyrig.
    DatabaseNewer = 13, "database-newer";
    /// A record cannot be read, so nothing that spends money may start.
    RecordDamaged = 14, "record-damaged";
    /// No record or server has that name or ID.
    NotFound = 15, "not-found";
    /// Another anyrig is changing the same thing.
    Busy = 16, "busy";
    /// A rented server still runs.
    ServersRunning = 17, "servers-running";
    /// The request key belongs to another request.
    KeyTaken = 18, "key-taken";
    /// The server cannot be used: its end is not proved or has passed, and it is not gone yet.
    NotHealthy = 19, "not-healthy";
    /// The step would pass a limit: a cap on spending, the longest hours, or the one that was given.
    CapReached = 20, "cap-reached";
    /// No cap on spending covers the server, and a start asks for one first.
    NoCap = 21, "no-cap";
    /// The server did not prove that it ends by itself, so it was ended.
    EndNotProved = 22, "end-not-proved";
    /// It was told to stop, or the person did not say yes.
    Stopped = 23, "stopped";
    /// This anyrig cannot prove that it started that server.
    NotOurs = 24, "not-ours";
    /// The project file has an error, or does not allow this.
    Project = 25, "project";
    /// A program asked for a server where no project file lets programs start any.
    NotOptedIn = 26, "not-opted-in";
    /// The provider has none of that type free right now.
    NoCapacity = 30, "no-capacity";
    /// The account's quota is too small for it.
    QuotaFull = 31, "quota-full";
    /// The provider's own tool or login is missing.
    NoLogin = 32, "no-login";
    /// The provider's login has expired.
    LoginExpired = 33, "login-expired";
    /// The account may not do that.
    NotAllowed = 34, "not-allowed";
    /// The provider does not have that type in that region.
    WrongRegion = 35, "wrong-region";
    /// The provider asked anyrig to slow down.
    RateLimited = 36, "rate-limited";
    /// The provider did not answer.
    Unreachable = 37, "unreachable";
    /// The provider's answer does not say what happened. Something may be running.
    CannotTell = 38, "cannot-tell";
    /// The provider cannot do that.
    Unsupported = 39, "unsupported";
    /// The system's own ssh or ssh-keygen is missing.
    NoSsh = 40, "no-ssh";
    /// ssh could not reach the server, so nothing ran there.
    NoConnection = 41, "no-connection";
    /// The connection broke while the command ran. It may still run on the server.
    ConnectionLost = 42, "connection-lost";
    /// The server showed another host key than its own, so nothing was sent to it.
    HostKey = 43, "host-key";
    /// The folder for the command is not on the server, so nothing ran.
    NoFolder = 44, "no-folder";
    /// The server is gone, and its key could not be deleted here.
    KeyLeft = 45, "key-left";
    /// The copy broke off, so nothing of it is used. No command runs in its folder until a whole one is there.
    CopyBroken = 46, "copy-broken";
    /// What was there before would be lost, and no copy of anyrig put it there.
    InTheWay = 47, "in-the-way";
    /// The server sent files that could have reached out of their folder, so none of them was kept.
    UnsafeCopy = 48, "unsafe-copy";
    /// The account lacks something that has to be set up at the provider first, such as an open port for ssh.
    NotSetUp = 49, "not-set-up";
    /// The update could not be found, checked or installed.
    Update = 50, "update";
    /// Nobody has confirmed the host key of that own server yet, so nothing is sent to it.
    NotConfirmed = 51, "not-confirmed";
    /// The bucket or the image can be read by others, so nothing goes into it and nothing comes out of it.
    NotPrivate = 52, "not-private";
    /// It cannot be deleted, because something still needs it.
    InUse = 53, "in-use";
    /// There is no such image that is ready, for that account, region and processor.
    NoImage = 54, "no-image";
    /// The server has no docker, so no container runs there.
    NoContainers = 55, "no-containers";
    /// Something is still kept at a provider and bills there.
    ThingsKept = 56, "things-kept";
    /// The provider took the server back, and the work on it went with it.
    TakenBack = 57, "taken-back";
    /// Nobody saw how the background job ended.
    JobLost = 58, "job-lost";
}

/// A refusal: its cause, one sentence, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Refusal {
    pub cause: Cause,
    pub message: String,
    pub fix: String,
}

impl Refusal {
    pub fn new(cause: Cause, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            cause,
            message: message.into(),
            fix: fix.into(),
        }
    }

    /// Something that should not happen.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(
            Cause::Internal,
            message,
            "Report it at https://github.com/sidhanthapoddar99/anyrig/issues",
        )
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for Refusal {}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_cause_has_its_own_name_and_code() {
        let names: HashSet<_> = Cause::ALL.iter().map(|c| c.name()).collect();
        let codes: HashSet<_> = Cause::ALL.iter().map(|c| c.exit_code()).collect();
        assert_eq!(names.len(), Cause::ALL.len());
        assert_eq!(codes.len(), Cause::ALL.len());
        // 0 is success, and the shell uses 126 and above for itself.
        assert!(codes.iter().all(|code| (1..126).contains(code)));
        for cause in Cause::ALL {
            let json = serde_json::to_string(cause).expect("a cause is text");
            assert_eq!(json, format!("\"{}\"", cause.name()));
            assert!(cause.meaning().ends_with('.'), "{}", cause.name());
        }
    }
}
