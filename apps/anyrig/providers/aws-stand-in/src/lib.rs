//! A stand-in for AWS on this computer, for tests only. It speaks AWS's own words, as AWS documents them, over the
//! servers of the fake cloud: whoever ends one there or lets its time pass changes what is answered here.
//!
//! It answers wrongly when a test says so. It takes only keys that it gave out itself, so a request with a real
//! login would be refused, and it would never leave this computer.

mod ec2;
mod images;
mod logins;
mod money;
mod others;
mod s3;
mod through;
mod wire;

use std::{
    collections::{HashMap, HashSet},
    fs,
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    pin::pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
    thread,
    time::Duration,
};

use anyrig_aws::{Aws, Logins, Settings};
use anyrig_base::{clock::Clock, home::Home, manners::Manners};
use anyrig_fake::{Fake, REGION};
use anyrig_http::Place;
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};

pub use logins::PROFILE;
pub use money::KEPT_TAG;
pub use through::Through;
use wire::{Answer, Asked};

/// Where a stand-in answers, in a file beside the home of the test, so that another program finds it too.
const PLACE: &str = "aws-stand-in";

/// What goes wrong with an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The request is carried out, and only the first half of the answer arrives.
    Cut,
    /// The request is carried out, and nothing arrives.
    Silent,
    /// The answer takes this long.
    Late(Duration),
    /// The request is carried out, and this comes instead of the answer.
    Garbage(&'static str),
    /// It is refused with this status and this code, and nothing happens.
    Refuse(u16, &'static str),
}

/// What the account lacks or has too much of.
#[derive(Clone, Debug)]
struct Account {
    has_network: bool,
    /// The security groups with the tag, and whether each lets ssh in.
    groups: Vec<(&'static str, bool)>,
}

struct State {
    fake: Fake,
    account: Account,
    faults: Vec<(String, Fault)>,
    asked: Vec<Asked>,
    /// The keys that are out, with the session's token and when they stop working.
    keys: HashMap<String, (String, Timestamp)>,
    /// How often the sign-in was renewed. Only the newest renewal is taken, and only once.
    renewals: u32,
    /// The token of each start, with everything it was asked for, and what it made.
    starts: HashMap<String, (Vec<(String, String)>, String)>,
    /// Servers that would only stop when they turn themselves off, and those whose disk would stay.
    stops: HashSet<String>,
    leaves_disk: HashSet<String>,
    kept: images::All,
    buckets: s3::All,
    has_endless_bill: bool,
    /// Somebody has switched the tag of what is kept on for the bill.
    has_kept_tag: bool,
    /// How many entries fit on a page.
    page: usize,
}

pub struct StandIn {
    address: SocketAddr,
    is_open: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
}

impl StandIn {
    /// Answers for the fake cloud until the test ends, for this program and for each one that it starts with
    /// the same home.
    pub fn open(fake: &Fake, home: &Path) -> Self {
        fake.end_by_timers_inside();
        fake.name_ids(&format!("{REGION}/i-"), "vol-");
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("its address");
        fs::write(home.with_file_name(PLACE), address.to_string()).expect("written");
        logins::write(home);
        let state = Arc::new(Mutex::new(State {
            fake: fake.clone(),
            account: Account {
                has_network: true,
                groups: vec![("sg-0a1b2c3d4e5f60718", true)],
            },
            faults: Vec::new(),
            asked: Vec::new(),
            keys: HashMap::new(),
            renewals: 0,
            starts: HashMap::new(),
            stops: HashSet::new(),
            leaves_disk: HashSet::new(),
            kept: images::All::default(),
            buckets: s3::All::default(),
            has_endless_bill: false,
            has_kept_tag: true,
            page: 1,
        }));
        let is_open = Arc::new(AtomicBool::new(true));
        let (all, goes_on) = (state.clone(), is_open.clone());
        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                if !goes_on.load(Ordering::Acquire) {
                    break;
                }
                let state = all.clone();
                thread::spawn(move || wire::serve(stream, |asked| answer(&state, asked)));
            }
        });
        Self {
            address,
            is_open,
            state,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// The next answer to this action goes wrong. Several on one action happen one after another.
    pub fn fail(&self, action: &str, fault: Fault) {
        self.state().faults.push((action.to_owned(), fault));
    }

    /// The names of all actions so far, in their order, such as `ec2:RunInstances`.
    pub fn asked(&self) -> Vec<String> {
        self.state().asked.iter().map(Asked::right).collect()
    }

    /// The fields of the last request for this action.
    pub fn last(&self, action: &str) -> HashMap<String, String> {
        let state = self.state();
        let last = state
            .asked
            .iter()
            .rev()
            .find(|asked| asked.right() == action);
        last.expect("it was asked").fields.iter().cloned().collect()
    }

    pub fn has_no_network(&self) {
        self.state().account.has_network = false;
    }

    /// The security groups with the tag of anyrig, and whether each lets ssh in.
    pub fn has_groups(&self, groups: &[(&'static str, bool)]) {
        self.state().account.groups = groups.to_vec();
    }

    /// Somebody changes this server, so that it stops when it is turned off and goes on billing for its disk.
    pub fn only_stops(&self, id: &str) {
        self.state().stops.insert(id.to_owned());
    }

    /// AWS shows from now on that new buckets are not closed to the public.
    pub fn opens_buckets(&self) {
        self.state().buckets.opens = true;
    }

    /// Somebody puts a file into this bucket.
    pub fn put_file(&self, bucket: &str, key: &str) {
        self.state().buckets.put(bucket, key);
    }

    /// The names of all buckets.
    pub fn buckets(&self) -> Vec<String> {
        self.state().buckets.names()
    }

    /// The IDs of all images and snapshots.
    pub fn kept(&self) -> Vec<String> {
        self.state().kept.ids()
    }

    /// Images leave their snapshots behind when they are deleted.
    pub fn leaves_snapshots(&self) {
        self.state().kept.leaves = true;
    }

    /// Images do not show the snapshots below them, as while AWS still makes them.
    pub fn hides_snapshots(&self) {
        self.state().kept.hides = true;
    }

    /// AWS gives up every image and snapshot that is made from now on.
    pub fn gives_up_images(&self) {
        self.state().kept.gives_up = true;
    }

    /// Somebody lets every account use this image or snapshot. It goes by AWS's own ID.
    pub fn opens_to_all(&self, id: &str) {
        self.state().kept.open.push(id.to_owned());
    }

    /// Images bill for a system that costs more than plain Linux.
    pub fn images_have_a_fee(&self) {
        self.state().kept.has_fee = true;
    }

    /// The rules by which files go from this bucket by themselves. Empty when nobody wrote any.
    pub fn rules(&self, bucket: &str) -> String {
        self.state().buckets.rules(bucket).clone()
    }

    /// Somebody writes one more, in AWS's own words.
    pub fn adds_rule(&self, bucket: &str, rule: &str) {
        let mut state = self.state();
        let rules = state.buckets.rules(bucket);
        *rules = rules.replace(
            "</LifecycleConfiguration>",
            &format!("{rule}</LifecycleConfiguration>"),
        );
    }

    /// New rules are taken, and the old ones are shown.
    pub fn keeps_its_rules(&self) {
        self.state().buckets.has_old_rules = true;
    }

    /// As when the program that made this bucket was killed before it wrote them.
    pub fn has_no_rules(&self, bucket: &str) {
        self.state().buckets.rules(bucket).clear();
    }

    /// Each page of the bill says that there is one more.
    pub fn has_endless_bill(&self) {
        self.state().has_endless_bill = true;
    }

    /// Nobody has switched the tag of what is kept on for the bill.
    pub fn has_no_kept_tag(&self) {
        self.state().has_kept_tag = false;
    }

    /// Somebody changes this server, so that its disk stays when it ends.
    pub fn leaves_disk(&self, id: &str) {
        self.state().leaves_disk.insert(id.to_owned());
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.is_open.store(false, Ordering::Release);
        // One more connection, so that the thread that waits for one sees it.
        let _ = TcpStream::connect(self.address);
    }
}

/// AWS for the profile of this home, through the stand-in that was opened for it.
pub fn aws(fake: &Fake, home: &Path) -> Aws {
    Aws::new(settings(fake, home))
}

/// The same with another profile or other files.
pub fn aws_with(fake: &Fake, home: &Path, logins: Logins, profile: &str) -> Aws {
    Aws::new(Settings {
        profile: profile.to_owned(),
        logins: Some(logins),
        ..settings(fake, home)
    })
}

pub fn settings(fake: &Fake, home: &Path) -> Settings {
    let place = fs::read_to_string(home.with_file_name(PLACE)).expect("a stand-in is open");
    Settings {
        profile: PROFILE.to_owned(),
        logins: Some(logins::files(home)),
        place: Place::At(place.parse().expect("an address")),
        prices: home.with_file_name("prices"),
        renewing: home.with_file_name("aws-sign-in.lock"),
        clock: Box::new(fake.clone()),
        patience: Duration::from_millis(400),
        manners: Manners::of(&Home::at(home).expect("a home"), "aws", PROFILE),
    }
}

/// The files with the login that belongs to this home.
pub fn files(home: &Path) -> Logins {
    logins::files(home)
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Carries a request out, or lets it go wrong.
fn answer(state: &Mutex<State>, asked: Asked) -> Answer {
    let mut state = lock(state);
    let right = asked.right();
    state.asked.push(asked.clone());
    let next = state.faults.iter().position(|(action, _)| *action == right);
    let fault = next.map(|next| state.faults.remove(next).1);
    if let Some(Fault::Refuse(status, code)) = fault {
        return state.dated(refusal(&asked, status, code, "the test says so"));
    }
    let answer = match state.carry_out(&asked) {
        Ok(answer) => answer,
        Err(No::Code(status, code, why)) => refusal(&asked, status, code, &why),
        Err(No::Lost) => return Answer::Nothing,
    };
    let answer = state.dated(answer);
    match (fault, answer) {
        (Some(Fault::Silent), _) => Answer::Nothing,
        (Some(Fault::Cut), answer) => Answer::Half(Box::new(answer)),
        (Some(Fault::Late(by)), answer) => Answer::Late(by, Box::new(answer)),
        (Some(Fault::Garbage(text)), _) => Answer::text(200, text),
        (_, answer) => answer,
    }
}

/// Why a request is not carried out, or not answered.
enum No {
    Code(u16, &'static str, String),
    Lost,
}

impl From<Failure> for No {
    /// The trouble that a test made in the fake cloud, in the words of AWS.
    fn from(failure: Failure) -> Self {
        let (status, code) = match failure.kind {
            FailureKind::NoAnswer | FailureKind::Unreachable => return Self::Lost,
            FailureKind::RateLimited => (503, "RequestLimitExceeded"),
            FailureKind::NoCapacity => (500, "InsufficientInstanceCapacity"),
            FailureKind::QuotaFull => (400, "VcpuLimitExceeded"),
            FailureKind::NoLogin => (401, "AuthFailure"),
            FailureKind::LoginExpired => (400, "RequestExpired"),
            FailureKind::NotAllowed => (403, "UnauthorizedOperation"),
            FailureKind::WrongRegion => (400, "InvalidInstanceType"),
            FailureKind::NotSetUp | FailureKind::Unsupported => (400, "OptInRequired"),
        };
        Self::Code(status, code, failure.message)
    }
}

fn no(status: u16, code: &'static str, why: impl Into<String>) -> No {
    No::Code(status, code, why.into())
}

impl State {
    fn carry_out(&mut self, asked: &Asked) -> Result<Answer, No> {
        match asked.service.as_str() {
            "portal.sso" => return self.give_keys(asked),
            "oidc" => return self.renew_token(asked),
            _ => {}
        }
        self.check_keys(asked)?;
        match asked.service.as_str() {
            "ec2" => self.ec2(asked),
            "sts" => self.who(),
            "ssm" => others::image(asked),
            "api.pricing" => self.products(asked),
            "ce" => money::cost(asked, self.has_endless_bill, self.has_kept_tag),
            "billing" => money::credits(asked),
            bucket if bucket == "s3" || bucket.ends_with(".s3") => self.buckets.answer(asked),
            other => Err(no(404, "UnknownService", other)),
        }
    }

    /// Every answer says what the time is in the cloud.
    fn dated(&self, answer: Answer) -> Answer {
        let now = self.fake.now();
        answer.with_date(&now.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())
    }

    /// Whether these keys were given out here and still work, and whether the request is from now.
    fn check_keys(&self, asked: &Asked) -> Result<(), No> {
        let now = self.fake.now();
        let header = |name: &str| asked.header(name).unwrap_or_default();
        let signed = header("authorization");
        let id = signed
            .split("Credential=")
            .nth(1)
            .and_then(|rest| rest.split('/').next());
        let id = id.unwrap_or_default();
        let time = Timestamp::strptime(
            "%Y%m%dT%H%M%S%z",
            header("x-amz-date").replace('Z', "+0000"),
        );
        let time = time.map_err(|_| no(400, "MissingAuthenticationToken", "no time"))?;
        if !signed.contains("Signature=") {
            return Err(no(403, "MissingAuthenticationToken", "no signature"));
        }
        if time.duration_since(now).abs() > SignedDuration::from_mins(15) {
            return Err(no(400, "RequestExpired", "the time is another one"));
        }
        match self.keys.get(id) {
            _ if id == logins::KEY => Ok(()),
            Some((token, until)) if header("x-amz-security-token") == token => {
                if *until > now {
                    Ok(())
                } else {
                    Err(no(400, "RequestExpired", "the keys have run out"))
                }
            }
            _ => Err(no(401, "AuthFailure", "nobody was given these keys")),
        }
    }
}

/// An error in the form of the service that was asked.
fn refusal(asked: &Asked, status: u16, code: &str, why: &str) -> Answer {
    let body = match asked.service.as_str() {
        "ec2" => format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Response><Errors><Error><Code>{code}</Code><Message>\
             {why}</Message></Error></Errors><RequestID>0-0</RequestID></Response>"
        ),
        "sts" => format!(
            "<ErrorResponse xmlns=\"https://sts.amazonaws.com/doc/2011-06-15/\"><Error><Type>Sender</Type>\
             <Code>{code}</Code><Message>{why}</Message></Error><RequestId>0-0</RequestId></ErrorResponse>"
        ),
        bucket if bucket == "s3" || bucket.ends_with(".s3") => {
            format!("<Error><Code>{code}</Code><Message>{why}</Message></Error>")
        }
        _ => serde_json::json!({ "__type": format!("com.amazonaws#{code}"), "message": why })
            .to_string(),
    };
    Answer::text(status, body)
}

/// The result of a call of the fake, which never waits for anything.
fn ready<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("the fake never waits"),
    }
}
