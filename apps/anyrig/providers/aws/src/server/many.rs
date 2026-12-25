//! Many servers with one question, so that a screen that shows them all does not use up what AWS allows.

use anyrig_provider_contract::{Failure, FailureKind, Machine};

use super::{Id, Known, Server, servers};
use crate::{
    call::{Caller, param},
    refused::{Refused, unreadable},
};

/// How many servers one question names. AWS takes more, and advises against many.
const AT_ONCE: usize = 100;

impl Caller {
    /// These servers, while they run or could run again, in as few questions as AWS allows. It refuses a whole
    /// question when it does not know one of them, and then each is asked for alone.
    pub(crate) async fn look_many(
        &self,
        region: &str,
        ids: &[String],
    ) -> Result<Vec<Machine>, Refused> {
        let mut wanted = Vec::new();
        for id in ids {
            let id = Id::read(id)?;
            if id.region != region {
                let why = format!(
                    "{} is in {}, and asked was {region}",
                    id.instance, id.region
                );
                return Err(Failure::new(FailureKind::WrongRegion, why).into());
            }
            wanted.push(id);
        }
        wanted.sort_unstable_by_key(|id| id.instance);
        wanted.dedup_by_key(|id| id.instance);
        let mut found = Vec::new();
        for some in wanted.chunks(AT_ONCE) {
            let params = (1..).zip(some);
            let params = params.map(|(i, id)| param(format!("InstanceId.{i}"), id.instance));
            let asked = self.all(region, "DescribeInstances", params.collect(), servers);
            match asked.await {
                Ok(all) => {
                    let is_other = |one: &Server| some.iter().all(|id| id.instance != one.instance);
                    if all.iter().any(is_other) {
                        let why = "it is about another server";
                        return Err(unreadable("DescribeInstances", why));
                    }
                    found.extend(all);
                }
                Err(no) if no.code == "InvalidInstanceID.NotFound" => {
                    for id in some {
                        if let Known::Server(one) = self.server(*id).await? {
                            found.push(*one);
                        }
                    }
                }
                Err(other) => return Err(other),
            }
        }
        found.retain(Server::is_there);
        Ok(found.iter().map(|server| server.machine(region)).collect())
    }
}
