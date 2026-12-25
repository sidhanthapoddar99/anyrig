//! What a test sets and reads: how the next answers go wrong, what the account has, and what was asked.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::json;

use crate::{
    Asked, CLIENT, CLIENT_SECRET, Fault, Gpu, Login, StandIn, Start, Trouble, session::Spec,
};

/// The next answers.
impl StandIn {
    /// The next answer to this action goes wrong. Several on one action happen one after another.
    pub fn fail(&self, action: &str, fault: Fault) {
        self.state().faults.push((action.to_owned(), fault));
    }

    /// The next start goes like this.
    pub fn next_start(&self, start: Start) {
        self.state().starts.push(start);
    }

    /// `nvidia-smi` shows this in the next session, whatever Google says that it is.
    pub fn next_gpu(&self, gpu: Gpu) {
        self.state().gpus.push(gpu);
    }

    /// The first WebSocket of the next session takes this long.
    pub fn next_is_cold(&self, time: Duration) {
        self.state().cold = time;
    }

    /// The next WebSocket goes like this.
    pub fn next_run(&self, trouble: Trouble) {
        self.state().troubles.push(trouble);
    }
}

/// The points that Google documents nowhere.
impl StandIn {
    pub fn unassign_needs_kernel(&self) {
        self.state().switches.unassign_needs_kernel = true;
    }

    pub fn lacks_unassign(&self) {
        self.state().switches.lacks_unassign = true;
    }

    pub fn hides_operations(&self) {
        self.state().switches.hides_operations = true;
    }

    pub fn programs_die_with_kernel(&self) {
        self.state().switches.programs_die_with_kernel = true;
    }

    pub fn ignores_ranges(&self) {
        self.state().switches.ignores_ranges = true;
    }

    pub fn colab_prints_a_notice(&self) {
        self.state().switches.notice = true;
    }

    /// A session that ended still stands in this many lists.
    pub fn lists_ended_sessions(&self, lists: u32) {
        self.state().lingering = (lists, Vec::new());
    }

    pub fn page(&self, entries: usize) {
        self.state().page = entries.max(1);
    }
}

/// The account.
impl StandIn {
    /// Whoever asks `gcloud` or `colab` has to name this folder.
    pub fn takes_only_folder(&self, folder: PathBuf) {
        self.state().config = Some(folder.display().to_string());
    }

    pub fn login(&self, login: Login) {
        self.state().account.login = login;
    }

    /// Writes the file of the person's own OAuth client, as Google hands it out.
    pub fn write_client(file: &Path) {
        let text = json!({ "installed": {
            "client_id": CLIENT,
            "project_id": "stand-in-project",
            "client_secret": CLIENT_SECRET,
            "redirect_uris": ["http://localhost"],
        }});
        std::fs::write(file, text.to_string()).expect("written");
    }

    /// Somebody signs in through this OAuth client. Tokens from before stay as they were.
    pub fn signs_in_through(&self, client: &str) {
        self.state().account.client = client.to_owned();
    }

    /// The person signs in and leaves the box of this right empty.
    pub fn login_lacks(&self, scope: &str) {
        self.state()
            .account
            .scopes
            .retain(|one| !one.ends_with(scope));
    }

    /// No token of the account works any more. gcloud gives new ones.
    pub fn forget_logins(&self) {
        self.state().account.forget_tokens();
    }

    /// Somebody signs in as another person.
    pub fn is_account(&self, id: &str) {
        self.state().account.id = id.to_owned();
    }

    pub fn has_no_project(&self) {
        self.state().account.project = None;
    }

    /// Such as `SUBSCRIPTION_TIER_PRO_PLUS`.
    pub fn has_tier(&self, tier: &'static str) {
        self.state().account.tier = tier;
    }

    pub fn may_run_at_once(&self, sessions: usize) {
        self.state().account.at_once = sessions;
    }

    /// Whether Google calls this accelerator eligible.
    pub fn may_start(&self, accelerator: &str, eligible: bool) {
        let mut state = self.state();
        let specs = state.account.specs.iter_mut();
        specs
            .filter(|(spec, _)| spec.accelerator.as_deref() == Some(accelerator))
            .for_each(|(_, own)| *own = eligible);
    }

    /// The balance is this from now on, such as after older units ran out.
    pub fn has_units(&self, units: f64) {
        let mut state = self.state();
        state.settle();
        state.units.set(units);
    }

