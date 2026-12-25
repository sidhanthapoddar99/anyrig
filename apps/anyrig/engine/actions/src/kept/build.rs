//! Building an image from the person's own recipe: a normal server runs `setup.sh`, its disk is kept, and it is ended.
//! Then a second server from the new image has to work before the image counts as tried.
//!
//! Both servers go through the lifecycle like any other, with their caps and their proved end. So a build that is
//! killed in the middle leaves nothing that the next run does not settle.

mod says;

use std::{collections::BTreeMap, ffi::OsString, sync::Arc};

use anyrig_access::{Ends, Host, Picked, Progress, Target, Wanted};
use anyrig_base::stop::Asked;
use anyrig_config::OwnImage;
use anyrig_lifecycle::{Lifecycle, Request, SHORTEST};
use anyrig_provider_contract::Provider;
use anyrig_storage::{Ask, SETUP, by_default, recipe_hash};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{Built, What},
    money::Usd,
    record::Record,
    server::Capacity,
    words::clean,
};
use jiff::SignedDuration;
use schemars::JsonSchema;
use serde::Serialize;

use super::{
    given::Until,
    make::{Kept, of_disk, place},
};
use crate::{CapLeft, Engine, Settled, project};

/// The provider can take hours for a large disk. The server that is kept costs money meanwhile, so the wait ends
/// before its time does.
const READY: SignedDuration = SignedDuration::from_mins(50);

/// Runs the recipe as root. Some images let their user in as root already.
const AS_ROOT: &str =
    "[ \"$(id -u)\" = 0 ] && exec sh ./\"$1\"\nexec sudo -n sh -c 'exec sh ./\"$1\"' sh \"$1\"";

/// Takes away what anyrig put on the server for the build. What the recipe itself leaves behind is for the recipe to
/// clean: a program must not empty the system's folders by a list of its own, because on a wrong computer that list is
/// a disaster.
const CLEAN: &str = "f=$PWD; cd / && rm -rf -- \"$f\" && rm -f -- \"$HOME/.bash_history\"";

/// One image of the person's list that is about to be built.
pub struct Build<'a> {
    pub name: &'a str,
    pub own: &'a OwnImage,
    pub account: String,
    pub region: String,
    pub recipe: String,
    pub until: Option<Until>,
    /// The most that the server's disk can be, when the provider does not say it.
    pub most: Option<u64>,
    /// Whether a server from the new image has to work before this is done.
    pub tries: bool,
}

/// What a build would do and cost.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BuildPlan {
    pub name: String,
    pub provider: String,
    pub account: String,
    pub region: String,
    pub server_type: String,
    /// The SHA-256 of the recipe's folder.
    pub recipe: String,
    /// The most that the servers of the build can cost: the one that builds, and the one that tries.
    pub servers_cost_at_most: Usd,
    /// What the image costs for each GiB of the server's disk and month.
    pub per_gib_month: Usd,
    pub tries: bool,
    pub caps: Vec<CapLeft>,
}

/// A new image.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BuiltImage {
    pub image: Kept,
    pub is_tried: bool,
    /// How long the recipe ran, in seconds. A start from the image saves that much.
    pub setup_seconds: u64,
    /// The older images of the same name that were deleted, because this one takes their place.
    pub replaced: Vec<RecordId>,
    pub settled: Vec<Settled>,
}

/// What the recipe's folder is now, as an image remembers it.
pub fn recipe_of(own: &OwnImage) -> Result<String, Refusal> {
    recipe_hash(&own.recipe)
}

impl<'a> Build<'a> {
    pub fn of(engine: &'a Engine, name: &'a str) -> Result<Self, Refusal> {
        let own = engine.config.images.get(name).ok_or_else(|| {
            Refusal::new(
                Cause::NoImage,
                format!("config.toml has no image called {}", clean(name)),
                format!(
                    "Add a table [images.{}] with recipe and type. The recipe is a folder with {SETUP}",
                    clean(name)
                ),
            )
        })?;
        let (account, region) = place(&engine.config, own.account.clone(), own.region.clone())?;
        Ok(Self {
            name,
            own,
            account,
            region,
            recipe: recipe_hash(&own.recipe)?,
            until: None,
            most: None,
            tries: true,
        })
    }

    pub fn provider(&self, engine: &Engine) -> Result<Box<dyn Provider>, Refusal> {
        let login = &engine.config.accounts[&self.account];
        engine.provider(&login.provider, &login.profile)
    }

