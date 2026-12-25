//! A kernel: an interpreter that runs one piece of code after another, and everybody who listens to it.

use std::{
    io::{self, BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};

use rustix::process::Signal;
use serde_json::{Value, json};

use crate::session::machine::{Machine, signal};

pub(crate) struct Kernel {
    pub(crate) id: String,
    machine: Machine,
    /// How many WebSockets are open to it.
    connections: AtomicUsize,
    /// Apart from the rest, because an interpreter that prints takes nothing in until somebody has read that.
    input: Mutex<Option<ChildStdin>>,
    inner: Mutex<Inner>,
}

/// One open WebSocket, as the kernel sees it.
pub(crate) struct Listening {
    kernel: Arc<Kernel>,
    pub(crate) said: Receiver<String>,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.kernel.connections.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Inner {
    child: Child,
    listeners: Vec<Sender<String>>,
    is_removed: bool,
}

impl Kernel {
    pub(crate) fn start(id: String, machine: Machine) -> io::Result<Arc<Self>> {
        let (child, input, output) = interpreter(&machine, &id)?;
        let kernel = Arc::new(Self {
            id,
            machine,
            connections: AtomicUsize::new(0),
            input: Mutex::new(Some(input)),
            inner: Mutex::new(Inner {
                child,
                listeners: Vec::new(),
                is_removed: false,
            }),
        });
        let own = kernel.clone();
        thread::spawn(move || own.hand_over(output));
        Ok(kernel)
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn input(&self) -> MutexGuard<'_, Option<ChildStdin>> {
        self.input.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Passes on what the interpreter says, and starts another one when it dies, as Jupyter does.
    fn hand_over(&self, mut output: ChildStdout) {
        loop {
            let lines = BufReader::new(output).lines().map_while(Result::ok);
            lines.for_each(|line| self.inner().tell(&line));
            let mut inner = self.inner();
            // It closed its output, so it is gone or about to be.
            let _ = inner.child.wait();
            if inner.is_removed {
                return;
            }
            inner.tell(&server_says("restarting"));
            let Ok((child, input, next)) = interpreter(&self.machine, &self.id) else {
                inner.tell(&server_says("dead"));
                return;
            };
            inner.child = child;
            drop(inner);
            *self.input() = Some(input);
            output = next;
        }
    }

    pub(crate) fn listen(self: &Arc<Self>) -> Listening {
        let (sender, said) = channel();
        self.inner().listeners.push(sender);
        self.connections.fetch_add(1, Ordering::AcqRel);
        Listening {
            kernel: self.clone(),
            said,
        }
    }

    pub(crate) fn describe(&self) -> Value {
        json!({
            "id": self.id,
            "name": "python3",
            "connections": self.connections.load(Ordering::Acquire),
        })
    }

    /// Hands it the code of an `execute_request`. What follows comes to everybody who listens.
    pub(crate) fn execute(&self, request: &Value) {
        let code = request["content"]["code"].as_str().unwrap_or_default();
        let line = json!({ "header": request["header"], "code": self.machine.localized(code) });
        if let Some(input) = self.input().as_mut() {
            // An interpreter that is gone says so by its output.
            let _ = writeln!(input, "{line}").and_then(|()| input.flush());
        }
    }

    pub(crate) fn interrupt(&self) {
        signal(self.process(), Signal::INT);
    }

    pub(crate) fn process(&self) -> u32 {
        self.inner().child.id()
    }

    /// The interpreter is killed, as by a machine without memory.
    pub(crate) fn die(&self) {
        signal(self.process(), Signal::KILL);
    }

    /// Lets the interpreter end by itself, as Jupyter does, and kills it when it is still at work.
    pub(crate) fn remove(&self) {
        {
            let mut inner = self.inner();
            inner.is_removed = true;
            inner.listeners.clear();
        }
        *self.input() = None;
        for _ in 0..50 {
            if matches!(self.inner().child.try_wait(), Ok(Some(_)) | Err(_)) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.inner().child.kill();
    }
}

impl Inner {
    fn tell(&mut self, line: &str) {
        self.listeners
            .retain(|listener| listener.send(line.to_owned()).is_ok());
    }
}

fn interpreter(machine: &Machine, id: &str) -> io::Result<(Child, ChildStdin, ChildStdout)> {
    let mut child = machine.interpreter(id).spawn()?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (input, output) = pipes.ok_or_else(|| io::Error::other("no pipes"))?;
    Ok((child, input, output))
}

/// A word of the Jupyter server itself about a kernel. It answers no request.
fn server_says(state: &str) -> String {
    json!({
        "channel": "iopub",
        "header": { "msg_id": state, "msg_type": "status", "session": "server", "version": "5.3" },
        "parent_header": {},
        "metadata": {},
        "content": { "execution_state": state },
        "buffers": [],
    })
    .to_string()
}
