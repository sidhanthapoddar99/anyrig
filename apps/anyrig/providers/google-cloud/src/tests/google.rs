//! A small Google on this computer: it answers each request by its first line and writes that line down.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
};

use anyrig_base::{clock::Clock, home::Home, manners::Manners};
use anyrig_http::Place;
use anyrig_provider_contract::Provider;
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::{Settings, open_with};

pub(super) const TAG: &str = "rec_0123456789abcdefghjkmnpqrs";
pub(super) const TOKEN: &str = "token-of-the-test";

pub(super) enum Say {
    Json(u16, Value),
    /// The request was read, and then the connection ends.
    Cut,
}

pub(super) struct Google {
    folder: TempDir,
    at: SocketAddr,
    asked: Arc<Mutex<Vec<String>>>,
}

/// A clock that nobody waits for.
pub(super) struct Quick(Mutex<Timestamp>);

impl Quick {
    pub(super) fn new() -> Self {
        Self(Mutex::new(now()))
    }
}

#[async_trait]
impl Clock for Quick {
    fn now(&self) -> Timestamp {
        *self.0.lock().expect("the time")
    }

    async fn sleep(&self, time: SignedDuration) {
        let mut now = self.0.lock().expect("the time");
        *now += time;
    }
}

/// The time of every test, for this program and for Google.
pub(super) fn now() -> Timestamp {
    "2026-12-25T12:00:00Z".parse().expect("a time")
}

pub(super) fn name() -> String {
    TAG.replace("rec_", "anyrig-")
}

/// Makes a program with this text. Another one writes the file that runs: while this one, with all its tests, had it
/// open, a test beside it could start a program that holds it open too, and then nobody could run it.
pub(crate) fn runnable(program: &Path, script: &str) {
    let text = program.with_extension("text");
    std::fs::write(&text, script).expect("written");
    let mut sh = Command::new("sh");
    sh.args(["-c", "cat \"$1\" >\"$2\" && chmod 700 \"$2\"", "sh"]);
    let made = sh.args([text.as_path(), program]).status();
    assert!(made.expect("sh starts").success());
}

impl Google {
    pub(super) fn says(answer: impl Fn(&str) -> Say + Send + 'static) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let program = folder.path().join("gcloud");
        let count = folder.path().join("tokens");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n\
             config) echo '{{\"core\": {{\"project\": \"p-1\"}}}}' ;;\n\
             auth) echo x >> '{}'; echo {TOKEN} ;;\nesac\n",
            count.display()
        );
        runnable(&program, &script);
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let at = listener.local_addr().expect("its address");
        let asked = Arc::new(Mutex::new(Vec::new()));
        let lines = Arc::clone(&asked);
        // It ends with the program of the tests.
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let Some(line) = read(&stream) else { continue };
                lines.lock().expect("the lines").push(line.clone());
                if let Say::Json(status, body) = answer(&line) {
                    write(stream, status, &body);
                }
            }
        });
        Self { folder, at, asked }
    }

    pub(super) fn open(&self) -> Box<dyn Provider> {
        let settings = Settings {
            profile: "work".to_owned(),
            place: Place::At(self.at),
            home: self.folder.path().to_owned(),
            clock: Box::new(Quick::new()),
            manners: self.manners(),
        };
        open_with(settings, self.folder.path().join("gcloud"))
    }

    /// What the calls of these tests are counted with.
    pub(super) fn manners(&self) -> Manners {
        Manners::of(&self.home(), "google-cloud", "work")
    }

    pub(super) fn home(&self) -> Home {
        Home::at(&self.folder.path().join("home")).expect("a home")
    }

    /// The folder that the prices are kept in.
    pub(super) fn kept_in(&self) -> std::path::PathBuf {
        self.folder.path().join("prices")
    }

    /// Every request, such as `GET /compute/v1/projects/p-1`.
    pub(super) fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("the lines").clone()
    }

    /// How many tokens gcloud gave.
    pub(super) fn tokens(&self) -> usize {
        let count = std::fs::read_to_string(self.folder.path().join("tokens"));
        count.expect("gcloud was asked").lines().count()
    }
}

