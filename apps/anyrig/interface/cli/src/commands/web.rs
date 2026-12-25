//! `anyrig web`: opens the web page in the person's browser, signed in.

use std::{
    env,
    path::Path,
    process::{Command, Stdio},
};

use anyrig_base::{files, home::Home, random};
use anyrig_types::cause::Refusal;
use anyrig_watch::{Ask, OpenPage};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::service,
    output::{Answer, Output},
};

/// A program for tests opens no real browser. It opens this program, or nothing.
const BROWSER_OF_A_TEST: &str = "ANYRIG_TEST_BROWSER";

/// Where the web page answers, and whether a browser was opened there.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct WebOpened {
    pub(crate) url: String,
    pub(crate) port: u16,
    /// Signs one browser in. It works once, for 15 minutes.
    pub(crate) link: String,
    pub(crate) opened: bool,
}

impl Answer for WebOpened {
    fn text(&self) -> String {
        let Self { url, link, .. } = self;
        let first = if self.opened {
            format!("The web page opens in your browser: {url}\nIf it does not, open this link")
        } else {
            format!("The web page is at {url}\nThere is no browser to open here. Open this link")
        };
        format!("{first}. It works once, for the next 15 minutes:\n{link}\n")
    }
}

pub(crate) fn run(port: Option<u16>, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let folder = service::here();
    let said = service::reach(&home, &Ask::Page(OpenPage { folder, port }))?;
    let page = said
        .page
        .ok_or_else(|| Refusal::internal("The background service did not say where the page is"))?;
    if let Some(note) = &page.note {
        output.note(note);
    }
    let url = format!("http://127.0.0.1:{}", page.port);
    // Behind a # because a browser never sends that part to any server.
    let link = format!("{url}/#key={}", page.key);
    let opened = open(&home, &link)?;
    output.answer(&WebOpened {
        opened,
        port: page.port,
        link,
        url,
    })
}

/// Opens the browser at a file of this home that sends it on. The link never stands on a command line, because
/// everybody on this computer can read those.
fn open(home: &Home, link: &str) -> Result<bool, Refusal> {
    let Some(program) = opener() else {
        return Ok(false);
    };
    let word = random::bytes::<8>()?;
    let word: String = word.iter().map(|byte| format!("{byte:02x}")).collect();
    let file = home.way_in(&word);
    let page = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"referrer\" content=\"no-referrer\">\n<title>anyrig</title>\n\
         <meta http-equiv=\"refresh\" content=\"0;url={link}\">\n</head>\n\
         <body><a href=\"{link}\">Open anyrig</a></body>\n</html>\n"
    );
    files::write_private(&file, page.as_bytes())?;
    let is_open = start(&program, &file);
    if !is_open {
        files::remove(&file)?;
    }
    Ok(is_open)
}

/// The program that opens a file for this person, when there is a screen to open it on.
fn opener() -> Option<String> {
    if anyrig_providers::HAS_FAKE {
        return env::var(BROWSER_OF_A_TEST).ok();
    }
    // Over ssh the browser would open on the other computer, where nobody sits.
    if env::var_os("SSH_CONNECTION").is_some() {
        return None;
    }
    if cfg!(target_os = "macos") {
        return Some("open".to_owned());
    }
    let has_screen = |name| env::var_os(name).is_some_and(|value| !value.is_empty());
    let is_there = has_screen("DISPLAY") || has_screen("WAYLAND_DISPLAY");
    is_there.then(|| "xdg-open".to_owned())
}

fn start(program: &str, file: &Path) -> bool {
    let quiet = Stdio::null;
    let status = Command::new(program)
        .arg(file)
        .stdin(quiet())
        .stdout(quiet())
        .stderr(quiet())
        .status();
    status.is_ok_and(|status| status.success())
}
