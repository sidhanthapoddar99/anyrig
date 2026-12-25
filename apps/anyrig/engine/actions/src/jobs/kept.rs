//! What a screen asks for about buckets, snapshots and images: a quote first, and then the work with exactly what the
//! person saw in it.

mod work;

use anyrig_storage::latest;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{GIB, UseFor, What},
    money::Usd,
    words::clean,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Asked, Fact, Job, Jobs, Kind, Step, handle::Handle};
use crate::{
    Engine, find,
    kept::{
        dates, find as kept_find,
        given::Until,
        make::{Kept, WantedBucket, WantedSnapshot},
        registry::{self, Registry},
        remove::{Removal, typed},
    },
    run,
};

/// One thing to do.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "act", rename_all = "kebab-case", deny_unknown_fields)]
pub enum KeptAct {
    MakeBucket {
        name: String,
        /// The account's name in the config. Nothing takes the default one.
        account: Option<String>,
        region: Option<String>,
        use_for: UseFor,
        days: u32,
        /// The most that will lie in it.
        most_gib: u32,
    },
    MakeSnapshot {
        server: RecordId,
        name: String,
        days: u32,
    },
    /// Moves the date to so many days from now.
    Keep {
        what: What,
        id: RecordId,
        days: u32,
    },
    Delete {
        what: What,
        id: RecordId,
    },
}

/// What the act would do. The act has to carry `seen` again, so that it is refused when it is no longer true.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct KeptQuote {
    pub facts: Vec<Fact>,
    pub seen: Seen,
    /// What has to be typed before anything is deleted.
    pub word: Option<String>,
}

/// What a person saw when they agreed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Seen {
    pub per_month: Usd,
    /// The files in a bucket that is deleted.
    pub files: u64,
    /// The new date. Asking again moves it no further.
    #[schemars(with = "Option<String>")]
    pub date: Option<Timestamp>,
}

impl KeptAct {
    const fn kind(&self) -> Kind {
        match self {
            Self::Delete { .. } => Kind::Delete,
            _ => Kind::Keep,
        }
    }

    fn step(&self) -> &'static str {
        match self {
            Self::MakeBucket { .. } => "Make the bucket, and check that nobody else can read it",
            Self::MakeSnapshot { .. } => "Ask the provider for a copy of the disk",
            Self::Keep { .. } => "Write down the new date, and check the caps",
            Self::Delete { .. } => "Delete it, and wait until the provider says that it is gone",
        }
    }

    fn title(&self) -> String {
        match self {
            Self::MakeBucket { name, .. } | Self::MakeSnapshot { name, .. } => {
                format!("Making {}", clean(name))
            }
            Self::Keep { what, id, .. } => format!("Moving the date of {} {id}", what.word()),
            Self::Delete { what, id } => format!("Deleting {} {id}", what.word()),
        }
    }
}

fn days(engine: &Engine, days: u32) -> Result<Timestamp, Refusal> {
    let date = Until::Days(days.max(1)).moment(engine.now())?;
    // The form offers whole days, and the last one that is allowed must not fail by a second.
    Ok(date.min(latest(&engine.config, engine.now())))
}

impl Jobs {
    fn engine(&self) -> Result<Engine, Refusal> {
        Engine::open(self.0.providers, self.0.home.clone(), self.0.config()?)
    }