    /// The server that builds, or the one that tries. Both belong to the project whose file is in force, so its caps
    /// hold for them, and the image that comes of them belongs to it too.
    fn request(&self, engine: &Engine, from: Option<RecordId>) -> Result<Request, Refusal> {
        let config = &engine.config;
        let what = if from.is_some() { "try" } else { "build" };
        Ok(Request {
            name: format!("{what}-{}", self.name),
            description: format!("anyrig {what}s the image {}", self.name),
            project: project::name(config, None).map_err(|wrong| wrong.refusal)?,
            labels: project::labels(config, BTreeMap::new()).map_err(|wrong| wrong.refusal)?,
            profile: config.accounts[&self.account].profile.clone(),
            server_type: self.own.server_type.clone(),
            region: self.region.clone(),
            capacity: Capacity::OnDemand,
            time: SHORTEST,
            traffic_out_gib: None,
            sends: None,
            max_usd: None,
            key: None,
            job: None,
            room: None,
            from,
            shared: None,
            most_per_hour: None,
            place: None,
        })
    }

    /// What it would do and cost. It writes nothing.
    pub async fn plan(
        &self,
        engine: &Engine,
        provider: &dyn Provider,
    ) -> Result<BuildPlan, Refusal> {
        let per_gib_month = engine
            .keeping(provider)
            .price(What::Image, &self.region)
            .await?;
        let quote = engine
            .life(provider)
            .quote(&self.request(engine, None)?)
            .await?;
        let one = quote.most.ok_or_else(|| {
            Refusal::new(
                Cause::CannotTell,
                "Nobody knows what the server that builds can cost at most",
                "Look at its price first: anyrig up --dry-run",
            )
        })?;
        let servers = if self.tries { 2 } else { 1 };
        let all = one.micros().checked_mul(servers).map(Usd::from_micros);
        Ok(BuildPlan {
            name: self.name.to_owned(),
            provider: provider.name().to_owned(),
            account: self.account.clone(),
            region: self.region.clone(),
            server_type: self.own.server_type.clone(),
            recipe: self.recipe.clone(),
            servers_cost_at_most: all.ok_or_else(|| Refusal::internal("A cost is too large"))?,
            per_gib_month,
            tries: self.tries,
            caps: quote.rooms.into_iter().map(CapLeft::from).collect(),
        })
    }

    /// Builds it. `say` tells how far it is.
    pub async fn run(
        &self,
        engine: &Engine,
        provider: &dyn Provider,
        asked: &Asked,
        say: &(dyn Fn(&str) + Sync),
    ) -> Result<BuiltImage, Refusal> {
        let settled = engine.look_first(engine.login(&self.account)).await?;
        let life = engine.life(provider);
        say("starting the server that builds");
        let server = life.start(&self.request(engine, None)?).await?.record;
        let made = self.on_server(engine, provider, &server, asked, say).await;
        say("ending the server that built");
        let (image, seconds) = and_end(&life, &server.id, made).await?;
        let keeping = engine.keeping(provider);
        let mut image = image;
        if self.tries {
            // It never counts as built like this, because a refresh would delete the old image for it.
            if asked.times() > 0 {
                let stopped = Refusal::new(
                    Cause::Stopped,
                    "It was told to stop before the try",
                    format!("Build it again: anyrig image build {}", self.name),
                );
                return Err(self.not_tried(&image, stopped));
            }
            say("starting a server from the new image, to try it");
            let tried = life
                .start(&self.request(engine, Some(image.id.clone()))?)
                .await;
            let server = tried.map_err(|why| self.not_tried(&image, why))?.record;
            let checked = self.check(&engine.host(&server), asked).await;
            say("ending the server that tried");
            and_end(&life, &server.id, checked)
                .await
                .map_err(|why| self.not_tried(&image, why))?;
            image = keeping.is_tried(&image.id)?;
        }
        Ok(BuiltImage {
            is_tried: image
                .kept()
                .is_some_and(|kept| kept.built.as_ref().is_some_and(|built| built.is_tried)),
            image: Kept::done(image, Vec::new(), engine)?,
            setup_seconds: seconds,
            replaced: Vec::new(),
            settled,
        })
    }

    fn not_tried(&self, image: &Record, why: Refusal) -> Refusal {
        Refusal::new(
            why.cause,
            format!(
                "Image {} was made, and no server from it has worked: {}",
                image.id, why.message
            ),
            format!(
                "{}. Or delete the image: anyrig image rm {}",
                why.fix.trim_end_matches('.'),
                image.id
            ),
        )
    }

