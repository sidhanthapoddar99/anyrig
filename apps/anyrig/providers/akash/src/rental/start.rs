//! One start, step by step, and what is cleaned up when a step fails.
//!
//! From the first change on a deployment holds money, also without a lease. Nothing above this crate knows such
//! a half-made one, so it is closed here again, and that it is closed is proved.

use std::path::Path;

use anyrig_base::steps;
use anyrig_provider_contract::{Failure, FailureKind, Machine, Order};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::json;

use crate::{
    console::{
        call::Caller,
        paths,
        refused::{Refused, unreadable},
    },
    rental::{
        check::Plan,
        limit::latest_lease,
        sdl::{SEALED, definition},
    },
    seen::{
        deployment::{ACTIVE, Deployment},
        ids::Dseq,
        name::Name,
    },
};

/// How often something new is asked for until it shows, and how often a close is tried.
const LOOKS: u32 = 5;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Made {
    dseq: Dseq,
    sign_tx: Signed,
}

#[derive(Deserialize)]
struct Signed {
    code: i64,
}

impl Caller {
    pub(crate) async fn start_server(
        &self,
        folder: &Path,
        order: &Order,
    ) -> Result<Machine, Failure> {
        let plan = self.plan(folder, order).await;
        let plan = plan.map_err(|all| not_asked(first(all)))?;
        let latest = latest_lease(order.end, plan.hours);
        tokio::try_join!(self.can_pay(plan.most), self.blocks_are_slow_enough(folder))
            .map_err(not_asked)?;
        let name = Name::new(&order.tag, order.end, order.project.as_deref());
        let document = definition(&plan.rig, &order.region, plan.amount, &order.keys);
        // Without the limit the Console would pay it for as long as the account has credits.
        let body = json!({ "data": {
            "definition": document,
            "name": name.text(),
            "secretEnv": [SEALED],
            "runtimeLimitHours": plan.hours,
        } });
        steps::reached("akash.ready");
        // When this answer is lost, the engine looks for the tag.
        let made: Made = self.change("POST", paths::DEPLOYMENTS, Some(&body)).await?;
        steps::reached("akash.created");
        match self.finish(&made, &plan, &name, latest).await {
            Ok(machine) => Ok(machine),
            Err(why) => Err(self.abandon(&made.dseq, why).await),
        }
    }

    async fn finish(
        &self,
        made: &Made,
        plan: &Plan,
        name: &Name,
        latest: Timestamp,
    ) -> Result<Machine, Failure> {
        if made.sign_tx.code != 0 {
            let why = format!("the network answered the start with {}", made.sign_tx.code);
            return Err(unreadable("a start", why));
        }
        self.holds(&made.dseq, plan, name).await?;
        let provider = self.lease(&made.dseq, plan.amount, latest).await?;
        let there = self.deployment(&made.dseq).await?;
        steps::reached("akash.read-back");
        let mut live = there.leases.iter().filter(|lease| lease.is_live());
        let (Some(lease), None) = (live.next(), live.next()) else {
            return Err(unreadable("a new lease", "there is not exactly one"));
        };
        if lease.state != ACTIVE || lease.id.provider != provider {
            let why = format!("it is {:?} with {}", lease.state, lease.id.provider);
            return Err(unreadable("a new lease", why));
        }
        let price = lease.per_hour()?;
        if price > plan.price {
            return Err(Failure::new(
                FailureKind::NoCapacity,
                format!(
                    "The lease costs {price} an hour, and at most {} was agreed",
                    plan.price
                ),
            ));
        }
        self.machine(&there).await
    }

    /// Whether the deployment has the name by which it can be found again, and the limit that ends it. It is
    /// asked before a lease costs anything.
    async fn holds(&self, dseq: &Dseq, plan: &Plan, name: &Name) -> Result<(), Failure> {
        let there = self.new_deployment(dseq).await?;
        if there.mark()?.as_ref() != Some(name) {
            return Err(unreadable(
                "a start",
                "the deployment does not have its name",
            ));
        }
        let limit = self.limit(dseq).await?;
        if limit.runtime_limit_hours == Some(plan.hours) {
            Ok(())
        } else {
            let why = format!(
                "the deployment does not end after {} hours, but after {:?}",
                plan.hours, limit.runtime_limit_hours
            );
            Err(unreadable("a start", why))
        }
    }

    /// A deployment that was made a moment ago may not show at once.
    async fn new_deployment(&self, dseq: &Dseq) -> Result<Deployment, Refused> {
        for _ in 1..LOOKS {
            match self.deployment(dseq).await {
                Err(why) if why.status == Some(404) => self.rest(2).await,
                other => return other,
            }
        }
        self.deployment(dseq).await
    }

    /// Closes a deployment whose start failed. Only when the network says that it is closed does the failure
    /// say that nothing runs.
    async fn abandon(&self, dseq: &Dseq, why: Failure) -> Failure {
        for attempt in 0..LOOKS {
            if attempt > 0 {
                self.rest(6).await;
            }
            // Whatever comes of it, only what is read back counts.
            let _ = self.close(dseq).await;
            steps::reached("akash.abandoned");
            if let Ok(now) = self.deployment(dseq).await
                && now.is_over()
            {
                let why = nothing_runs(why);
                // A lease bills from its first block on, also one that was closed again at once.
                return if now.leases.is_empty() {
                    why
                } else {
                    why.after_it_ran()
                };
            }
        }
        Failure::new(
            FailureKind::NoAnswer,
            format!("Deployment {dseq} on Akash may still run and cost money: {why}"),
        )
        .with_fix(
            "Close it at console.akash.network. Its money stays reserved, and anyrig looks for it again on its \
             next run",
        )
    }
}

/// The same failure with a kind that does not say that a server may run. Only for one that came before
/// anything was asked for, or once the network has said that all of it is closed.
fn not_asked(why: Failure) -> Failure {
    let kind = match why.kind {
        FailureKind::NoAnswer => FailureKind::Unreachable,
        other => other,
    };
    Failure {
        kind,
        fix: why.fix.or_else(|| Some("Try again".to_owned())),
        ..why
    }
}

fn nothing_runs(why: Failure) -> Failure {
    let why = not_asked(why);
    let message = format!("{why}. The deployment was closed again, and nothing runs");
    Failure { message, ..why }
}

/// A start gives one reason. All of them come with a try that starts nothing.
fn first(all: Vec<Failure>) -> Failure {
    let mut all = all.into_iter();
    all.next()
        .unwrap_or_else(|| unreadable("a start", "it was refused without a reason"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_deployment_that_is_closed_for_certain_is_said_not_to_run() {
        for kind in FailureKind::ALL {
            let failure = nothing_runs(Failure::new(kind, "why"));
            assert!(!failure.may_have_happened(), "{kind:?}");
            assert!(failure.fix.is_some());
        }
    }
}
