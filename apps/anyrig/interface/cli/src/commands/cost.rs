//! `anyrig cost`: what was spent by anyrig's own count, what the providers bill, and what costs money although
//! no server runs. What a person says about a past server stands in [`said`].

pub(crate) mod said;

use anyrig_actions::{
    given,
    money::{self, Asked, LIMIT, TO_THE_END, Whose},
};
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_money::{Bills, By, Comparison, Month, NOT_TOLD, Net, Sort, StillBilling, fetch::How};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    words::{clean, cost, price},
};
use anyrig_usage::hours_seen;

use crate::{
    ask::Consent,
    commands::{PROVIDERS, report},
    output::{Answer, Output},
    since::{Since, since},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Cost {
    /// Write down what this past server, bucket, snapshot or image did cost, because its record is damaged. The caps
    /// count it. It asks first
    #[arg(value_name = "ID", value_parser = given::word, requires = "dollars",
          conflicts_with_all = ["month", "since", "by", "account", "billed", "still_billing", "not_known"])]
    id: Option<String>,
    /// What the provider's own bill or console says that it did cost, in US dollars
    #[arg(value_name = "DOLLARS", value_parser = given::dollars)]
    dollars: Option<Usd>,
    /// List what is past and whose cost anyrig cannot read, each by the ID of its record
    #[arg(long, conflicts_with_all = ["month", "since", "by", "account", "billed", "still_billing"])]
    not_known: bool,
    /// One month, such as 2026-12. The default is the one that runs now
    #[arg(long, value_name = "MONTH", conflicts_with = "since")]
    month: Option<Month>,
    /// Since then instead, such as 24h, 7d or 2026-12-01
    #[arg(long, value_name = "WHEN", value_parser = since, conflicts_with_all = ["billed", "still_billing"])]
    since: Option<Since>,
    /// What each line stands for: day, month, project, account, provider, type, region, asker, server or
    /// label:<name>
    #[arg(long, value_name = "WHAT", default_value = "project", conflicts_with_all = ["billed", "still_billing"])]
    by: By,
    /// Only this account in config.toml
    #[arg(long, value_name = "NAME")]
    account: Option<String>,
    /// Put the bill of each provider beside anyrig's count, and name every difference
    #[arg(long, conflicts_with = "still_billing")]
    billed: bool,
    /// Ask the providers for the bill again, also when a new enough one is kept
    #[arg(long, requires = "billed")]
    refresh: bool,
    /// Ask without a question before, also where a provider charges for it
    #[arg(long, requires = "billed")]
    yes: bool,
    /// Ask the providers what costs money although no server runs, such as disks, snapshots and addresses
    #[arg(long, conflicts_with = "month")]
    still_billing: bool,
}

pub(crate) fn run(asked: &Cost, output: Output) -> Result<(), Refusal> {
    if let (Some(id), Some(amount)) = (&asked.id, asked.dollars) {
        return said::say(id, amount, output);
    }
    if asked.not_known {
        return said::list(output);
    }
    let home = Home::open()?;
    let config = Config::read(&home.config(), PROVIDERS.names)?;
    if asked.billed {
        return billed(asked, &home, &config, output);
    }
    if asked.still_billing {
        let only = asked.account.as_deref();
        return output.answer(&money::still_billing(
            PROVIDERS, &home, &config, only, LIMIT,
        )?);
    }
    let (month, since) = (asked.month, asked.since);
    output.answer(&money::report(
        PROVIDERS,
        &home,
        &config,
        hours_seen,
        |now, zone| {
            let (from, to) = report::times(month, since, now, zone)?;
            Ok(anyrig_money::Ask {
                from,
                to,
                by: asked.by.clone(),
                sort: Sort::Cost,
                top: None,
                project: None,
                account: asked.account.clone(),
            })
        },
    )?)
}

/// Shows what is kept when that is new enough. Before a question that costs money it says how much, and only a yes
/// goes on. A program has to say it too: one that asks for JSON again and again would pay each time.
fn billed(asked: &Cost, home: &Home, config: &Config, output: Output) -> Result<(), Refusal> {
    let whose = Whose {
        month: asked.month,
        account: asked.account.clone(),
    };
    let bills = |how| money::bills(PROVIDERS, home, config, &whose, how, TO_THE_END);
    let kept = bills(None)?;
    let (how, agreed) = if asked.refresh {
        (How::Again, kept.next_question)
    } else {
        (How::IfOld, kept.due_question)
    };
    let can_tell = |one: &&Comparison| one.question_cost.is_some();
    let mut able = kept.accounts.iter().filter(can_tell);
    if !able.any(|one| asked.refresh || !one.is_fresh) {
        return told(kept, output);
    }
    if agreed > Usd::ZERO && !asked.yes {
        let is_person = Consent::of(false, output) == Ok(Consent::Ask);
        if !is_person {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "The providers charge up to {} for this question",
                    cost(agreed)
                ),
                "Add --yes to ask them all the same. Without --billed nobody is asked",
            ));
        }
        output.print(&format!(
            "The providers charge up to {} for this question. The answer is kept, and shown for a day.",
            cost(agreed)
        ));
        Consent::Ask.ask("Ask them?", "nobody was asked")?;
    }
    told(bills(Some(Asked { how, agreed }))?, output)
}