    /// Everything on the server that builds: the recipe, its check, and the copy of the disk.
    async fn on_server(
        &self,
        engine: &Engine,
        provider: &dyn Provider,
        server: &Record,
        asked: &Asked,
        say: &(dyn Fn(&str) + Sync),
    ) -> Result<(Record, u64), Refusal> {
        let host = engine.host(server);
        say("copying the recipe to it");
        let picked = Picked::of(&self.own.recipe)?;
        let progress = Arc::new(Progress::default());
        host.push(&picked, Target::default(), &progress, asked)
            .await?;
        // The recipe may have been changed since it was read, and then the image would lie about it.
        if recipe_hash(&self.own.recipe)? != self.recipe {
            return Err(Refusal::new(
                Cause::Busy,
                "The recipe was changed while it was copied",
                "Build again when nobody writes to its folder",
            ));
        }
        say("running setup.sh as root");
        let began = engine.now();
        run(&host, AS_ROOT, &[SETUP], "setup.sh", asked).await?;
        let seconds = engine
            .now()
            .duration_since(began)
            .as_secs()
            .max(0)
            .unsigned_abs();
        self.check(&host, asked).await?;
        run(&host, CLEAN, &[], "taking the recipe away", asked).await?;
        let now = engine.now();
        let delete_on = match (self.until, self.own.keep_days) {
            (Some(until), _) => until.moment(now)?,
            (None, Some(days)) => Until::Days(days).moment(now)?,
            (None, None) => by_default(What::Image, None, &engine.config, now),
        };
        let ask = Ask {
            what: What::Image,
            name: self.name.to_owned(),
            built: Some(Built {
                list_name: self.name.to_owned(),
                recipe: self.recipe.clone(),
                is_tried: false,
                needs_try: self.tries,
                setup_seconds: Some(seconds),
            }),
            ..of_disk(provider, server, self.most, delete_on).await?
        };
        say("keeping its disk as an image. This can take a while");
        let keeping = engine.keeping(provider);
        let image = keeping.make(&ask, None).await?;
        let image = tokio::select! {
            image = keeping.wait_until_ready(&image.id, READY) => image?,
            () = asked.reaches(1) => return Err(Refusal::new(
                Cause::Stopped,
                format!("It was told to stop. The provider goes on with image {}", image.id),
                format!("Delete it: anyrig image rm {}", image.id),
            )),
        };
        Ok((image, seconds))
    }

    /// The person's own command that says whether everything is in place.
    async fn check(&self, host: &Host<'_>, asked: &Asked) -> Result<(), Refusal> {
        match &self.own.check {
            Some(check) => run(host, check, &[], "the check of the image", asked).await,
            None => Ok(()),
        }
    }

    /// Deletes the images of the same name that this one replaces. When one cannot be deleted, both stay with their
    /// dates.
    pub async fn replace_old(
        &self,
        engine: &Engine,
        provider: &dyn Provider,
        built: &mut BuiltImage,
    ) -> Result<(), Refusal> {
        let keeping = engine.keeping(provider);
        for old in keeping.built(self.name)? {
            let is_same_place = old.account.provider == provider.name()
                && old.kept().is_some_and(|kept| kept.region == self.region);
            if Some(&old.id) == built.image.id.as_ref() || !is_same_place {
                continue;
            }
            keeping.delete(&old.id, None).await?;
            built.replaced.push(old.id);
        }
        Ok(())
    }
}

/// Runs one shell line on the server in the folder of the recipe. Its output is kept here like that of any command.
async fn run(
    host: &Host<'_>,
    line: &str,
    words: &[&str],
    what: &str,
    asked: &Asked,
) -> Result<(), Refusal> {
    let mut command: Vec<OsString> = ["sh", "-c", line, "sh"].map(OsString::from).into();
    command.extend(words.iter().map(OsString::from));
    let wanted = Wanted {
        command: &command,
        folder: None,
        samples: false,
        limit: None,
        container: None,
    };
    let ran = host.run(&wanted, Ends::default(), asked).await?;
    if ran.exit_code == 0 {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::NotHealthy,
        format!("{what} ended with code {}", ran.exit_code),
        format!("Read what it said: {}", ran.stderr.display()),
    ))
}

/// Ends the server whatever came of the work on it, and says both when both went wrong.
async fn and_end<T>(
    life: &Lifecycle<'_>,
    server: &RecordId,
    work: Result<T, Refusal>,
) -> Result<T, Refusal> {
    match (life.end(server).await, work) {
        (Ok(_), work) => work,
        (Err(end), Ok(_)) => Err(end),
        (Err(end), Err(why)) => Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "{}. Ending the server failed too: {}",
                why.message, end.message
            ),
            format!("End it now: anyrig down {server}. {}", end.fix),
        )),
    }
}
