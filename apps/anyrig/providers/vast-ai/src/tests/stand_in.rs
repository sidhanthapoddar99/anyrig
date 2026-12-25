//! A small Vast.ai on 127.0.0.1. It answers in the forms of Vast.ai's reference and keeps its rentals, so a test
//! can look at what is left. What the reference leaves open is a switch.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex, MutexGuard},
    thread,
};

use serde_json::{Value, json};

/// The one key that it takes.
pub(super) const KEY: &str = "s3cret-of-the-account";
/// When its rentals start.
pub(super) const STARTED: i64 = 1_767_225_600;

#[derive(Default)]
pub(super) struct World {
    pub(super) offers: Vec<Value>,
    pub(super) rentals: BTreeMap<u64, Value>,
    pub(super) credit: Value,
    /// The method and the address of each request, and its body.
    pub(super) asked: Vec<(String, Value)>,
    /// How many of the next requests are too many.
    pub(super) too_many: u32,
    /// How many of the next changes are too many.
    pub(super) too_many_changes: u32,
    /// Requests that are done and get no answer, by the beginning of their method and address.
    pub(super) cut: Option<&'static str>,
    /// Requests that end with a 500, likewise.
    pub(super) broken: Option<&'static str>,
    /// What a new rental has in place of what was asked for.
    pub(super) changed: Value,
    /// A destroyed rental gives 404 and not an empty answer.
    pub(super) says_not_found: bool,
}

impl World {
    pub(super) fn count(&self, what: &str) -> usize {
        let starts = |(asked, _): &&(String, Value)| asked.starts_with(what);
        self.asked.iter().filter(starts).count()
    }

    pub(super) fn add_rental(&mut self, id: u64, label: &str) {
        let rental = json!({
            "id": id, "label": label, "actual_status": "running", "intended_status": "running",
            "is_bid": false, "dph_total": 0.3501, "start_date": STARTED, "end_date": STARTED + 900_000,
            "public_ipaddr": "192.0.2.7", "ports": { "22/tcp": [{ "HostPort": "40022" }] },
            "num_gpus": 1, "gpu_name": "RTX 4090", "jupyter_token": "s3cret-of-jupyter",
        });
        self.rentals.insert(id, rental);
    }

    fn answer(&mut self, method: &str, path: &str, body: &Value) -> (u16, Value) {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let number = path.trim_end_matches('/').rsplit('/').next();
        let number = number.and_then(|text| text.parse::<u64>().ok());
        let none = || {
            (
                404,
                json!({ "success": false, "error": "not_found", "msg": "none" }),
            )
        };
        match (method, path, number) {
            ("GET", "/api/v0/users/current/", _) => (
                200,
                json!({ "id": 42, "credit": self.credit, "email": "a@b.c", "balance": 1000 }),
            ),
            ("POST", "/api/v0/bundles/", _) => {
                let wanted = body["ask_contract_id"]["eq"].as_u64();
                let is_wanted =
                    |one: &&Value| wanted.is_none_or(|id| one["id"].as_u64() == Some(id));
                let found: Vec<_> = self.offers.iter().filter(is_wanted).cloned().collect();
                (200, json!({ "offers": found, "truncated": false }))
            }
            ("PUT", path, Some(offer)) if path.starts_with("/api/v0/asks/") => {
                let at = self.offers.iter().position(|one| one["id"] == json!(offer));
                let Some(at) = at else {
                    return (410, json!({ "success": false, "error": "no_such_ask" }));
                };
                let offer = self.offers.remove(at);
                let id = 7000 + self.rentals.len() as u64;
                self.add_rental(id, body["label"].as_str().unwrap_or_default());
                let rental = self.rentals.get_mut(&id).expect("it is there");
                rental["dph_total"] = offer["search"]["totalHour"].clone();
                rental["is_bid"] = json!(body.get("price").is_some());
                for (name, value) in self.changed.as_object().into_iter().flatten() {
                    rental[name] = value.clone();
                }
                (
                    200,
                    json!({ "success": true, "new_contract": id, "instance_api_key": "s3cret-inside" }),
                )
            }
            ("GET", "/api/v0/volumes/", _) => (200, json!({ "success": true, "volumes": [] })),
            ("GET", "/api/v1/instances/", _) => self.list(query),
            ("GET", _, Some(id)) => match self.rentals.get(&id) {
                Some(rental) => (200, json!({ "instances": rental })),
                None if self.says_not_found => none(),
                None => (200, json!({ "instances": null })),
            },
            ("PUT", _, Some(id)) => match self.rentals.get_mut(&id) {
                Some(rental) => {
                    rental["label"] = body["label"].clone();
                    (200, json!({ "success": true }))
                }
                None => none(),
            },
            ("DELETE", _, Some(id)) => match self.rentals.remove(&id) {
                Some(_) => (200, json!({ "success": true })),
                None => none(),
            },
            _ => (404, json!({ "error": "no such call" })),
        }
    }

