//! One connection from its request to its answer, which goes wrong when a test says so.

use std::{net::TcpStream, sync::Mutex};

use serde_json::Value;

use crate::{
    Fault, State,
    google::{self, Reply, no},
    lock,
    session::socket,
    wire::{Answer, Asked, Whole},
};

/// Answers one connection.
pub(crate) fn serve(state: &Mutex<State>, mut stream: TcpStream) {
    let Some(mut asked) = Asked::read(&stream) else {
        return;
    };
    let fault = {
        let mut state = lock(state);
        asked.action = google::action(&asked, &state.address.to_string());
        state.asked.push(asked.clone());
        state.next_fault(&asked.action)
    };
    match &fault {
        Some(Fault::Lost) => return,
        Some(Fault::Refuse {
            status,
            word,
            reason,
            message,
        }) => {
            Answer::Whole(no(*status, word, *reason, message)).write(&mut stream);
            return;
        }
        _ => {}
    }
    wait_for_operation(state, &asked);
    let reply = lock(state).carry_out(&asked);
    let whole = match reply {
        Reply::Whole(whole) => whole,
        Reply::Channels(channels) => {
            if fault.is_none() {
                socket::serve(stream, channels, |request| {
                    lock(state).note(&asked, request)
                });
            }
            return;
        }
    };
    let answer = match fault {
        Some(Fault::Silent) => Answer::Nothing,
        Some(Fault::Cut) => Answer::Half(whole),
        Some(Fault::Late(by)) => Answer::Late(by, whole),
        Some(Fault::Garbage(text)) => Answer::Whole(Whole {
            status: 200,
            headers: vec![("Content-Type", "text/html".to_owned())],
            body: text.as_bytes().to_vec(),
        }),
        _ => Answer::Whole(whole),
    };
    answer.write(&mut stream);
}

/// Google holds this one request until the session is there or the time is over. The time is the test's, so a
/// clock that a test moves is moved by it.
fn wait_for_operation(state: &Mutex<State>, asked: &Asked) {
    if asked.action != "operations.wait" {
        return;
    }
    let (left, clock) = {
        let state = lock(state);
        (state.left_to_wait(asked), state.clock.clone())
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    if let (Ok(runtime), Some(left)) = (runtime, left) {
        runtime.block_on(clock.sleep(left));
    }
}

impl State {
    fn next_fault(&mut self, action: &str) -> Option<Fault> {
        let next = self.faults.iter().position(|(on, _)| on == action)?;
        Some(self.faults.remove(next).1)
    }

    /// A request that came through a WebSocket.
    fn note(&mut self, through: &Asked, request: Value) {
        let kind = request["header"]["msg_type"].as_str().unwrap_or_default();
        self.asked.push(Asked {
            action: kind.to_owned(),
            json: request,
            ..through.clone()
        });
    }

    fn carry_out(&mut self, asked: &Asked) -> Reply {
        match asked.action.as_str() {
            "" => Reply::Whole(no(
                404,
                "",
                None,
                "The requested URL was not found on this server.",
            )),
            "gcloud" | "colab" => self.program(&asked.json),
            "tokeninfo" => self.told_of(asked),
            "unassign" => self.unassign(asked),
            _ if asked.host == google::COLAB || asked.host == google::PEOPLE => self.google(asked),
            _ => {
                self.settle();
                self.jupyter(asked)
            }
        }
    }

    /// A session asks for its own end.
    fn unassign(&mut self, asked: &Asked) -> Reply {
        let in_kernel = asked.header("x-in-kernel") == Some("yes");
        if self.switches.unassign_needs_kernel && !in_kernel {
            return Reply::Whole(no(500, "INTERNAL", None, "The runtime was not found."));
        }
        let mark = asked.header("x-session").unwrap_or_default();
        let session = self
            .sessions
            .iter()
            .find(|session| session.machine.is_marked(mark));
        let id = session.map(|session| session.id.clone());
        let is_ended = id.is_some_and(|id| self.end(&id));
        Reply::Whole(Whole::empty(if is_ended { 204 } else { 404 }))
    }
}
