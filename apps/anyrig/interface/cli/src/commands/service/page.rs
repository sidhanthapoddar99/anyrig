//! The web page that the background service answers. There is one, so the port and the sign-in stay the same for
//! as long as somebody looks at it, whichever folder it is opened from.

use std::{
    fs, io,
    net::TcpListener,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use anyrig_actions::jobs::Jobs;
use anyrig_base::home::Home;
use anyrig_config::Place;
use anyrig_service::{App, Audience, SignIn};
use anyrig_types::{
    answer::Version,
    cause::{Cause, Refusal},
};
use anyrig_watch::{OpenPage, Opened, Page};
use tokio::{sync::oneshot, task::JoinHandle, time::timeout};

use crate::{
    VERSION,
    commands::{self, PROVIDERS, last},
    output::Output,
};

/// How long the answers it has begun may take once it closes.
const LAST_ANSWERS: Duration = Duration::from_secs(3);

/// Nobody reads what the service prints.
const QUIET: Output = Output {
    json: true,
    is_exec: false,
};

pub(super) struct WebPage {
    home: Home,
    serving: Option<Serving>,
}

struct Serving {
    listener: TcpListener,
    port: u16,
    sign_in: Arc<SignIn>,
    folder: Option<PathBuf>,
    app: Running,
    /// When somebody looked at it last, or asked for it.
    seen: Instant,
}

/// The page server for one folder.
struct Running {
    jobs: Jobs,
    audience: Audience,
    stop: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<io::Result<()>>>,
}

impl Running {
    fn new(
        home: &Home,
        listener: &TcpListener,
        sign_in: Arc<SignIn>,
        folder: Option<PathBuf>,
    ) -> Result<Self, Refusal> {
        let place = folder.map(|folder| Place::at(folder, std::env::home_dir()));
        let inventory = commands::inventory_of(home.clone(), place.clone());
        let app = App::new(Version::of(VERSION), inventory, sign_in, PROVIDERS, place);
        let (jobs, audience) = (app.jobs(), app.audience());
        let (stop, stopped) = oneshot::channel::<()>();
        let listener = listener
            .try_clone()
            .map_err(|e| Refusal::internal(format!("The port cannot be shared: {e}")))?;
        let task = tokio::spawn(async move {
            let stopped = async {
                let _ = stopped.await;
            };
            anyrig_service::run(&listener, app, stopped).await
        });
        Ok(Self {
            jobs,
            audience,
            stop: Some(stop),
            task: Some(task),
        })
    }

    /// Lets it finish the answers that it has begun.
    fn ends(&mut self) -> Option<impl Future<Output = ()> + use<>> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let task = self.task.take()?;
        Some(async move {
            let cut_off = task.abort_handle();
            if timeout(LAST_ANSWERS, task).await.is_err() {
                cut_off.abort();
            }
        })
    }
}

impl WebPage {
    pub(super) fn new(home: Home) -> Self {
        let page = Self {
            home,
            serving: None,
        };
        page.forget_ways_in();
        page
    }

    /// Answers at this port from now on.
    pub(super) fn serve(
        &mut self,
        listener: TcpListener,
        sign_in: SignIn,
        folder: Option<PathBuf>,
    ) -> Result<(), Refusal> {
        let port = listener.local_addr().map(|at| at.port());
        let port = port.map_err(|e| Refusal::internal(format!("The port is not known: {e}")))?;
        let sign_in = Arc::new(sign_in);
        let app = Running::new(&self.home, &listener, sign_in.clone(), folder.clone())?;
        self.serving = Some(Serving {
            listener,
            port,
            sign_in,
            folder,
            app,
            seen: Instant::now(),
        });
        Ok(())
    }

    /// The port, the sign-in and the folder, for the program that takes this one's place.
    pub(super) fn leave(self) -> Option<(TcpListener, u16, Option<PathBuf>)> {
        let serving = self.serving?;
        // Without it the open pages have to sign in again, and nothing else is lost.
        let _ = serving.sign_in.hand_over(&self.home, serving.port);
        Some((serving.listener, serving.port, serving.folder))
    }