    fn list(&self, query: &str) -> (u16, Value) {
        let part = |name: &str| {
            let mut all = query.split('&').filter_map(|part| part.split_once('='));
            all.find(|(known, _)| *known == name)
                .map(|(_, value)| value)
        };
        // Only the digits of the filter are of interest here.
        let only = part("select_filters").map(|filter| {
            let filter = filter.replace("%3A", ":");
            let digits: String = filter
                .rsplit(':')
                .next()
                .unwrap_or_default()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse::<u64>().expect("a number")
        });
        let after = part("after_token").map_or(0, |token| token.parse::<u64>().expect("a token"));
        let all: Vec<_> = self
            .rentals
            .iter()
            .filter(|(id, _)| only.is_none_or(|only| **id == only))
            .collect();
        let page: Vec<_> = all.iter().filter(|(id, _)| **id > after).take(25).collect();
        let is_last = page.last().map(|(id, _)| *id) == all.last().map(|(id, _)| *id);
        let next = page
            .last()
            .filter(|_| !is_last)
            .map(|(id, _)| id.to_string());
        let page: Vec<_> = page.iter().map(|(_, rental)| (*rental).clone()).collect();
        (
            200,
            json!({ "success": true, "instances": page, "next_token": next, "total_instances": all.len() }),
        )
    }
}

#[derive(Clone)]
pub(super) struct StandIn {
    pub(super) at: SocketAddr,
    world: Arc<Mutex<World>>,
}

impl StandIn {
    /// It goes with the program of the tests.
    pub(super) fn open(world: World) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let at = listener.local_addr().expect("its address");
        let stand_in = Self {
            at,
            world: Arc::new(Mutex::new(world)),
        };
        let answers = stand_in.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                answers.serve(stream);
            }
        });
        stand_in
    }

    pub(super) fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().expect("no test failed in there")
    }

    fn serve(&self, mut stream: TcpStream) {
        let mut text = Vec::new();
        let (head, body) = loop {
            let mut piece = [0; 4096];
            let read = stream.read(&mut piece).unwrap_or_default();
            text.extend_from_slice(&piece[..read]);
            let whole = String::from_utf8_lossy(&text).into_owned();
            if let Some((head, body)) = whole.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .filter_map(|line| line.split_once(": "))
                    .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                    .map_or(0, |(_, value)| value.parse().expect("a number"));
                if body.len() >= length {
                    break (head.to_owned(), body.to_owned());
                }
            }
            if read == 0 {
                return;
            }
        };
        let mut words = head.split(' ');
        let method = words.next().unwrap_or_default();
        let path = words.next().unwrap_or_default();
        let asked = format!("{method} {path}");
        let body: Value = serde_json::from_str(&body).unwrap_or_default();
        let is_ours =
            head.contains(&format!("Bearer {KEY}\r\n")) || head.ends_with(&format!("Bearer {KEY}"));
        let reply = {
            let mut world = self.world();
            world.asked.push((asked.clone(), body.clone()));
            let is = |what: Option<&str>| what.is_some_and(|what| asked.starts_with(what));
            if !is_ours {
                Some((401, "{}".to_owned()))
            } else if world.too_many > 0 {
                world.too_many -= 1;
                Some((429, "API requests too frequent".to_owned()))
            } else if method == "PUT" && world.too_many_changes > 0 {
                world.too_many_changes -= 1;
                Some((429, "API requests too frequent".to_owned()))
            } else if is(world.broken) {
                Some((500, "oh".to_owned()))
            } else {
                let is_cut = is(world.cut);
                let (status, answer) = world.answer(method, path, &body);
                (!is_cut).then(|| (status, answer.to_string()))
            }
        };
        if let Some((status, body)) = reply {
            let answer = format!(
                "HTTP/1.1 {status} It\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: \
                 close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes());
        }
    }
}
