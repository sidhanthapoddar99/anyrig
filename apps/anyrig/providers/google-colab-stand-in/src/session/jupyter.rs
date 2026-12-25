//! A session's own Jupyter server: kernels, the contents API and the raw files.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

use base64::prelude::{BASE64_STANDARD, Engine as _};
use serde_json::{Value, json};

use crate::{
    State,
    google::Reply,
    session::{Session, kernel::Kernel, socket::Channels},
    wire::{Asked, Whole},
};

/// What a path under the address of a session is about.
pub(crate) fn action(method: &str, path: &str) -> &'static str {
    let parts: Vec<_> = path.trim_start_matches('/').split('/').collect();
    match (method, parts.as_slice()) {
        ("POST", ["api", "kernels"]) => "kernels.create",
        ("GET", ["api", "kernels"]) => "kernels.list",
        ("GET", ["api", "kernels", _]) => "kernels.get",
        ("DELETE", ["api", "kernels", _]) => "kernels.delete",
        ("POST", ["api", "kernels", _, "interrupt"]) => "kernels.interrupt",
        ("GET", ["api", "kernels", _, "channels"]) => "channels",
        ("GET", ["api", "contents", _, ..]) => "contents.get",
        ("PUT", ["api", "contents", _, ..]) => "contents.put",
        ("DELETE", ["api", "contents", _, ..]) => "contents.delete",
        ("GET", ["files", _, ..]) => "files.get",
        _ => "",
    }
}

/// An error in Jupyter's own form.
pub(crate) fn no(status: u16, why: &str) -> Reply {
    Reply::Whole(Whole::json(
        status,
        &json!({ "message": why, "reason": null }),
    ))
}

impl State {
    pub(crate) fn jupyter(&mut self, asked: &Asked) -> Reply {
        let ignores_ranges = self.switches.ignores_ranges;
        let timer_dies = self.switches.programs_die_with_kernel;
        let trouble = (asked.action == "channels")
            .then(|| self.next_trouble())
            .flatten();
        let now = self.clock.now();
        let token = asked
            .header("x-colab-runtime-proxy-token")
            .unwrap_or_default();
        // The proxy in front of a session says this for an old token, for a wrong one and for no session.
        let session = self
            .sessions
            .iter_mut()
            .find(|session| session.host() == asked.host);
        let Some(session) = session.filter(|session| session.knows(token, now)) else {
            return Reply::Whole(Whole::empty(404));
        };
        let last = asked.path.rsplit('/').next().unwrap_or_default();
        let id = asked.path.split('/').nth(3).unwrap_or_default();
        match asked.action.as_str() {
            "kernels.create" => session.create_kernel(asked),
            "kernels.list" => {
                let all: Vec<_> = session
                    .kernels
                    .iter()
                    .map(|kernel| kernel.describe())
                    .collect();
                Reply::json(&json!(all))
            }
            "kernels.get" => match session.kernel(last) {
                Some(at) => Reply::json(&session.kernels[at].describe()),
                None => no(404, &format!("Kernel does not exist: {last}")),
            },
            "kernels.delete" => match session.kernel(last) {
                Some(at) => {
                    let kernel = session.kernels.remove(at);
                    kernel.remove();
                    if timer_dies {
                        session.machine.end_programs_of(&kernel.id);
                    }
                    Reply::Whole(Whole::empty(204))
                }
                None => no(404, &format!("Kernel does not exist: {last}")),
            },
            "kernels.interrupt" => match session.kernel(id) {
                Some(at) => {
                    session.kernels[at].interrupt();
                    Reply::Whole(Whole::empty(204))
                }
                None => no(404, &format!("Kernel does not exist: {id}")),
            },
            "channels" => session.channels(asked, id, trouble),
            "contents.get" => session.look(asked),
            "contents.put" => session.put(asked),
            "contents.delete" => session.delete(asked),
            _ => session.download(asked, ignores_ranges),
        }
    }
}

impl Session {
    fn kernel(&self, id: &str) -> Option<usize> {
        self.kernels.iter().position(|kernel| kernel.id == id)
    }

    fn create_kernel(&mut self, asked: &Asked) -> Reply {
        if asked.json["name"] != "python3" {
            return no(400, "No such kernel");
        }
        self.count += 1;
        let id = format!("00000000-0000-4000-8000-{:012x}", self.count);
        match Kernel::start(id, self.machine.clone()) {
            Ok(kernel) => {
                let described = Whole::json(201, &kernel.describe());
                self.kernels.push(kernel);
                Reply::Whole(described)
            }
            Err(why) => no(500, &why.to_string()),
        }
    }

    fn channels(&mut self, asked: &Asked, id: &str, trouble: Option<crate::Trouble>) -> Reply {
        let header = |name: &str| asked.header(name).unwrap_or_default();
        let is_right = header("upgrade").eq_ignore_ascii_case("websocket")
            && header("sec-websocket-version") == "13"
            && asked.field("session_id").is_some_and(|id| !id.is_empty());
        if !is_right {
            return no(400, "Can \"Upgrade\" only to \"WebSocket\".");
        }
        // Jupyter compares it with its own address, and no program but a browser has a reason to send one.
        if asked.header("origin").is_some() {
            return no(403, "Cross origin websockets not allowed");
        }
        match self.kernel(id) {
            Some(at) => Reply::Channels(Channels {
                key: header("sec-websocket-key").to_owned(),
                kernel: self.kernels[at].clone(),
                trouble,
                is_cut: self.is_cut.clone(),
                cold: std::mem::take(&mut self.cold),
            }),
            None => no(404, &format!("Kernel does not exist: {id}")),
        }
    }