    /// Deletes the files that opened a browser. They hold a key.
    fn forget_ways_in(&self) {
        for file in self.home.ways_in().unwrap_or_default() {
            let _ = fs::remove_file(file);
        }
    }
}

impl Serving {
    /// Looks at the project of another folder from now on. While a page's work is under way that would lose
    /// sight of it, so then it stays, and this says so.
    fn moves(&mut self, home: &Home, folder: Option<&PathBuf>) -> Result<Option<String>, Refusal> {
        if self.folder.as_ref() == folder {
            return Ok(None);
        }
        if !self.app.jobs.close_when_idle() {
            let at = self.folder.as_ref().map(|at| at.display().to_string());
            return Ok(Some(format!(
                "The page stays in {} until its work there is done",
                at.as_deref().unwrap_or("the folder it was opened in")
            )));
        }
        let app = Running::new(home, &self.listener, self.sign_in.clone(), folder.cloned())?;
        let mut before = std::mem::replace(&mut self.app, app);
        if let Some(last) = before.ends() {
            tokio::spawn(last);
        }
        self.folder = folder.cloned();
        Ok(None)
    }
}

impl Page for WebPage {
    fn open(&mut self, ask: &OpenPage) -> Result<Opened, Refusal> {
        if self.serving.is_none() {
            let listener = anyrig_service::listen(ask.port.unwrap_or(0))?;
            let (sign_in, _) = SignIn::open(None)?;
            self.serve(listener, sign_in, ask.folder.clone())?;
        }
        let serving = self.serving.as_mut();
        let serving = serving.ok_or_else(|| Refusal::internal("The page did not open"))?;
        if let Some(port) = ask.port
            && port != serving.port
            && port != 0
        {
            return Err(Refusal::new(
                Cause::Usage,
                format!("The web page is open on port {} already", serving.port),
                "Open it there: anyrig web. To move it, stop the service first: anyrig service stop",
            ));
        }
        serving.seen = Instant::now();
        let note = serving.moves(&self.home, ask.folder.as_ref())?;
        Ok(Opened {
            port: serving.port,
            key: serving.sign_in.another_key()?,
            note,
        })
    }

    fn address(&self) -> Option<String> {
        let serving = self.serving.as_ref()?;
        serving.app.task.as_ref()?;
        Some(format!("http://127.0.0.1:{}", serving.port))
    }

    fn rest(&mut self, after: Duration) {
        let Some(serving) = &mut self.serving else {
            return;
        };
        let waits = serving.sign_in.waits();
        if serving.app.audience.is_there() || serving.app.jobs.is_at_work() {
            serving.seen = Instant::now();
        }
        if serving.seen.elapsed() >= after && serving.app.jobs.close_when_idle() {
            if let Some(last) = serving.app.ends() {
                tokio::spawn(last);
            }
            self.serving = None;
            self.forget_ways_in();
        } else if !waits {
            self.forget_ways_in();
        }
    }

    fn is_at_work(&self) -> Vec<String> {
        let jobs = self.serving.iter().flat_map(|its| its.app.jobs.list());
        let at_work = jobs.filter(|job| job.state.is_at_work());
        at_work.map(|job| last::named(&job)).collect()
    }

    fn is_done(&mut self) -> bool {
        let serving = self.serving.as_ref();
        serving.is_none_or(|its| its.app.jobs.close_when_idle())
    }

    async fn close(&mut self) {
        self.forget_ways_in();
        if let Some(serving) = &mut self.serving {
            // What came of it stands in the records, and the pages see it until it is done.
            let _ = last::last_jobs(&serving.app.jobs, QUIET).await;
            if let Some(last) = serving.app.ends() {
                last.await;
            }
        }
    }
}
