//! The warning of a provider that takes a server back. Something on the server asks for it, because only a program
//! there can, and writes it into one file. The server's half is `notice.sh`.

use anyrig_provider_contract::NoticeCheck;
use anyrig_types::cause::{Cause, Refusal};
use jiff::Timestamp;

use crate::Access;

const SCRIPT: &str = include_str!("notice.sh");
/// Where a program on the server can watch for it.
const FILE: &str = "/run/anyrig/notice";

impl Access {
    /// Puts the watch onto a server whose end is proved. It is not in the boot script, because that has little
    /// room, and a server without a warning is still of use.
    pub async fn watch_for_notice(&self, notice: &NoticeCheck) -> Result<(), Refusal> {
        let every = notice.every.as_secs().max(1).to_string();
        let done = self.root_step(SCRIPT, &[&every, notice.check]).await?;
        done.map(drop).map_err(|why| {
            Refusal::new(
                Cause::NotHealthy,
                format!("Nothing on the server warns when the provider takes it back: {why}"),
                "The server can be used all the same",
            )
        })
    }

    /// When the provider takes the server back, once it has said so.
    pub async fn notice(&self) -> Result<Option<Timestamp>, Refusal> {
        let said = self
            .step(&format!("[ -s {FILE} ] && cat {FILE}; echo looked"))
            .await?;
        let said = String::from_utf8_lossy(&said.out).into_owned();
        let Some(moment) = said.strip_suffix("looked\n") else {
            return Err(Refusal::new(
                Cause::CannotTell,
                "The server does not say whether it is being taken back",
                "Try again",
            ));
        };
        let second = moment.trim().parse().ok();
        Ok(second.and_then(|second| Timestamp::from_second(second).ok()))
    }
}