    fn look(&self, asked: &Asked) -> Reply {
        let path = asked.path.trim_start_matches("/api/contents/");
        let found = self.machine.file(path);
        let found = found.and_then(|file| fs::metadata(&file).ok().zip(Some(file)));
        let Some((meta, file)) = found else {
            return no(404, &format!("No such file or directory: {path}"));
        };
        if asked.field("content") != Some("0") {
            return no(
                400,
                "The stand-in shows only what a file is, and /files/ sends it",
            );
        }
        Reply::json(&describe(&file, path, &meta))
    }

    fn put(&self, asked: &Asked) -> Reply {
        let path = asked.path.trim_start_matches("/api/contents/");
        let Some(file) = self.machine.file(path) else {
            return no(404, &format!("No such file or directory: {path}"));
        };
        let was_there = file.exists();
        let done = if asked.json["type"] == "directory" {
            fs::create_dir(&file).or_else(|why| if file.is_dir() { Ok(()) } else { Err(why) })
        } else {
            let bytes = asked.json["content"]
                .as_str()
                .filter(|_| asked.json["type"] == "file" && asked.json["format"] == "base64");
            let Some(bytes) = bytes.and_then(|text| BASE64_STANDARD.decode(text).ok()) else {
                return no(400, "Must specify the content of a file as base64");
            };
            write(&file, asked.json["chunk"].as_i64(), &bytes)
        };
        match done.and_then(|()| fs::metadata(&file)) {
            Ok(meta) => {
                let status = if was_there { 200 } else { 201 };
                Reply::Whole(Whole::json(status, &describe(&file, path, &meta)))
            }
            // Jupyter's own word for a folder that is missing.
            Err(why) => no(
                500,
                &format!("Unexpected error while saving file: {path} {why}"),
            ),
        }
    }

    fn delete(&self, asked: &Asked) -> Reply {
        let path = asked.path.trim_start_matches("/api/contents/");
        let file = self.machine.file(path).filter(|file| file.exists());
        let Some(file) = file else {
            return no(404, &format!("File or directory does not exist: {path}"));
        };
        let done = if file.is_dir() {
            fs::remove_dir(&file)
        } else {
            fs::remove_file(&file)
        };
        match done {
            Ok(()) => Reply::Whole(Whole::empty(204)),
            Err(why) => no(400, &format!("Cannot delete {path}: {why}")),
        }
    }

    fn download(&self, asked: &Asked, ignores_ranges: bool) -> Reply {
        let file = self.machine.file(asked.path.trim_start_matches("/files/"));
        let Some(bytes) = file.and_then(|file| fs::read(file).ok()) else {
            return no(404, "file does not exist");
        };
        let total = bytes.len();
        let range = asked.header("range").filter(|_| !ignores_ranges);
        let range = range.and_then(|range| range.strip_prefix("bytes=")?.split_once('-'));
        let places = range.and_then(|(first, last)| {
            Some((first.parse::<usize>().ok()?, last.parse::<usize>().ok()?))
        });
        let kind = ("Content-Type", "application/octet-stream".to_owned());
        let Some((first, last)) = places else {
            return Reply::Whole(Whole {
                status: 200,
                headers: vec![kind],
                body: bytes,
            });
        };
        if first >= total || last < first {
            return Reply::Whole(
                Whole::empty(416).with("Content-Range", format!("bytes */{total}")),
            );
        }
        let last = last.min(total - 1);
        if (first, last) == (0, total - 1) {
            // Tornado, the server under Jupyter, sends a part only when that is less than the file.
            return Reply::Whole(Whole {
                status: 200,
                headers: vec![kind],
                body: bytes,
            });
        }
        let whole = Whole {
            status: 206,
            headers: vec![kind],
            body: bytes[first..=last].to_vec(),
        };
        Reply::Whole(whole.with("Content-Range", format!("bytes {first}-{last}/{total}")))
    }
}

/// Part 1 begins the file, the others and the last one, -1, add to it. Without a number the file is written
/// whole.
fn write(file: &Path, chunk: Option<i64>, bytes: &[u8]) -> std::io::Result<()> {
    match chunk {
        None | Some(1) => fs::write(file, bytes),
        Some(_) => OpenOptions::new().append(true).open(file)?.write_all(bytes),
    }
}

fn describe(file: &Path, path: &str, meta: &fs::Metadata) -> Value {
    let is_folder = meta.is_dir();
    json!({
        "name": file.file_name().map(|name| name.to_string_lossy()),
        "path": path,
        "type": if is_folder { "directory" } else { "file" },
        "size": (!is_folder).then_some(meta.len()),
        "writable": true,
        "content": null,
        "format": null,
        "mimetype": null,
    })
}
