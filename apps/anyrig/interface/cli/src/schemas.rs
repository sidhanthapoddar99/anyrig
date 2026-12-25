//! The shape of every JSON answer, as files that other programs can test against. These tests compare them
//! with the code. The list of pages and the words of a form are the same in every anyrig of one version, so
//! they stand there whole. After a wanted change, write them again:
//! ANYRIG_WRITE_SCHEMAS=1 cargo test -p anyrig schemas

use std::{collections::BTreeMap, env, fs, path::Path};

use anyrig_actions::{
    accounts::{self, Checked},
    choose::Chosen,
    covers,
    end::Downed,
    everything::{Holding, Whose},
    extend::Extended,
    form::{Field, HOWS, how_paid, paid},
    jobs::{EndQuote, ExtendQuote, Job, KeptQuote, Saved, StartQuote, State, StepState},
    kept::{
        build::{BuildPlan, BuiltImage},
        copy::Copied,
        make::Kept,
        registry::Registry,
        remove::{Cleaned, Contents, Removal},
    },
    own::check::Trouble,
    prices::Prices,
    quota::Limits,
    regions::Regions,
    reserved,
    start::{Rented, RentedGroup},
    types::{Listing, Offered},
};
use anyrig_catalog::need::SHORT;
use anyrig_config::Project;
use anyrig_fleets::{fleet, model, pool};
use anyrig_inventory::{
    measure::{Measure, length, rhythm, unseen},
    samples::{Amount, Gap, Percent, RunSamples, SampleView, Summary},
    standing::OwnState,
    view::{ServiceView, Snapshot, Span},
};
use anyrig_jobs::{FetchedSave, JobList, JobShown, Tail};
use anyrig_money::{Bills, CreditChanged, Credits, Report, StillBilling};
use anyrig_service::{Entered, Live, PAGES, Pages};
use anyrig_types::{
    answer::{Envelope, Version},
    id::RecordId,
    money::Usd,
    server::Capacity,
};
use anyrig_usage::view::{RunReport, ServersUse};
use jiff::Timestamp;
use schemars::{Schema, schema_for};
use serde::Serialize;
use serde_json::{Value, json};

use crate::commands::{
    calls::Calls,
    clean::Emptied,
    config::Settings,
    cost::said::Costs,
    exec::Executed,
    forward::Opened,
    history::Past,
    image::Shown,
    jobs::{JobStarted, Printed, SaveList},
    kept::KeptList,
    ps::Listed,
    pull::Fetched,
    push::Sent,
    registry::{Images, Registries},
    report::Exported,
    run,
    samples::Sampled,
    serve::Serving,
    server::{Forgotten, Owned},
    status::{Ready, Rights},
    stop::Halted,
    uninstall::Uninstalled,
    update::Updated,
    web::WebOpened,
};

