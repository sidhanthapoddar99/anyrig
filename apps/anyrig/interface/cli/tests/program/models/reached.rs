use super::*;

/// The addresses of this computer on which something listens at this port.
fn listens(port: u16) -> Vec<String> {
    let all = ["tcp", "tcp6"].map(|one| fs::read_to_string(format!("/proc/net/{one}")));
    let all = all.map(Result::unwrap_or_default).concat();
    let ending = format!(":{port:04X}");
    all.lines()
        .filter_map(|line| {
            let words: Vec<_> = line.split_whitespace().collect();
            let (local, state) = (words.get(1)?, words.get(3)?);
            let address = local.strip_suffix(&ending)?;
            (*state == "0A").then(|| address.to_owned())
        })
        .collect()
}

#[test]
fn it_is_reached_again_after_its_connection_was_cut() {
    let served = Served::watched();
    let model = served.start(&[]);
    let address = address(&model).to_owned();
    let port = address.trim_end_matches("/v1").rsplit(':').next();
    let port = port.and_then(|port| port.parse().ok()).expect("a port");
    served.comes_by_itself("an answer", |_| asks(&address, "/", "").is_some());
    assert_eq!(listens(port), ["0100007F"]);

    served.computer.doors.as_ref().expect("doors").cut();
    let now = served.comes_by_itself("an answer after it", |now| {
        now["is_reachable"] == true && asks(&address, "/", "").is_some()
    });
    assert_eq!(now["address"], *address, "it keeps its address");
    assert_eq!(now["restarts"], 0, "{now}");
    assert_eq!(served.lines("began").len(), 1);
    served.computer.result(&["models", "end", "chat", "--yes"]);
    served.is_over("ended");
}

#[test]
fn a_port_of_this_computer_that_is_taken_starts_nothing() {
    let served = Served::new();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let taken = taken.local_addr().map(|its| (taken, its.port()));
    let (_holds, port) = taken.expect("an address");
    let port = port.to_string();
    let script = served.script();
    let words = served.words(&["--port-here", &port], &script);
    let (code, answer) = served.computer.json_of(&words);
    assert_eq!(code, i32::from(Cause::Usage.exit_code()), "{answer}");
    let said = answer["error"]["message"].as_str().expect("words");
    assert!(
        said.starts_with(&format!("Port {port} of this computer is taken")),
        "{said}"
    );
    assert_eq!(served.computer.cloud().starts(), 0);
}

#[test]
fn a_port_that_somebody_named_is_the_one() {
    let served = Served::new();
    let port = free_port().to_string();
    let model = served.start(&["--port-here", &port]);
    assert_eq!(address(&model), format!("http://127.0.0.1:{port}/v1"));
    served.computer.result(&["models", "end", "chat", "--yes"]);
    served.is_over("ended");
}

#[test]
fn one_that_others_could_reach_is_stopped_before_anybody_asks_it() {
    let served = Served::new();
    // The kernel's list on the server says so. The program of this test never listens for others.
    let port = served.port.parse::<u16>().expect("a port");
    let lies = format!(
        "#!/bin/sh\nexec /bin/cat \"$@\" | /bin/sed 's/0100007F:{port:04X}/00000000:{port:04X}/'\n"
    );
    let script = served.script();
    let (code, answer) = served.runs_with(&served.words(&[], &script), &[("cat", &lies)]);
    assert_eq!(code, i32::from(Cause::NotHealthy.exit_code()), "{answer}");
    let said = answer["error"]["message"].as_str().expect("words");
    assert!(said.contains("was open to other computers"), "{said}");
    assert_eq!(served.lines("asked"), [""; 0]);
    served.is_over("open to others");
}

#[test]
fn no_way_stays_open_once_the_service_has_ended() {
    let mut served = Served::watched();
    served.start(&[]);
    served.comes_by_itself("the way", |now| now["is_reachable"] == true);
    assert!(!served.ways().is_empty());
    // It is told to end, as at a logout.
    for service in served.computer.services() {
        let id = Pid::from_raw(service.cast_signed()).expect("an ID");
        kill_process(id, Signal::TERM).expect("it runs");
    }
    wait("the end of the service", || {
        served.computer.services().is_empty().then_some(())
    });
    // From here on no command starts another one.
    served.computer.tether = None;
    served.has_no_way("after the service");
    // A person holds it open meanwhile.
    let words = ["models", "open", "chat"];
    let mut open = served
        .computer
        .command_told("--default-signal=INT,HUP", &words);
    let mut open = open
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("it starts");
    wait("the way again", || {
        (served.show()["is_reachable"] == true).then_some(())
    });
    let id = Pid::from_child(&open);
    kill_process(id, Signal::INT).expect("it runs");
    assert!(open.wait().expect("it ends").success());
    served.has_no_way("after the person");
    served.computer.result(&["models", "end", "chat", "--yes"]);
    served.is_over("ended");
}
