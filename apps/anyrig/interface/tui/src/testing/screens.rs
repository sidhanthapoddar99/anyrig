//! Kept screens, for a person to read and to see in a change what became different. After a wanted change,
//! write them again with `ANYRIG_WRITE_SCREENS=1 cargo test -p anyrig-tui screens`.

use std::{env, fs, path::Path};

use crossterm::event::KeyCode::{Down, End, Enter, Esc, PageDown};

use anyrig_actions::jobs::State;
use anyrig_fleets::fleet::{FleetState, MemberState};

use super::{
    samples::{self, alone, going, looks, work},
    stage::Stage,
};
use crate::app::{
    msg::{Effect, Msg},
    work::Answer,
};

fn check(name: &str, stage: &Stage) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("screens");
    let file = folder.join(format!("{name}.txt"));
    let now = stage.text();
    if env::var_os("ANYRIG_WRITE_SCREENS").is_some() {
        fs::create_dir_all(&folder).expect("a folder");
        fs::write(&file, &now).expect("written");
        return;
    }
    let kept = fs::read_to_string(&file).unwrap_or_default();
    assert!(
        kept == now,
        "{name} is not as it was kept. If that is wanted, write the screens again:\n\
         ANYRIG_WRITE_SCREENS=1 cargo test -p anyrig-tui screens\n\n{now}"
    );
}

const PAGES: [&str; 16] = [
    "overview",
    "servers/running",
    "servers/past",
    "servers/start",
    "servers/groups",
    "runs/commands",
    "spending/cost",
    "spending/limits",
    "accounts/cloud",
    "settings/general",
    "settings/limits",
    "settings/project",
    "health",
    "health/service",
    "help",
    "nodes/sharing",
];

#[test]
fn the_pages_look_as_they_were_kept() {
    for (width, height) in [(80, 24), (120, 40)] {
        for page in PAGES {
            let stage = Stage::new(samples::full(), (width, height), page);
            let name = page.replace('/', "-");
            check(&format!("{width}x{height}-{name}"), &stage);
        }
    }
}

#[test]
fn a_new_computer_a_wrong_file_and_what_is_opened_look_as_they_were_kept() {
    check(
        "120x40-new-computer",
        &Stage::new(samples::empty(), (120, 40), "overview"),
    );
    check(
        "120x40-wrong-file",
        &Stage::new(samples::wrong_file(), (120, 40), "settings/limits"),
    );
    for (size, name) in [((80, 24), "80x24"), ((120, 40), "120x40")] {
        for page in ["health/service", "servers", "overview"] {
            let stage = Stage::new(samples::wrong_file(), size, page);
            let page = page.replace('/', "-");
            check(&format!("{name}-{page}-not-watched"), &stage);
        }
    }
    let mut stage = Stage::new(samples::full(), (120, 40), "servers");
    stage.key(Enter);
    check("120x40-server", &stage);
    let mut stage = Stage::new(samples::full(), (120, 40), "runs/commands");
    stage.key(Enter);
    check("120x40-command", &stage);
    let mut stage = Stage::new(samples::full(), (200, 60), "servers");
    stage.key(Down);
    check("200x60-servers-running", &stage);
    let mut stage = Stage::new(samples::full(), (120, 40), "settings");
    stage.key(Enter);
    check("120x40-choosing-colours", &stage);
}

#[test]
fn what_the_providers_say_looks_as_it_was_kept() {
    for size in [(80, 24), (120, 40), (200, 60)] {
        let check =
            |name: &str, stage: &Stage| check(&format!("{}x{}-{name}", size.0, size.1), stage);
        let stage = |page: &str, answer: Answer| {
            let mut stage = Stage::new(samples::full(), size, page);
            stage.hears(answer);
            stage
        };
        let types = || Answer::Types(Ok(looks::types()));
        let mut found = stage("catalog/types", types());
        check("types", &found);
        found.keys("/cpus=32,mem=64G");
        check("types-by-need", &found);
        let mut accounts = stage("accounts/cloud", Answer::Accounts(Ok(looks::accounts())));
        check("accounts-asked", &accounts);
        accounts.key(Enter);
        check("account-asked", &accounts);
        let mut all = stage("servers/all", Answer::Everything(Ok(looks::everything())));
        check("everything", &all);
        all.key(Down);
        all.key(Enter);
        check("everything-one", &all);
        for has_gpu in [false, true] {
            let mut run = Stage::new(samples::full(), size, "runs/commands");
            run.key(End);
            let asked = run.key(Enter);
            let samples = Box::new(looks::samples(has_gpu));
            answer(&mut run, &asked, Answer::Samples(Ok(samples)));
            check(if has_gpu { "samples-gpu" } else { "samples" }, &run);
            run.key(PageDown);
            check(
                if has_gpu {
                    "samples-gpu-below"
                } else {
                    "samples-below"
                },
                &run,
            );
        }
        let mut jobs = stage("runs/jobs", Answer::Background(Ok(alone::jobs())));
        check("jobs", &jobs);
        jobs.key(Enter);
        check("jobs-one", &jobs);
        let mut group = Stage::new(samples::full(), size, "servers/groups");
        group.key(Enter);
        check("group", &group);
        let mut quotas = stage("catalog/quotas", Answer::Quotas(Ok(looks::quotas())));
        check("quotas", &quotas);
        quotas.key(Enter);
        check("quotas-one", &quotas);
        let reserved = Answer::Reserved(Ok(looks::reserved()));
        check("reserved", &stage("catalog/reserved", reserved));
        for page in ["settings/project", "servers/start", "spending/limits"] {
            let stage = Stage::new(samples::in_a_project(), size, page);
            check(&format!("project-{}", page.replace('/', "-")), &stage);
        }
    }
}