#[test]
fn the_schema_files_match_the_answers() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let all: [(&str, Schema); 82] = [
        ("version", schema_for!(Envelope<Version>)),
        ("up", schema_for!(Envelope<Rented>)),
        ("up-count", schema_for!(Envelope<RentedGroup>)),
        ("choose", schema_for!(Envelope<Chosen>)),
        ("ps", schema_for!(Envelope<Listed>)),
        ("extend", schema_for!(Envelope<Extended>)),
        ("down", schema_for!(Envelope<Downed>)),
        ("push", schema_for!(Envelope<Sent>)),
        ("pull", schema_for!(Envelope<Fetched>)),
        ("exec", schema_for!(Envelope<Executed>)),
        ("run", schema_for!(Envelope<run::Job>)),
        ("server", schema_for!(Envelope<Owned>)),
        ("server-forget", schema_for!(Envelope<Forgotten>)),
        ("own-servers", schema_for!(Envelope<Vec<Trouble>>)),
        ("stop", schema_for!(Envelope<Halted>)),
        ("clean", schema_for!(Envelope<Emptied>)),
        ("forward", schema_for!(Envelope<Opened>)),
        ("history", schema_for!(Envelope<Past>)),
        ("samples", schema_for!(Envelope<Sampled>)),
        ("jobs", schema_for!(Envelope<JobList>)),
        ("jobs-show", schema_for!(Envelope<JobShown>)),
        ("jobs-start", schema_for!(Envelope<JobStarted>)),
        ("jobs-output", schema_for!(Envelope<Printed>)),
        ("jobs-tail", schema_for!(Envelope<Tail>)),
        ("jobs-saves", schema_for!(Envelope<SaveList>)),
        ("jobs-fetch", schema_for!(Envelope<FetchedSave>)),
        ("status", schema_for!(Envelope<Ready>)),
        ("status-policy", schema_for!(Envelope<Rights>)),
        ("cost-not-known", schema_for!(Envelope<Costs>)),
        ("types", schema_for!(Envelope<Listing>)),
        ("regions", schema_for!(Envelope<Regions>)),
        ("prices", schema_for!(Envelope<Prices>)),
        ("status-calls", schema_for!(Envelope<Calls>)),
        ("quotas", schema_for!(Envelope<Limits>)),
        ("reserved", schema_for!(Envelope<reserved::Listing>)),
        ("accounts", schema_for!(Envelope<Vec<Checked>>)),
        ("everything", schema_for!(Envelope<Vec<Holding>>)),
        ("cost", schema_for!(Envelope<Report>)),
        ("bill", schema_for!(Envelope<Bills>)),
        ("still-billing", schema_for!(Envelope<StillBilling>)),
        ("credits", schema_for!(Envelope<Credits>)),
        ("credit-changed", schema_for!(Envelope<CreditChanged>)),
        ("report-file", schema_for!(Envelope<Exported>)),
        ("report-saved", schema_for!(Envelope<Saved>)),
        ("usage", schema_for!(Envelope<ServersUse>)),
        ("run-use", schema_for!(Envelope<RunReport>)),
        ("config-show", schema_for!(Envelope<Settings>)),
        ("serve", schema_for!(Envelope<Serving>)),
        ("web", schema_for!(Envelope<WebOpened>)),
        ("service", schema_for!(Envelope<ServiceView>)),
        ("update", schema_for!(Envelope<Updated>)),
        ("uninstall", schema_for!(Envelope<Uninstalled>)),
        ("pages", schema_for!(Envelope<Pages>)),
        ("snapshot", schema_for!(Envelope<Snapshot>)),
        ("sign-in", schema_for!(Envelope<Entered>)),
        ("live", schema_for!(Envelope<Live>)),
        ("job", schema_for!(Envelope<Job>)),
        ("start-quote", schema_for!(Envelope<StartQuote>)),
        ("offers", schema_for!(Envelope<Vec<Offered>>)),
        ("extend-quote", schema_for!(Envelope<ExtendQuote>)),
        ("end-quote", schema_for!(Envelope<EndQuote>)),
        // Buckets, snapshots, images and registries. Making one, keeping it longer and a quote give the same answer.
        ("kept-list", schema_for!(Envelope<KeptList>)),
        ("kept", schema_for!(Envelope<Kept>)),
        ("kept-rm", schema_for!(Envelope<Removal>)),
        ("bucket-show", schema_for!(Envelope<Contents>)),
        ("bucket-copy", schema_for!(Envelope<Copied>)),
        ("bucket-clean", schema_for!(Envelope<Cleaned>)),
        ("image-plan", schema_for!(Envelope<BuildPlan>)),
        ("image-build", schema_for!(Envelope<BuiltImage>)),
        ("image-show", schema_for!(Envelope<Shown>)),
        ("registry-ls", schema_for!(Envelope<Registries>)),
        ("registry-show", schema_for!(Envelope<Images>)),
        ("kept-quote", schema_for!(Envelope<KeptQuote>)),
        ("registries", schema_for!(Envelope<Vec<Registry>>)),
        ("fleets", schema_for!(Envelope<fleet::Listed>)),
        ("fleet", schema_for!(Envelope<fleet::Shown>)),
        ("fleet-plan", schema_for!(Envelope<fleet::PlanView>)),
        ("pools", schema_for!(Envelope<pool::Listed>)),
        ("pool-plan", schema_for!(Envelope<pool::PlanView>)),
        ("models", schema_for!(Envelope<model::Listed>)),
        ("model", schema_for!(Envelope<model::Shown>)),
        ("model-plan", schema_for!(Envelope<model::PlanView>)),
    ];
    for (name, schema) in &all {
        compare(&folder.join(format!("{name}.json")), schema);
    }
    let files = fs::read_dir(folder)
        .expect("the folder")
        .filter(|one| one.as_ref().is_ok_and(|one| one.path().is_file()));
    assert_eq!(files.count(), all.len(), "a schema of no answer is left");
}

#[test]
fn the_page_list_file_matches_the_pages() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/samples/pages.json");
    compare(&path, &Envelope::new(Ok(PAGES)));
}