    /// Sessions with this accelerator, or with `CPU`, use this many units an hour from now on.
    pub fn uses(&self, accelerator: &str, units_an_hour: f64) {
        let mut state = self.state();
        state.settle();
        state.uses.insert(accelerator.to_owned(), units_an_hour);
        for session in &mut state.sessions {
            if session.spec.kind() == accelerator {
                session.units_an_hour = units_an_hour;
            }
        }
    }

    /// Colab goes on counting this for a session that no list shows. 0 ends it.
    pub fn counts_unseen(&self, units_an_hour: f64) {
        let mut state = self.state();
        state.settle();
        state.units.hidden = (usize::from(units_an_hour > 0.0), units_an_hour);
    }
}

/// The sessions.
impl StandIn {
    /// Somebody starts a session in the browser. Its ID is none of anyrig's.
    pub fn browser_starts(&self, accelerator: &str) -> String {
        let id = format!("m-s-browser{}", self.state().count);
        self.add(&id, accelerator);
        id
    }

    /// A session with this ID is there from now on, and nobody asked for it.
    pub fn add(&self, id: &str, accelerator: &str) {
        let mut state = self.state();
        state.settle();
        let spec = Spec {
            variant: "VARIANT_GPU".to_owned(),
            accelerator: Some(accelerator.to_owned()),
            shape: "SHAPE_STANDARD".to_owned(),
        };
        state.begin(id.to_owned(), spec);
    }

    /// The IDs of all sessions that run now.
    pub fn sessions(&self) -> Vec<String> {
        let mut state = self.state();
        state.settle();
        state
            .sessions
            .iter()
            .map(|session| session.id.clone())
            .collect()
    }

    /// Colab takes the session away.
    pub fn take_away(&self, id: &str) {
        assert!(self.state().end(id), "there is no session {id}");
    }

    /// What `/content` is in this session.
    pub fn files(&self, id: &str) -> PathBuf {
        self.with(id, |session| session.machine.content.clone())
    }

    /// The tokens of this session stop working before their time.
    pub fn forget_session_tokens(&self, id: &str) {
        self.with(id, |session| session.forget_tokens());
    }

    /// Every open connection to this session breaks. What runs there runs on.
    pub fn cut(&self, id: &str) {
        self.with(id, |session| session.cut());
    }

    /// Everything that runs on alone in this session is killed, such as the program that ends it.
    pub fn kill_programs(&self, id: &str) {
        self.with(id, |session| {
            let kernels: Vec<_> = session.kernels.iter().map(|one| one.process()).collect();
            session.machine.end_programs(&kernels);
        });
    }

    /// The interpreters of this session die in the middle of what they do.
    pub fn kill_kernels(&self, id: &str) {
        self.with(id, |session| {
            session.kernels.iter().for_each(|kernel| kernel.die())
        });
    }

    /// How many kernels this session has.
    pub fn kernels(&self, id: &str) -> usize {
        self.with(id, |session| session.kernels.len())
    }

    /// What `nvidia-smi` says of the use of the GPU.
    pub fn gpu_is_used(&self, id: &str, percent: u32) {
        self.with(id, |session| {
            let gpu = session.spec.gpu().expect("a session with a GPU");
            session.machine.show_gpu(&gpu, percent).expect("written");
        });
    }

    fn with<T>(&self, id: &str, change: impl FnOnce(&mut crate::session::Session) -> T) -> T {
        let mut state = self.state();
        state.settle();
        let session = state.sessions.iter_mut().find(|session| session.id == id);
        change(session.unwrap_or_else(|| panic!("there is no session {id}")))
    }
}

/// What was asked.
impl StandIn {
    /// The names of all actions so far, in their order, such as `runtimes.create`, `execute_request` or
    /// `gcloud`.
    pub fn asked(&self) -> Vec<String> {
        self.state()
            .asked
            .iter()
            .map(|asked| asked.action.clone())
            .collect()
    }

    /// How often this was asked.
    pub fn count(&self, action: &str) -> usize {
        self.asked().iter().filter(|asked| *asked == action).count()
    }

    /// The last request for this action.
    pub fn last(&self, action: &str) -> Asked {
        let state = self.state();
        let last = state
            .asked
            .iter()
            .rev()
            .find(|asked| asked.action == action);
        last.unwrap_or_else(|| panic!("nobody asked for {action}"))
            .clone()
    }
}
