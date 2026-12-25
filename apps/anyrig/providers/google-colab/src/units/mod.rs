//! What is left on the account. Google's public API has no call for that, so Google's own command `colab` says
//! it, which was made for scripts. anyrig does not ask the address behind it, because Google documents it
//! nowhere.

pub(crate) mod longer;
pub(crate) mod offers;
pub(crate) mod uses;

use std::time::Duration;

use anyrig_provider_contract::{Balance, Bill, Billing, Failure, FailureKind};
use async_trait::async_trait;
use jiff::{Timestamp, civil::Date};

use crate::{
    Colab,
    google::call::Caller,
    google::refused::short,
    login::programs::{place, run},
    units::uses::{Use, shown, units},
};

const LIMIT: Duration = Duration::from_secs(30);

/// One reading of the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reading {
    /// In thousandths of a unit.
    pub(crate) left: u64,
    /// What all sessions of the account use together in an hour, in thousandths of a unit.
    pub(crate) per_hour: u64,
    pub(crate) sessions: u32,
}

impl Reading {
    /// Reads exactly the three lines and passes over every other one, such as a note about an update. `None`
    /// when one is missing, stands there twice or holds no number, because half an answer is none.
    fn read(text: &str) -> Option<Self> {
        let only = |start: &str| {
            let mut found = text
                .lines()
                .filter_map(|line| line.trim().strip_prefix(start));
            let first = found.next()?;
            found.next().is_none().then(|| first.trim())
        };
        let left = only("Current balance:")?.strip_suffix("compute units")?;
        let per_hour = only("Usage rate:")?.strip_suffix("/hr")?;
        Some(Self {
            left: thousandths(left.trim())?,
            per_hour: thousandths(per_hour.trim())?,
            sessions: only("Active assignments:")?.parse().ok()?,
        })
    }

    /// `None` while something runs and nothing goes off the balance yet, because Colab counts later than it starts.
    pub(crate) fn rate(&self) -> Option<u64> {
        (self.per_hour > 0 || self.sessions == 0).then_some(self.per_hour)
    }

    /// Refuses unless the units last from `now` until `end` and a tenth longer, at this use an hour. At a balance
    /// of zero Colab's free rules hold, and they forbid work outside the notebook.
    pub(crate) fn lasts(
        &self,
        one: &Use,
        per_hour: u64,
        now: Timestamp,
        end: Timestamp,
    ) -> Result<(), Failure> {
        let needed = used(per_hour, now, end);
        let with_spare = needed.saturating_add(needed.div_ceil(10));
        if self.left > 0 && self.left >= with_spare {
            return Ok(());
        }
        let source = if per_hour > one.thousandths_per_hour {
            "use as Colab counts it right now".to_owned()
        } else {
            one.source()
        };
        let why = format!(
            "The account has {} compute units left, and {} can use {} until its end, which with a tenth to \
             spare is {} ({source})",
            shown(self.left),
            one.name,
            shown(needed),
            shown(with_spare),
        );
        Err(Failure::new(FailureKind::QuotaFull, why)
            .with_fix("Ask for fewer hours or a smaller type, or buy units at Colab yourself"))
    }
}

/// `1183.20` as thousandths. A sign, a comma or a fourth decimal is refused, because a number that was read
/// wrong looks like any other one.
fn thousandths(text: &str) -> Option<u64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(whole) || !digits(part) || part.len() > 3 {
        return None;
    }
    let part: u64 = format!("{part:0<3}").parse().ok()?;
    whole
        .parse::<u64>()
        .ok()?
        .checked_mul(1000)?
        .checked_add(part)
}