#[test]
fn fleets_pools_and_models_look_as_they_were_kept() {
    for size in [(80, 24), (120, 40), (200, 60)] {
        for (name, answer) in [
            ("fleets", Answer::Fleets(Ok(going::fleets()))),
            ("pools", Answer::Pools(Ok(going::pools()))),
            ("models", Answer::Models(Ok(going::models()))),
        ] {
            let mut stage = Stage::new(samples::full(), size, &format!("servers/{name}"));
            stage.hears(answer);
            let name = format!("{}x{}-{name}", size.0, size.1);
            check(&name, &stage);
            stage.key(Enter);
            check(&format!("{name}-one"), &stage);
        }
    }
}

/// It ended sooner than it was allowed to, so the end that it was given says nothing any more.
#[test]
fn a_fleet_that_is_gone_has_no_end_that_is_still_to_come() {
    let mut listed = going::fleets();
    let fleet = &mut listed.fleets[0];
    fleet.state = FleetState::Gone;
    for member in &mut fleet.members {
        member.state = MemberState::Ended;
    }
    let mut stage = Stage::new(samples::full(), (120, 60), "servers/fleets");
    stage.hears(Answer::Fleets(Ok(listed)));
    assert!(!stage.has("2h 00m"), "{}", stage.text());
    stage.key(Enter);
    stage.shows("Never more than");
    stage.shows("over");
    assert!(!stage.has("2h 00m"), "{}", stage.text());
    assert!(!stage.has("in 2 h"), "{}", stage.text());
}

/// Gives the answer to the question that these keys asked.
fn answer(stage: &mut Stage, asked: &[Effect], answer: Answer) {
    let number = asked.iter().rev().find_map(|effect| match effect {
        Effect::Ask { number, .. } => Some(*number),
        _ => None,
    });
    stage.app.take(Msg::Heard {
        number: number.expect("a question"),
        answer: Box::new(answer),
    });
}

/// The form with a type, a time and a name, and its price.
fn filled(size: (u16, u16)) -> Stage {
    let mut stage = Stage::new(samples::full(), size, "servers/start");
    stage.key(Down);
    stage.key(Enter);
    stage.keys("t3.small");
    stage.key(Enter);
    for _ in 0..5 {
        stage.key(Down);
    }
    stage.key(Enter);
    stage.keys("2h");
    stage.key(Enter);
    stage.key(Enter);
    let asked = stage.keys("render-7");
    answer(
        &mut stage,
        &asked,
        Answer::Quote(Ok(Box::new(work::start()))),
    );
    stage
}

#[test]
fn a_start_an_extension_and_an_end_look_as_they_were_kept() {
    for (width, height) in [(80, 24), (120, 40)] {
        let check = |name: &str, stage: &Stage| check(&format!("{width}x{height}-{name}"), stage);
        let mut stage = filled((width, height));
        check("start-typing", &stage);
        stage.key(Enter);
        stage.key(End);
        check("start-ready", &stage);
        stage.key(Enter);
        check("start-sure", &stage);

        let servers = || Stage::new(samples::full(), (width, height), "servers");
        let mut stage = servers();
        stage.keys("jjj");
        assert_eq!(stage.selected(), samples::full().servers[3].id.to_string());
        stage.keys("e");
        check("longer-empty", &stage);
        let asked = stage.keys("1h");
        answer(
            &mut stage,
            &asked,
            Answer::Quote(Ok(Box::new(work::longer()))),
        );
        check("longer", &stage);
        stage.key(Enter);
        check("longer-sure", &stage);
        stage.key(Esc);
        stage.key(Esc);
        let asked = stage.keys("x");
        let quote = work::end(&[("loom-bench", 4)]);
        answer(&mut stage, &asked, Answer::EndQuote(Ok(quote)));
        check("end", &stage);
        stage.keys("loom-bench");
        check("end-typed", &stage);

        let mut stage = servers();
        stage.keys("jj j ");
        let asked = stage.keys("x");
        let quote = work::end(&[("atlas-train", 3), ("loom-bench", 4)]);
        answer(&mut stage, &asked, Answer::EndQuote(Ok(quote)));
        check("end-two", &stage);

        for (name, state) in [("at-work", State::Running), ("failed", State::Failed)] {
            let mut stage = servers();
            stage.app.take(Msg::Jobs(vec![work::job(state)]));
            check(&format!("{name}-beside"), &stage);
            stage.key(End);
            stage.key(Enter);
            check(name, &stage);
        }
    }
}