/// When no account has a bill to show, the reason of the first one is the answer.
fn told(bills: Bills, output: Output) -> Result<(), Refusal> {
    let is_silent = |one: &Comparison| one.read_at.is_none() && one.problem.is_some();
    if bills.accounts.iter().all(is_silent)
        && let Some(why) = bills.accounts.iter().find_map(|one| one.problem.clone())
    {
        return Err(why);
    }
    output.answer(&bills)
}

fn net(amount: Option<Net>) -> String {
    amount.map_or_else(|| "-".to_owned(), Net::text)
}

impl Answer for Bills {
    fn text(&self) -> String {
        let columns = [
            ("Account", false),
            ("Month", false),
            ("anyrig's count", true),
            ("The bill", true),
            ("Difference", true),
            ("State", false),
        ];
        let rows = self.accounts.iter().map(|one| {
            let at_least = if one.at_least { "at least " } else { "" };
            [
                one.account.clone(),
                self.month.to_string(),
                format!("{at_least}{}", cost(one.counted)),
                net(one.billed),
                one.difference.map_or_else(|| "-".to_owned(), Net::signed),
                one.word.clone(),
            ]
        });
        let mut text = table(columns, &rows.collect::<Vec<_>>());
        for one in &self.accounts {
            text += &under(one);
        }
        if self.asked_for > Usd::ZERO {
            text += &format!(
                "\nAsking for bills has cost up to {} this month.\n",
                cost(self.asked_for)
            );
        }
        text
    }
}

/// What explains the row of one account.
fn under(one: &Comparison) -> String {
    let mut text = format!(
        "\n{}: {}.\n",
        clean(&one.account),
        clean(one.says.trim_end_matches('.'))
    );
    if let Some(fix) = &one.fix {
        text += &format!("  To fix it: {}\n", clean(fix));
    }
    for gap in &one.gaps {
        text += &format!(
            "  {:>10}  {}. {}\n",
            gap.amount.signed(),
            gap.title,
            gap.says
        );
    }
    if let Some(other) = one.not_told.filter(|other| *other > Usd::ZERO) {
        text += &format!("  {:>10}  Not explained, no tag. {NOT_TOLD}\n", cost(other));
    }
    if let Some(other) = one.not_ours.filter(|other| *other > Usd::ZERO) {
        text += &format!(
            "  {:>10}  Not started by anyrig here. It is in no other number.\n",
            cost(other)
        );
    }
    if one.billed.is_none()
        && let Some(whole) = one.whole
    {
        text += &format!("  {:>10}  The bill of the whole account.\n", whole.text());
    }
    if let Some(at) = one.read_at {
        let until = one.counted_until.map_or_else(
            || "It does not say until when it counted".to_owned(),
            |until| {
                format!(
                    "It had counted until {}",
                    until.strftime("%-d %b %Y, %H:%M UTC")
                )
            },
        );
        text += &format!(
            "  The provider said so on {}. {until}. Its month is cut in {}.\n",
            at.strftime("%-d %b %Y, %H:%M UTC"),
            one.zone
        );
    }
    if let Some(why) = one.problem.as_ref().filter(|_| one.read_at.is_some()) {
        text += &format!(
            "  Asking again failed, so this is the older answer. {}. To fix it: {}\n",
            clean(why.message.trim_end_matches('.')),
            clean(&why.fix)
        );
    }
    text
}

impl Answer for StillBilling {
    fn text(&self) -> String {
        let mut text = if self.things.is_empty() {
            "Nothing beside servers was seen that costs money.\n".to_owned()
        } else {
            let columns = [
                ("What", false),
                ("Name", false),
                ("Account", false),
                ("Region", false),
                ("Size", true),
                ("Per hour", true),
                ("Per month", true),
                ("Whose", false),
                ("Provider's ID", false),
            ];
            let rows = self.things.iter().map(|one| {
                let at_most = if one.at_most { "at most " } else { "" };
                let known = |amount: Option<String>| {
                    amount.map_or_else(|| "not known".to_owned(), |its| format!("{at_most}{its}"))
                };
                [
                    one.kind.clone(),
                    one.name.clone().unwrap_or_else(|| "-".to_owned()),
                    one.account.clone(),
                    one.region.clone(),
                    one.size.clone().unwrap_or_else(|| "-".to_owned()),
                    known(one.per_hour.map(price)),
                    known(one.per_month.map(cost)),
                    one.whose.clone(),
                    one.id.clone().unwrap_or_else(|| "not known".to_owned()),
                ]
            });
            table(columns, &rows.collect::<Vec<_>>())
        };
        let at_least = if self.at_least { "at least " } else { "" };
        text += &format!(
            "\nAll together: {at_least}{} an hour, {at_least}{} a month.\n",
            self.per_hour,
            cost(self.per_month)
        );
        if self.not_priced > 0 {
            text += &format!(
                "Without a known price, and not in the sum: {}.\n",
                self.not_priced
            );
        }
        for one in &self.looked_in {
            text += &format!("Looked in {}, and in no other region there.\n", clean(one));
        }
        for one in &self.not_seen {
            text += &format!(
                "Not seen, so there may be more: {}. {}. To fix it: {}\n",
                clean(&one.what),
                clean(one.why.message.trim_end_matches('.')),
                clean(&one.why.fix)
            );
        }
        for why in &self.problems {
            text += &format!(
                "{}. To fix it: {}\n",
                clean(why.message.trim_end_matches('.')),
                clean(&why.fix)
            );
        }
        text
    }
}
