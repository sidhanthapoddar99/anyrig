//! The samples of a run: when they are asked for, and what is said about them.

use anyrig_types::{
    cause::{Cause, Refusal},
    record::EndedBy,
};
use crossterm::event::KeyCode::{Down, End, Enter, Esc, Home, PageDown};
use jiff::SignedDuration;

use super::{
    samples::{self, looks},
    stage::Stage,
    sweep::{SIZES, fits},
};
use crate::app::{
    msg::{Effect, Msg},
    work::{Answer, Ask},
};

fn asked(effects: &[Effect]) -> Option<(u64, String)> {
    effects.iter().find_map(|effect| match effect {
        Effect::Ask { number, ask } => match &**ask {
            Ask::Samples(run) => Some((*number, run.to_string())),
            _ => None,
        },
        _ => None,
    })
}

fn hears(stage: &mut Stage, number: u64, answer: Answer) -> Vec<Effect> {
    let answer = Box::new(answer);
    stage.app.take(Msg::Heard { number, answer })
}

/// The run that broke off, opened.
fn opened(size: (u16, u16)) -> (Stage, u64) {
    let mut stage = Stage::new(samples::full(), size, "runs/commands");
    assert_eq!(asked(&stage.key(End)), None, "a list asks for no samples");
    let (number, run) = asked(&stage.key(Enter)).expect("it asks");
    assert_eq!(run, looks::samples(false).run.to_string());
    (stage, number)
}

#[test]
fn a_gap_is_drawn_as_one_and_said() {
    let (mut stage, number) = opened((120, 60));
    stage.shows("Reading its samples.");
    let all = Box::new(looks::samples(false));
    assert_eq!(hears(&mut stage, number, Answer::Samples(Ok(all))), []);
    for words in [
        "100 samples, one a second",
        "20s, in 1 gap",
        "average 44 %, highest 87 %",
        "of 8 cores",
        "of 32.0 GB",
        "0s ",
        " 2m 00s",
    ] {
        stage.shows(words);
    }
    let text = stage.text();
    let hatched = text.lines().filter(|line| line.contains("░░"));
    assert!(hatched.count() > 4, "{text}");
    assert!(!stage.has("GPU"), "{text}");
}

#[test]
fn a_run_that_has_none_says_nothing_and_asks_nothing() {
    let mut stage = Stage::new(samples::full(), (120, 40), "runs/commands");
    stage.key(Down);
    assert_eq!(asked(&stage.key(Enter)), None);
    assert!(!stage.has("What its server did"));
}

/// The samples of a run that goes on are read again and again, and never twice at once.
#[test]
fn a_run_that_goes_on_is_asked_for_again_and_one_that_ended_is_not() {
    let mut stage = Stage::new(samples::full(), (120, 40), "runs/commands");
    let (number, _) = asked(&stage.key(Enter)).expect("it asks");
    let later = |seconds| Msg::Tick(samples::now() + SignedDuration::from_secs(seconds));
    assert_eq!(asked(&stage.app.take(later(3))), None, "it waits already");
    let mut all = looks::samples(false);
    all.ended_at = None;
    let answer = Answer::Samples(Ok(Box::new(all.clone())));
    assert_eq!(hears(&mut stage, number, answer), []);
    assert_eq!(asked(&stage.app.take(later(4))), None);
    let (number, _) = asked(&stage.app.take(later(5))).expect("it asks again");
    // What was there stays while it is asked, and also beside a refusal.
    stage.shows("100 samples");
    let refusal = Refusal::new(Cause::Busy, "The database is busy", "Try it again");
    let again = hears(&mut stage, number, Answer::Samples(Err(refusal)));
    assert_eq!(again, [], "a refusal hurries nothing");
    stage.shows("100 samples");
    stage.shows("The database is busy");

    // It ended meanwhile, and then nothing more comes.
    let mut home = samples::full();
    home.runs[0].ended_at = Some(home.read_at);
    home.read_at += SignedDuration::from_secs(1);
    let effects = stage.app.take(Msg::Read(Ok(Box::new(home))));
    let (number, _) = asked(&effects).expect("the last ones");
    all.ended_at = Some(samples::now());
    hears(&mut stage, number, Answer::Samples(Ok(Box::new(all))));
    assert_eq!(asked(&stage.app.take(later(900))), None);
}

/// The time in its record is only when somebody found out that it is over.
#[test]
fn a_run_whose_end_nobody_saw_has_no_end_and_no_length() {
    let mut home = samples::full();
    home.runs.truncate(1);
    let run = &mut home.runs[0];
    (run.exit_code, run.ended_at) = (None, None);
    run.may_still_run = true;
    let mut stage = Stage::new(home.clone(), (120, 40), "runs/commands");
    stage.shows("? may run");
    stage.shows("not known");
    // Its samples stay as they are, so they are asked for once.
    stage.key(Enter);
    let much_later = Msg::Tick(samples::now() + SignedDuration::from_mins(15));
    assert_eq!(asked(&stage.app.take(much_later)), None);

    let run = &mut home.runs[0];
    run.may_still_run = false;
    run.ended_by = Some(EndedBy::Restart);
    run.ended_at = Some(home.read_at);
    let stage = Stage::new(home, (120, 40), "runs/commands");
    let line = stage.text();
    let line = line.lines().find(|line| line.contains("? not known"));
    let line = line.expect("its line");
    assert_eq!(line.matches("not known").count(), 2, "{line}");
}

#[test]
fn an_answer_about_another_run_is_not_shown() {
    let (mut stage, number) = opened((120, 40));
    stage.key(Esc);
    stage.key(Home);
    stage.key(Enter);
    stage.shows("Reading its samples.");
    let all = Box::new(looks::samples(false));
    hears(&mut stage, number, Answer::Samples(Ok(all)));
    stage.shows("Reading its samples.");
}

/// Also with the largest numbers that a server could send, with a single sample, and with nothing yet.
#[test]
fn no_chart_leaves_its_box_in_any_window() {
    let whole = looks::samples(true);
    let mut huge = whole.clone();
    huge.memory_total_bytes = 1;
    for one in &mut huge.samples {
        one.sent_bytes_per_second = Some(u64::MAX);
        one.memory_bytes = u64::MAX;
        one.cpu_percent = 100_000.0;
    }
    huge.gaps[0].seconds = u32::MAX - 50;
    let mut single = whole.clone();
    single.samples.truncate(1);
    single.gaps.clear();
    let mut none = single.clone();
    none.samples.clear();
    let mut nothing = none.clone();
    nothing.summary = None;
    for size in SIZES {
        for (what, all) in [
            ("whole", &whole),
            ("huge", &huge),
            ("single", &single),
            ("none", &none),
            ("nothing", &nothing),
        ] {
            let (mut stage, number) = opened(size);
            hears(
                &mut stage,
                number,
                Answer::Samples(Ok(Box::new(all.clone()))),
            );
            for key in [Home, PageDown, PageDown, End] {
                stage.key(key);
                fits(&stage, &format!("{what} at {size:?} after {key:?}"));
            }
        }
    }
}
