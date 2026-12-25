//! `anyrig web`: the page of the background service, opened signed in, on one port and for one browser at a time.

use std::{
    fs,
    net::{Ipv4Addr, TcpListener},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command,
};

use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, text, wait},
    send, sign_in,
};

/// A browser that keeps what it was started with, and the file that it was to open.
fn browser(computer: &Computer) -> PathBuf {
    let folder = computer.dir.path();
    let program = folder.join("bin/browser");
    let into = folder.display();
    let script = format!("#!/bin/sh\necho \"$@\" >'{into}/words'\ncp \"$1\" '{into}/page.html'\n");
    // Written by another process, so that no test which starts a program meanwhile holds it open.
    let written = Command::new("sh")
        .args(["-c", "printf %s \"$1\" >\"$2\"", "sh", &script])
        .arg(&program)
        .status();
    assert!(written.expect("sh starts").success());
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).expect("chmod");
    program
}

fn opened(computer: &Computer, words: &[&str]) -> Value {
    let output = computer
        .command(&[&["web", "--json"], words].concat())
        .env("ANYRIG_TEST_BROWSER", browser(computer))
        .output()
        .expect("it starts");
    let mut answer: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(answer["ok"], true, "{answer}");
    answer["result"].take()
}

fn port(opened: &Value) -> u16 {
    let port = opened["port"].as_u64().expect("a port");
    u16::try_from(port).expect("a port")
}

fn key(opened: &Value) -> String {
    let link = opened["link"].as_str().expect("a link");
    link.split_once("#key=").expect("a key").1.to_owned()
}

fn is_signed_in(port: u16, token: &str) -> bool {
    send(port, "GET /api/snapshot", token, "").contains("200 OK")
}

fn ways_in(computer: &Computer) -> usize {
    let files = fs::read_dir(computer.home().join("service")).expect("a folder");
    let names = files.map(|file| file.expect("a file").file_name().display().to_string());
    names.filter(|name| name.starts_with("open-")).count()
}

#[test]
fn one_command_opens_the_browser_signed_in_and_the_key_stands_on_no_command_line() {
    let computer = Computer::watched();
    let first = opened(&computer, &[]);
    assert_eq!(first["opened"], true);
    let (port, key) = (port(&first), key(&first));
    let read = |name: &str| fs::read_to_string(computer.dir.path().join(name)).expect("read");
    let (words, page) = (read("words"), read("page.html"));
    assert!(!words.contains(&key), "{words}");
    let link = first["link"].as_str().expect("a link");
    assert!(page.contains(&format!("url={link}\"")), "{page}");
    assert_eq!(ways_in(&computer), 1);

    let token = sign_in(port, &key);
    assert!(is_signed_in(port, &token));
    wait("the file with the key to go", || {
        (ways_in(&computer) == 0).then_some(())
    });
    let again = send(
        port,
        "POST /api/sign-in",
        "",
        &json!({ "key": key }).to_string(),
    );
    assert!(again.contains("used already"), "{again}");
    assert!(again.contains("anyrig web"), "{again}");

    // Another browser gets a key of its own at the same port, and the first one goes on.
    let second = opened(&computer, &[]);
    assert_eq!(second["url"], first["url"]);
    assert_ne!(second["link"], first["link"]);
    assert!(is_signed_in(port, &token));
    assert_eq!(computer.services().len(), 1);
}

#[test]
fn it_shows_the_project_of_the_folder_that_it_was_opened_from_last() {
    let computer = Computer::watched();
    let first = opened(&computer, &[]);
    let token = sign_in(port(&first), &key(&first));
    let project = || {
        let answer = send(port(&first), "GET /api/snapshot", &token, "");
        let (_, body) = answer.split_once("\r\n\r\n").expect("a body");
        let mut answer: Value = serde_json::from_str(body).expect("JSON");
        answer["result"]["project"]["name"].take()
    };
    assert_eq!(project(), "weave");
    let other = computer.dir.path().join("work/other");
    fs::create_dir(&other).expect("made");
    fs::write(
        other.join("anyrig.toml"),
        "name = \"loom\"\nproviders = [\"fake\"]\n",
    )
    .expect("written");
    let output = computer.command(&["web"]).current_dir(&other).output();
    let output = output.expect("it starts");
    let said = text(&output.stdout);
    assert!(said.contains("There is no browser to open here"), "{said}");
    assert!(said.contains("#key="), "{said}");
    wait("the other project", || (project() == "loom").then_some(()));
}

#[test]
fn a_port_that_is_taken_is_said_plainly() {
    let computer = Computer::watched();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let number = taken.local_addr().expect("an address").port().to_string();
    for command in ["web", "serve"] {
        let error = computer.refused(&[command, "--port", &number], Cause::Usage);
        assert_eq!(
            error["message"],
            format!("Port {number} is taken. Another program answers there already")
        );
    }
    // The page is not left half open, and any free port works.
    let page = opened(&computer, &[]);
    let error = computer.refused(&["web", "--port", &number], Cause::Usage);
    let says = format!("The web page is open on port {} already", port(&page));
    assert_eq!(error["message"], says);
    opened(&computer, &["--port", &port(&page).to_string()]);
}

#[test]
fn the_page_goes_when_nobody_looks_at_it_and_the_port_is_free_again() {
    let mut computer = Computer::watched();
    computer.lingers = 1;
    let page = opened(&computer, &[]);
    let port = port(&page);
    wait("the port to be free", || {
        TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok()
    });
    wait("the service to go", || {
        computer.services().is_empty().then_some(())
    });
    assert_eq!(ways_in(&computer), 0);
}