    /// What this would do and cost. It changes nothing.
    pub fn quote_kept(&self, act: &KeptAct) -> Result<KeptQuote, Refusal> {
        let engine = self.engine()?;
        run(async {
            let making = |quote: Kept| KeptQuote {
                seen: Seen {
                    per_month: quote.per_month,
                    files: 0,
                    date: Some(quote.delete_on),
                },
                facts: Fact::all(quote.facts()),
                word: None,
            };
            match act {
                KeptAct::MakeBucket { .. } => {
                    let (account, ask) = bucket(act)?.ask(&engine)?;
                    let login = &engine.config.accounts[&account];
                    let provider = engine.provider(&login.provider, &login.profile)?;
                    let quote = engine.keeping(&*provider).quote(&ask).await?;
                    Ok(making(Kept::planned(quote, &engine)?))
                }
                KeptAct::MakeSnapshot { server, .. } => {
                    let server = find::one(&engine, server.as_str())?.on_record(&engine)?;
                    let its = &server.account;
                    let provider = engine.provider(&its.provider, &its.profile)?;
                    let ask = snapshot(act).ask(&engine, &*provider, &server).await?;
                    let quote = engine.keeping(&*provider).quote(&ask).await?;
                    Ok(making(Kept::planned(quote, &engine)?))
                }
                KeptAct::Keep {
                    what,
                    id,
                    days: many,
                } => {
                    let record = kept_find::one(&engine, *what, id.as_str())?.on_record()?;
                    let now = Kept::done(record, Vec::new(), &engine)?;
                    let date = days(&engine, *many)?;
                    let mut facts = now.facts();
                    facts.push(("New date", engine.view().when(date)));
                    Ok(KeptQuote {
                        facts: Fact::all(facts),
                        seen: Seen {
                            per_month: now.per_month,
                            files: 0,
                            date: Some(date),
                        },
                        word: None,
                    })
                }
                KeptAct::Delete { what, id } => {
                    let found = kept_find::one(&engine, *what, id.as_str())?;
                    let removal = Removal::of(&engine, &found).await?;
                    Ok(KeptQuote {
                        facts: Fact::all(removal.facts()),
                        seen: Seen {
                            per_month: removal.per_month.unwrap_or(Usd::ZERO),
                            files: removal.files.unwrap_or(0),
                            date: None,
                        },
                        word: Some(removal.name.unwrap_or_else(|| id.to_string())),
                    })
                }
            }
        })
    }

    /// Does it. `what_was_typed` is only for a deletion: a screen takes the whole name for that.
    pub fn kept(
        &self,
        key: &str,
        act: &KeptAct,
        seen: &Seen,
        what_was_typed: &str,
    ) -> Result<Job, Refusal> {
        let asked = Asked::Kept {
            act: Box::new(act.clone()),
            seen: seen.clone(),
        };
        if let Some(job) = self.again(key, &asked)? {
            return Ok(job);
        }
        if let KeptAct::Delete { what, id } = act {
            let name = kept_find::one(&self.engine()?, *what, id.as_str())?.name;
            typed(name.as_deref().unwrap_or(id.as_str()), what_was_typed)?;
        }
        let steps = vec![Step::to_do(act.step())];
        let (its, seen) = (act.clone(), seen.clone());
        let work = move |handle: &Handle| work::work(handle, &its, &seen);
        self.begin(key, asked, act.kind(), act.title(), steps, work)
    }

    /// Deletes what is past its date, and finishes what stopped halfway. A service that stays open does it from time to
    /// time.
    pub fn settle_kept(&self) -> Result<(), Refusal> {
        let engine = self.engine()?;
        run(dates::settle(&engine))
    }

    /// What lies in the container registries of the accounts.
    pub fn registries(&self) -> Result<Vec<Registry>, Refusal> {
        let engine = self.engine()?;
        run(registry::list(&engine, None))
    }
}

fn bucket(act: &KeptAct) -> Result<WantedBucket, Refusal> {
    let KeptAct::MakeBucket {
        name,
        account,
        region,
        use_for,
        days: many,
        most_gib,
    } = act
    else {
        return Err(Refusal::internal("This is no making of a bucket"));
    };
    let name = crate::given::name(name).map_err(|why| {
        Refusal::new(
            Cause::Usage,
            format!("The name cannot be used: {why}"),
            "Give another name",
        )
    })?;
    let most = u64::from(*most_gib).max(1) * GIB;
    Ok(WantedBucket {
        name,
        account: account.clone(),
        region: region.clone(),
        use_for: *use_for,
        most: Some(most),
        until: Some(Until::Days((*many).max(1))),
        project: None,
        labels: Vec::new(),
    })
}

fn snapshot(act: &KeptAct) -> WantedSnapshot {
    match act {
        KeptAct::MakeSnapshot { name, days, .. } => WantedSnapshot {
            name: Some(name.trim().to_owned()).filter(|name| !name.is_empty()),
            most: None,
            until: Some(Until::Days((*days).max(1))),
        },
        _ => WantedSnapshot::default(),
    }
}

/// What is true of such work when the program ends in the middle of it.
pub(super) fn cut_off() -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "Something was just being made or deleted at a provider, and it may cost money",
        "See it with: anyrig status. The next start of anyrig finishes it",
    )
}