/// Every screen draws its form and its work with these words.
#[test]
fn the_words_file_matches_the_words() {
    let field =
        |field: Field| json!({"field": field, "title": field.title(), "help": field.help()});
    let capacities = [Capacity::OnDemand, Capacity::Spot];
    let capacity = |it: Capacity| json!({"is": it, "word": paid(it)});
    let states = [
        State::Running,
        State::Stopping,
        State::Done,
        State::Stopped,
        State::Failed,
    ];
    let state = |it: State| json!({"is": it, "word": it.word()});
    let spans = [Span::Day, Span::Month];
    let covered = |it: Span| {
        json!([
            covers(None, None, it),
            covers(Some("work"), None, it),
            covers(None, Some("loom"), it)
        ])
    };
    let ready = |it: accounts::State| json!({"is": it, "word": it.word()});
    let whose = |it: Whose| json!({"is": it, "word": it.word(), "means": it.means()});
    let own = |it: OwnState| json!({"is": it, "word": it.word()});
    let project = Project {
        file: "/code/loom/anyrig.toml".to_owned(),
        name: "loom".to_owned(),
        providers: vec!["aws".to_owned(), "vast".to_owned()],
        region: Some("us-east-1".to_owned()),
        day: Some(Usd::from_micros(5_000_000)),
        hours: Some(4),
        image: None,
        labels: BTreeMap::new(),
    };
    let words = json!({
        "fields": Field::ALL.map(field),
        "capacities": capacities.map(capacity),
        "hows": HOWS.map(|it| json!({"is": it, "word": how_paid(it)})),
        "states": states.map(state),
        "steps": [StepState::ToDo, StepState::Now, StepState::Done, StepState::NotDone],
        "covers": spans.map(covered),
        "accounts": accounts::State::ALL.map(ready),
        "whose": Whose::ALL.map(whose),
        "need": SHORT,
        "own_servers": OwnState::ALL.map(own),
        "project": {"says": project.text(), "file": project},
        "samples": measured(),
    });
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/samples/words.json");
    compare(&path, &words);
}

/// A run with a gap, and the words that stand around its charts.
fn measured() -> Value {
    let at = |second: i64| Timestamp::from_second(1_798_207_200 + second).expect("a time");
    let sample = |second: u32, share: f64, amount: u64| SampleView {
        at: at(second.into()),
        second,
        seen_seconds: 1,
        cpu_percent: share,
        memory_bytes: amount,
        disk_read_bytes_per_second: Some(0),
        disk_written_bytes_per_second: Some(amount / 1000),
        received_bytes_per_second: Some(amount / 7),
        sent_bytes_per_second: Some(12),
        gpu_percent: Some(share),
        gpu_memory_bytes: Some(amount),
    };
    let share = |average, highest| Percent { average, highest };
    let amount = |average, highest| Amount { average, highest };
    let all = RunSamples {
        run: RecordId::from_parts(1, [1; 10]),
        server: RecordId::from_parts(1, [2; 10]),
        server_name: Some("loom-bench".to_owned()),
        command: vec!["make".to_owned()],
        started_at: at(0),
        ended_at: Some(at(9)),
        ended_by: None,
        may_still_run: false,
        from: at(0),
        step_seconds: 1,
        cores: Some(8),
        memory_total_bytes: 32_000_000_000,
        gpus: Some(1),
        gpu_memory_total_bytes: Some(24_000_000_000),
        summary: Some(Summary {
            cpu_percent: share(4.2, 97.4),
            memory_bytes: amount(1_500_000_000, 12_000_000_000),
            disk_read_bytes_per_second: Some(amount(0, 0)),
            disk_written_bytes_per_second: Some(amount(1_500_000, 12_000_000)),
            received_bytes_per_second: Some(amount(214_285_714, 1_714_285_714)),
            sent_bytes_per_second: Some(amount(12, 12)),
            gpu_percent: Some(share(9.96, 100.0)),
            gpu_memory_bytes: Some(amount(999, 1000)),
        }),
        samples: vec![
            sample(1, 3.0, 2_000_000_000),
            sample(8, 97.4, 12_000_000_000),
        ],
        gaps: vec![Gap {
            from: at(1),
            to: at(7),
            after_second: 1,
            seconds: 6,
        }],
        not_known: vec!["It does not say how warm it is.".to_owned()],
    };
    let summary = all.summary.expect("it has one");
    let charts = Measure::ALL.map(|it| {
        json!({"is": it, "title": it.title(), "limit": it.limit(&all), "most": it.most(&all), "top": it.text(it.top(&all)), "figures": it.figures(&summary)})
    });
    json!({"charts": charts, "length": length(&all), "rhythm": rhythm(&all), "unseen": unseen(&all), "run": all})
}

fn compare(path: &Path, answer: &impl Serialize) {
    let new = serde_json::to_string_pretty(answer).expect("it is JSON") + "\n";
    if env::var_os("ANYRIG_WRITE_SCHEMAS").is_some() {
        fs::create_dir_all(path.parent().expect("a folder")).expect("made");
        fs::write(path, &new).expect("written");
    }
    assert_eq!(
        fs::read_to_string(path).unwrap_or_default(),
        new,
        "{} is out of date",
        path.display()
    );
}
