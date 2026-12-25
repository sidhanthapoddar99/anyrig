//! The loop, with a screen and numbers made for the test.

use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use anyrig_actions::{form::Form, jobs::Job};
use anyrig_inventory::view::Snapshot;
use anyrig_types::cause::Refusal;
use crossterm::event::KeyCode::{self, Char, Enter};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use serde_json::Value;

use super::{Links, Mail, Source, deal_with, turn};
use crate::{
    app::{
        App, Terminal,
        msg::{Effect, Msg},
        work::{Answer, Ask},
    },
    terminal::Screen,
    testing::samples,
    theme::Depth,
};

/// Reading takes this long, and every change is written down.
#[derive(Default)]
struct Numbers {
    slow: Duration,
    reads: AtomicUsize,
    changes: Mutex<Vec<String>>,
    asks: Mutex<Vec<Ask>>,
}

/// Work that never changes.
fn quiet() -> Receiver<()> {
    channel().1
}

impl Source for Numbers {
    fn read(&self) -> Result<Snapshot, Refusal> {
        thread::sleep(self.slow);
        self.reads.fetch_add(1, Ordering::SeqCst);
        let mut snapshot = samples::full();
        snapshot.read_at = Timestamp::now();
        Ok(snapshot)
    }

    fn change(&self, key: &str, new: &Value) -> Result<(), Refusal> {
        let line = format!("{key} {new}");
        self.changes.lock().expect("a list").push(line);
        Ok(())
    }

    fn ask(&self, ask: Ask) -> Answer {
        thread::sleep(self.slow);
        self.asks.lock().expect("a list").push(ask);
        Answer::Told(Ok(()))
    }

    fn jobs(&self) -> Vec<Job> {
        Vec::new()
    }
}

#[derive(Default)]
struct Drawn {
    pages: Vec<String>,
    taken_again: usize,
}

impl Screen for Drawn {
    fn draw(&mut self, app: &App) -> io::Result<()> {
        self.pages.push(app.page().id.to_owned());
        Ok(())
    }

    fn pause(&mut self) -> io::Result<()> {
        self.take_again()
    }

    fn take_again(&mut self) -> io::Result<()> {
        self.taken_again += 1;
        Ok(())
    }

    fn mouse(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

fn app() -> App {
    app_since(Timestamp::now())
}

fn app_since(now: Timestamp) -> App {
    let terminal = Terminal {
        depth: Depth::Full,
        ground: None,
        size: (120, 40),
    };
    App::new(terminal, TimeZone::UTC, now, (0, 0), "k".to_owned())
}

fn key(code: KeyCode) -> Mail {
    Mail::Said(Msg::Key(code.into()))
}

fn press(mail: &Sender<Mail>, keys: &str) {
    for c in keys.chars() {
        mail.send(key(Char(c))).expect("a screen");
    }
}

/// Runs the loop until `keys`, sent from the start, end it.
fn run(numbers: &Arc<Numbers>, keys: &str) -> Drawn {
    let (mut links, mail, inbox) = Links::with(numbers.clone(), quiet()).expect("threads");
    let (mut app, mut screen) = (app(), Drawn::default());
    press(&mail, keys);
    turn(&mut app, &mut screen, &mut links, &inbox).expect("a good end");
    screen
}

#[test]
fn a_slow_read_never_holds_up_a_key() {
    let numbers = Arc::new(Numbers {
        slow: Duration::from_secs(5),
        ..Numbers::default()
    });
    let began = Instant::now();
    run(&numbers, "2q");
    assert!(began.elapsed() < Duration::from_secs(2));
}

#[test]
fn keys_come_before_the_numbers_that_wait_with_them() {
    let (mut links, ..) = Links::with(Arc::new(Numbers::default()), quiet()).expect("threads");
    let (mut app, mut screen) = (app(), Drawn::default());
    let mails = vec![
        Mail::Said(Msg::Read(Ok(Box::new(samples::full())))),
        key(Char('2')),
        key(Char('q')),
    ];
    let ended = deal_with(mails, &mut app, &mut screen, &mut links).expect("no failure");
    assert!(ended);
    assert!(app.snapshot.is_none(), "the numbers came before the key");
    assert_eq!(app.section().id, "servers");
}

#[test]
fn many_keys_at_once_are_drawn_once() {
    let numbers = Arc::new(Numbers {
        slow: Duration::from_secs(5),
        ..Numbers::default()
    });
    let (mut links, mail, inbox) = Links::with(numbers, quiet()).expect("threads");
    let (mut app, mut screen) = (app(), Drawn::default());
    press(&mail, "23456789");
    let later = mail.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        press(&later, "q");
    });
    turn(&mut app, &mut screen, &mut links, &inbox).expect("a good end");
    // Once for all the keys, and at most once more because a second passed.
    assert!(screen.pages.len() <= 2, "{:?}", screen.pages);
}

