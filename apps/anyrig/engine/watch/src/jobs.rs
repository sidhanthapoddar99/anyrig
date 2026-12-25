//! The background jobs: carrying them on while no terminal does.
//!
//! It stands behind the look at the servers. So an end that is due is never kept waiting by a job, and a job that needs
//! another server finds out first which of them are gone.

use std::sync::Arc;

use anyrig_actions::{Engine, Providers, run};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_jobs::{Due, Job, Jobs, Tending};
use anyrig_types::{cause::Refusal, words::count};

/// What came of looking at the open jobs.
pub(crate) struct Tended {
    pub(crate) jobs: Vec<Job>,
    pub(crate) due: Vec<Due>,
}

/// Looks at every open job, brings here what it printed, and does what follows from how it stands.
pub(crate) fn tend(
    providers: Providers,
    home: &Home,
    asked: &Arc<Asked>,
) -> Result<Tended, Refusal> {
    // This service runs already, and it may have been told to stop meanwhile.
    let providers = Providers {
        wake: |_| {},
        ..providers
    };
    let engine = Engine::to_look(providers, home.clone())?;
    let jobs = Jobs::of(&engine);
    let looked = run(jobs.tend_all(Tending::default(), asked))?;
    Ok(Tended {
        jobs: looked,
        due: jobs.due()?,
    })
}

impl Tended {
    /// One line for each job that is over now, or that goes on on another server, because that one costs money and
    /// nobody was there. A job stands there by its ID, because the words of a command can hold a secret.
    pub(crate) fn news(&self) -> Vec<String> {
        let news = self.jobs.iter().filter_map(|job| {
            if job.state.is_over() {
                return Some(format!("Job {} is {}", job.id, job.state.word()));
            }
            let had = job.servers().count().saturating_sub(1);
            let server = job.server.as_ref().filter(|_| had > 0)?;
            let had = count(had, "earlier one");
            Some(format!(
                "Job {} goes on on server {server}, after {had}",
                job.id
            ))
        });
        news.collect()
    }

    /// What kept it from looking at a job, one line each.
    pub(crate) fn problems(&self) -> Vec<String> {
        let its = self.jobs.iter().filter_map(|job| {
            let why = job.problem.as_ref()?;
            Some(format!("Job {}: {}", job.id, why.message))
        });
        its.collect()
    }

    pub(crate) fn says(&self) -> String {
        match (self.problems().first(), self.due.len()) {
            (Some(problem), _) => problem.clone(),
            (None, 0) => "No job was open".to_owned(),
            (None, open) => format!("{} open", count(open, "job")),
        }
    }
}