impl Caller {
    /// A new reading. An error says that the balance is not known, which is never the same as none.
    pub(crate) async fn units(&self) -> Result<Reading, Failure> {
        let not_known = |why: String| {
            let why = format!("The balance of compute units is not known: {why}");
            Failure::new(FailureKind::NotSetUp, why)
        };
        let programs = &self.login.programs;
        let Some(colab) = place(programs.colab.as_deref(), "colab") else {
            let why = "colab, Google's own command for Colab, is not on this computer".to_owned();
            return Err(not_known(why).with_fix(
                "Install it as https://github.com/googlecolab/google-colab-cli says. It runs on Linux and macOS",
            ));
        };
        // It asks Colab itself, with the same login.
        self.token(None).await?;
        let folder = self.login.folder()?;
        let words = ["--auth=adc", "usage"];
        let printed = run(&colab, &words, folder.as_deref(), LIMIT).await;
        let printed = printed.map_err(|why| {
            let failure = not_known(why.message);
            Failure {
                kind: FailureKind::Unreachable,
                ..failure
            }
        })?;
        let fix = "Run it yourself and see what it says: colab --auth=adc usage";
        if !printed.is_good {
            // It writes some of its errors where its answers go.
            let said = format!("{} {}", printed.error, printed.out);
            let why = format!("colab says: {}", short(&said));
            return Err(not_known(why).with_fix(fix));
        }
        Reading::read(&printed.out).ok_or_else(|| {
            let why = "colab answered in another form than anyrig knows".to_owned();
            not_known(why).with_fix(fix)
        })
    }
}

#[async_trait]
impl Billing for Colab {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        let id = self.caller.owner().await?;
        let reading = self.caller.units().await?;
        // The plan only stands beside the number. Without it the number is as good.
        let plan = match self.caller.tier().await {
            Ok(tier) => format!(", plan {}", short(tier.word())),
            Err(_) => String::new(),
        };
        Ok(vec![Balance {
            id,
            name: format!("Colab{plan}"),
            left: units(reading.left),
            first: None,
            only_for: Vec::new(),
            per_hour: reading.rate().map(units),
            // Google says no date with the balance.
            expires: None,
            as_of: self.caller.clock.now(),
        }])
    }

    async fn bill(&self, _from: Date, _until: Date) -> Result<Bill, Failure> {
        let why = "Colab gives no bill to a program. It takes compute units off a balance that was paid before";
        Err(Failure::new(FailureKind::Unsupported, why)
            .with_fix("Look at the balance instead. What units cost stands at https://colab.research.google.com/signup"))
    }
}

/// What a session can use in this time, in thousandths of a unit, rounded up.
pub(crate) fn used(per_hour: u64, from: Timestamp, until: Timestamp) -> u64 {
    let seconds = u128::try_from(until.duration_since(from).as_secs()).unwrap_or(0) + 1;
    let all = (u128::from(per_hour) * seconds).div_ceil(3600);
    u64::try_from(all).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str =
        "Current balance: 1183.20 compute units\nUsage rate: 1.54/hr\nActive assignments: 1\n";

    #[test]
    fn the_three_lines_are_read_whatever_stands_between_them() {
        let reading = Reading {
            left: 1_183_200,
            per_hour: 1_540,
            sessions: 1,
        };
        assert_eq!(Reading::read(GOOD), Some(reading));
        let noisy = GOOD.replace("Usage", "A new version is out: 2.0\nUsage");
        assert_eq!(Reading::read(&noisy), Some(reading));
    }

    #[test]
    fn half_an_answer_is_not_known_and_never_zero() {
        for wrong in [
            String::new(),
            GOOD.replace("Active assignments: 1\n", ""),
            format!("{GOOD}Usage rate: 9.00/hr\n"),
            GOOD.replace("1183.20", "nan"),
            GOOD.replace("1183.20", "-1"),
            GOOD.replace("1183.20", "1,183.20"),
            GOOD.replace("1183.20 compute units", "1183.20"),
        ] {
            assert_eq!(Reading::read(&wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_session_that_seems_to_use_nothing_is_not_known() {
        let reading = |per_hour: u64, sessions: u32| Reading {
            left: 1,
            per_hour,
            sessions,
        };
        assert_eq!(reading(0, 1).rate(), None);
        assert_eq!(reading(0, 0).rate(), Some(0));
        assert_eq!(reading(1_540, 1).rate(), Some(1_540));
    }
}