#[test]
fn an_idle_screen_is_drawn_about_once_a_second() {
    let numbers = Arc::new(Numbers {
        slow: Duration::from_secs(9),
        ..Numbers::default()
    });
    let (mut links, mail, inbox) = Links::with(numbers, quiet()).expect("threads");
    let (mut app, mut screen) = (app(), Drawn::default());
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(2500));
        press(&mail, "q");
    });
    turn(&mut app, &mut screen, &mut links, &inbox).expect("a good end");
    assert!(
        (2..=4).contains(&screen.pages.len()),
        "{}",
        screen.pages.len()
    );
}

/// The samples of a run that goes on, and a price that got old.
#[test]
fn what_only_the_clock_asks_for_is_asked() {
    let numbers = Arc::new(Numbers::default());
    let (mut links, mail, inbox) = Links::with(numbers.clone(), quiet()).expect("threads");
    let mut app = app_since(Timestamp::now() - SignedDuration::from_secs(60));
    app.take(Msg::Read(Ok(Box::new(samples::full()))));
    app.take(Msg::Key(Char('3').into()));
    let opened = app.take(Msg::Key(Enter.into()));
    let [Effect::Ask { number, .. }] = &opened[..] else {
        panic!("it asks for the samples: {opened:?}");
    };
    let answer = Answer::Samples(Err(Refusal::internal("none yet")));
    app.take(Msg::Heard {
        number: *number,
        answer: Box::new(answer),
    });
    press(&mail, "q");
    turn(&mut app, &mut Drawn::default(), &mut links, &inbox).expect("a good end");
    let end = Instant::now() + Duration::from_secs(20);
    let is_asked = || matches!(numbers.asks.lock().expect("a list")[..], [Ask::Samples(_)]);
    while !is_asked() {
        assert!(Instant::now() < end, "nobody asked again");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn numbers_that_nobody_takes_do_not_pile_up() {
    let numbers = Arc::new(Numbers::default());
    let (links, _mail, inbox) = Links::with(numbers.clone(), quiet()).expect("threads");
    let end = Instant::now() + Duration::from_secs(20);
    while numbers.reads.load(Ordering::SeqCst) < 5 && Instant::now() < end {
        links.read_now();
        thread::sleep(Duration::from_millis(5));
    }
    assert!(numbers.reads.load(Ordering::SeqCst) >= 5);
    assert_eq!(inbox.try_iter().count(), 1);
    assert!(links.numbers().is_some());
    assert!(links.numbers().is_none());
}

#[test]
fn a_change_reaches_the_config_and_its_answer_the_screen() {
    let numbers = Arc::new(Numbers::default());
    let (mut links, _mail, inbox) = Links::with(numbers.clone(), quiet()).expect("threads");
    links.change("tui.mouse", Value::Bool(false));
    let (mut app, mut screen) = (app(), Drawn::default());
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let mail = inbox
            .recv_timeout(Duration::from_secs(20))
            .expect("an answer");
        let is_the_answer = matches!(mail, Mail::Said(Msg::Changed(Ok(Ok(_)))));
        deal_with(vec![mail], &mut app, &mut screen, &mut links).expect("no failure");
        if is_the_answer {
            break;
        }
        assert!(Instant::now() < end);
    }
    let changes = numbers.changes.lock().expect("a list").clone();
    assert_eq!(changes, ["tui.mouse false"]);
}

#[test]
fn every_mode_is_taken_again_when_the_program_goes_on() {
    let (mut links, ..) = Links::with(Arc::new(Numbers::default()), quiet()).expect("threads");
    let (mut app, mut screen) = (app(), Drawn::default());
    deal_with(vec![Mail::GoOn], &mut app, &mut screen, &mut links).expect("no failure");
    assert_eq!((screen.taken_again, screen.pages.len()), (1, 1));
    assert!(deal_with(vec![Mail::End], &mut app, &mut screen, &mut links).expect("no failure"));
}

/// A person types faster than a provider answers, and each letter gives another price.
#[test]
fn only_the_last_of_many_prices_is_asked_for_and_nothing_else_waits_for_it() {
    let numbers = Arc::new(Numbers::default());
    let (links, _mail, inbox) = Links::with(numbers.clone(), quiet()).expect("threads");
    let typed = |text: &str| Form {
        server_type: text.to_owned(),
        ..Form::default()
    };
    for (number, text) in (1..).zip(["t", "t3", "t3.small"]) {
        links.ask(number, Ask::QuoteStart(typed(text)));
    }
    links.ask(9, Ask::Stop("k".to_owned()));
    let mut heard = Vec::new();
    while heard.len() < 2 {
        let mail = inbox
            .recv_timeout(Duration::from_secs(20))
            .expect("an answer");
        if let Mail::Said(Msg::Heard { number, .. }) = mail {
            heard.push(number);
        }
    }
    assert_eq!(heard, [9, 3]);
    let asks = numbers.asks.lock().expect("a list").clone();
    assert_eq!(
        asks,
        [
            Ask::Stop("k".to_owned()),
            Ask::QuoteStart(typed("t3.small"))
        ]
    );
}