fn read(stream: &TcpStream) -> Option<String> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let line = line.trim().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().ok()?;
        }
    }
    reader.read_exact(&mut vec![0; length]).ok()?;
    let line = first.trim().strip_suffix(" HTTP/1.1")?;
    Some(line.to_owned())
}

fn write(mut stream: TcpStream, status: u16, body: &Value) {
    let body = body.to_string();
    let head = format!(
        "HTTP/1.1 {status} Answer\r\nDate: Fri, 25 Dec 2026 12:00:00 GMT\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

/// A line of the price list, for a thousandth of a dollar.
fn sku(description: &str, unit: &str) -> Value {
    json!({
        "description": description,
        "category": {"usageType": "OnDemand"},
        "serviceRegions": ["us-central1"],
        "pricingInfo": [{"pricingExpression": {"usageUnit": unit, "tieredRates": [
            {"unitPrice": {"currencyCode": "USD", "units": "0", "nanos": 1_000_000}}]}}],
    })
}

pub(super) fn disk() -> Value {
    json!({
        "id": "88", "name": name(), "status": "READY", "creationTimestamp": "2026-12-25T12:00:01Z",
        "labels": {"anyrig-server": TAG}, "sizeGb": "30",
    })
}

fn server(zone: &str) -> Value {
    json!({
        "id": "77", "name": name(), "status": "RUNNING", "zone": format!("https://x/zones/{zone}"),
        "machineType": format!("https://x/zones/{zone}/machineTypes/e2-small"),
        "creationTimestamp": "2026-12-25T12:00:00Z",
        "labels": {"anyrig-server": TAG, "anyrig-state": "pending", "anyrig-capacity": "on-demand"},
        "disks": [{"boot": true, "autoDelete": true, "source": format!("https://x/disks/{}", name())}],
        "scheduling": {"provisioningModel": "STANDARD"},
    })
}

/// A project where everything is as a start needs it.
pub(super) fn usual(line: &str) -> Say {
    let zone = line
        .split("/zones/")
        .nth(1)
        .and_then(|rest| rest.split('/').next());
    let zone = zone.unwrap_or("us-central1-a");
    let path = line.split(' ').nth(1).unwrap_or_default();
    let path = path.split('?').next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    let good = |body: Value| Say::Json(200, body);
    match last {
        "p-1" => good(json!({"name": "p-1", "quotas": []})),
        "us-central1" => good(json!({
            "name": "us-central1", "status": "UP", "quotas": [],
            "zones": ["https://x/zones/us-central1-b", "https://x/zones/us-central1-a"],
        })),
        "skus" => good(json!({"skus": [
            sku("E2 Instance Core running in Americas", "h"),
            sku("E2 Instance Ram running in Americas", "GiBy.h"),
            sku("Balanced PD Capacity", "GiBy.mo"),
            sku("External IP Charge on a Standard VM", "h"),
        ]})),
        "machineTypes" => good(json!({"items": [
            {"name": "e2-small", "guestCpus": 2, "memoryMb": 2048, "architecture": "X86_64"}]})),
        "acceleratorTypes" => good(json!({})),
        "default" => good(json!({"name": "default"})),
        "firewalls" => good(json!({"items": [{
            "network": "https://x/global/networks/default", "direction": "INGRESS",
            "sourceRanges": ["0.0.0.0/0"], "allowed": [{"IPProtocol": "tcp", "ports": ["22"]}]}]})),
        "ubuntu-2604-lts-amd64" => {
            good(json!({"selfLink": "https://x/image", "status": "READY", "diskSizeGb": "10"}))
        }
        "instances" | "77" if !line.starts_with("GET") => good(json!({
            "name": "op", "status": "DONE", "targetId": "77", "insertTime": "2026-12-25T12:00:00Z"})),
        "77" => good(server(zone)),
        _ if path.contains("/disks/") && line.starts_with("GET") && path.contains(zone) => {
            good(disk())
        }
        _ => Say::Json(404, json!({"error": {"code": 404, "message": "not found"}})),
    }
}
