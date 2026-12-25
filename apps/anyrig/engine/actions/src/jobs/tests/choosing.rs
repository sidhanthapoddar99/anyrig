//! What a choice counts and what it leaves out: over several accounts, with the quotas, the free places and the
//! person's own servers beside it. The second account of these tests has a cloud of its own.

use anyrig_fake::{Market, UNIT};
use anyrig_provider_contract::Provider;
use anyrig_types::cause::Refusal;

use super::*;
use crate::{
    choose::Chosen,
    engine::Engine,
    jobs::JobSearch,
    start::{Rental, unseen},
};

const TWO_ACCOUNTS: &str = "caps.day = 50\n[servers.nas]\nssh = \"sid@nas\"\n[servers.shed]\nssh = \
                            \"sid@shed\"\nusd_per_hour = 0.1\n[accounts.far]\nprovider = \"fake\"\nprofile = \
                            \"far\"\nregion = \"nowhere-1\"\n";

fn far_from(home: &Home) -> Fake {
    let folder = home.root().join("far");
    std::fs::create_dir_all(&folder).expect("made");
    Fake::at(&folder)
}

/// The login "far" opens another cloud.
fn open(
    _: &str,
    profile: &str,
    _: Option<&std::path::Path>,
    home: &Home,
) -> Result<Box<dyn Provider>, Refusal> {
    let cloud = match profile {
        "far" => far_from(home),
        _ => Fake::at(home.root()),
    };
    Ok(Box::new(cloud.with_login(profile)))
}

pub(super) fn two() -> (Rig, Fake) {
    let providers = Providers { open, ..PROVIDERS };
    let rig = Rig::with(TWO_ACCOUNTS, providers);
    rig.fake.rent_more_types();
    let far = far_from(&rig.home);
    (rig, far)
}

/// Two CPUs for two hours, over all accounts.
fn job(account: &str) -> JobSearch {
    JobSearch {
        need: "cpus=2,mem=2G".to_owned(),
        account: account.to_owned(),
        time: "2h".to_owned(),
        ..JobSearch::default()
    }
}

fn account(chosen: &Chosen) -> &str {
    chosen.machine.account.as_deref().expect("an account")
}

/// Why this account could not be asked, and what helps.
fn closed<'a>(chosen: &'a Chosen, name: &str) -> (&'a str, &'a str) {
    let all = &chosen.left_out.accounts;
    let its = all.iter().find(|one| one.account == name);
    let its = its.unwrap_or_else(|| panic!("{name} is not named: {all:?}"));
    (&its.why, &its.fix)
}

#[test]
fn the_number_on_a_form_is_the_one_that_is_set_aside_also_with_traffic_and_a_least_price() {
    let (rig, _) = two();
    let usd = |cents: u64| Usd::from_micros(cents * 10_000);
    rig.fake.costs_beside(usd(300), usd(1));
    for (account, count) in [("any", ""), ("work", ""), ("any", "2")] {
        let form = Form {
            account: account.to_owned(),
            server_type: "cpus=32,mem=64G".to_owned(),
            count: count.to_owned(),
            traffic_out: "100G".to_owned(),
            time: "1h".to_owned(),
            ..Form::default()
        };
        let quote = rig.jobs.quote_start(&form).expect("a quote");
        let chosen = quote.chosen.expect("anyrig chose");
        let servers = if count.is_empty() { 1 } else { 2 };
        // The least of $3.00 is more than the hour, and 100 GiB are $1.00.
        assert_eq!(quote.most, usd(400 * servers), "{account} {count}");
        assert_eq!(chosen.most, Some(quote.most), "one number for all");
        let says = |name: &str| {
            let its = quote.all.iter().find(|fact| fact.name == name);
            its.unwrap_or_else(|| panic!("no {name}: {:?}", quote.all))
                .value
                .clone()
        };
        assert!(says("Traffic out").contains("counted whole from the start"));
        assert!(says("Least it costs").contains("$3.00"));
        let filled = quote.form.expect("the whole form");
        let key = format!("{account}{count}");
        let begun = rig.jobs.start(&key, &filled, quote.most, None);
        begun.expect("it begins");
        let done = rig.result(&key);
        assert_eq!(done.state, State::Done, "{done:?}");
        let set_aside = done.servers.iter().map(|id| {
            let open = Store::open(&rig.home).and_then(|store| store.list(false));
            let open = open.expect("read").sound.into_iter();
            let mut its = open.filter_map(|one| match one.body {
                anyrig_types::record::Body::Reservation(its) if its.server == *id => {
                    Some(its.amount.micros())
                }
                _ => None,
            });
            its.next().expect("money is set aside")
        });
        assert_eq!(set_aside.sum::<u64>(), quote.most.micros());
    }
}

#[test]
fn the_machines_of_strangers_wait_until_somebody_allows_them() {
    let (rig, far) = two();
    far.be_a_market(Market::default());
    rig.fake.raise_price();
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&chosen), "work", "although the other is cheaper");
    let (why, fix) = closed(&chosen, "far");
    assert_eq!(why, "strangers");
    assert!(fix.contains("--account far") && fix.contains("anyrig.toml"));
    assert!(chosen.reason.contains("strangers"), "{}", chosen.reason);

    let named = rig.jobs.choose(&job("far")).expect("a choice");
    assert_eq!(account(&named), "far");
    // The project's own file allows it for everybody who works there.
    let file = rig.home.root().with_file_name("project");
    let text = "name = \"loom\"\nproviders = [\"fake\"]\n";
    std::fs::write(file.join("anyrig.toml"), text).expect("written");
    let allowed = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&allowed), "far");
}

#[test]
fn a_session_is_chosen_only_when_somebody_names_it_and_units_without_a_worth_never() {
    let (rig, far) = two();
    let _machines = far.work_over_a_link();
    rig.fake.raise_price();
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&chosen), "work");
    let (why, fix) = closed(&chosen, "far");
    assert_eq!(why, "session");
    assert!(fix.contains("--account far"), "{fix}");

    let named = rig.jobs.choose(&job("far")).expect("a choice");
    assert!(named.reason.contains("session"), "{}", named.reason);
    // The person's own rate is the price, in a list, in a choice and in a start.
    let config = files::read_private(&rig.home.config())
        .expect("read")
        .expect("it is there");
    let own = format!(
        "{}\n[rates]\ncolab-unit = 1\n",
        String::from_utf8(config.clone()).expect("a text")
    );
    files::write_private(&rig.home.config(), own.as_bytes()).expect("written");
    let dear = rig.jobs.choose(&job("far")).expect("a choice");
    let times = 1_000_000 / UNIT.micros();
    let before = named.most.expect("known").micros();
    assert_eq!(dear.most.expect("known").micros(), before * times);
    files::write_private(&rig.home.config(), &config).expect("written");

    far.hide_worth();
    let search = JobSearch {
        refresh: true,
        ..job("far")
    };
    let nobody = rig.jobs.choose(&search).expect_err("no price").refusal;
    assert_eq!(nobody.cause, Cause::CannotTell, "{nobody:?}");
}

#[test]
fn a_provider_without_an_answer_is_named_and_the_choice_does_not_look_complete() {
    let (rig, far) = two();
    far.make_trouble(Operation::Offers, Trouble::Offline);
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(closed(&chosen, "far").0, "no-answer");
    let says = &chosen.reason;
    assert!(says.contains("Not compared: far gave no"), "{says}");
    assert!(!says.contains("the cheapest that fits,"), "{says}");
}

#[test]
fn an_old_price_is_shown_and_never_chosen() {
    let (rig, far) = two();
    rig.fake.raise_price();
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&chosen), "far");
    for fake in [&rig.fake, &far] {
        fake.pass_time(SignedDuration::from_hours(25));
    }
    rig.a_while_later();
    far.make_trouble(Operation::Offers, Trouble::Offline);
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&chosen), "work", "although the old price is lower");
    assert!(
        chosen.left_out.counts.contains_key("too-old"),
        "{:?}",
        chosen.left_out
    );
    assert!(
        !chosen.reason.contains("the cheapest that fits,"),
        "{}",
        chosen.reason
    );
}

#[test]
fn a_full_quota_sends_the_job_elsewhere_and_an_old_answer_refuses_nobody() {
    let (rig, far) = two();
    rig.fake.raise_price();
    far.set_quota(TYPE, 1);
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&chosen), "far");
    // Somebody takes the last place. The answer from before does not know that, and a new one is asked for.
    far.set_quota(TYPE, 0);
    rig.a_while_later();
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&chosen), "work");
    assert_eq!(chosen.left_out.counts.get("quota-full"), Some(&1));
    // There is room again. What is kept of the quotas says that there is none, and nobody is refused for that.
    far.set_quota(TYPE, 1);
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&chosen), "far");
    // Where nobody can say it, the provider decides at the start.
    far.hide_quotas();
    rig.a_while_later();
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(account(&chosen), "far");
    let says = |note: &String| note.contains("quotas of far are not known");
    assert!(chosen.notes.iter().any(says), "{:?}", chosen.notes);
}

#[test]
fn a_free_place_goes_first_and_what_is_yours_stands_beside_it() {
    let (rig, far) = two();
    far.raise_price();
    let place = (Some(1), Some(0));
    far.reserve("capacity reservation", Some(TYPE), place, None);
    let chosen = rig.jobs.choose(&job("any")).expect("a choice");
    assert_eq!(
        (account(&chosen), chosen.why.as_str()),
        ("far", "paid-already")
    );
    assert_eq!(chosen.expected, Some(Usd::ZERO));
    assert_eq!(chosen.most.map(Usd::micros), Some(TWO_HOURS.micros() * 2));
    let own: Vec<_> = chosen
        .own_servers
        .iter()
        .map(|one| (one.name.as_str(), one.price.as_str()))
        .collect();
    assert_eq!(own, [("nas", "no price"), ("shed", "$0.10/h")]);
}

/// Money that a dead start holds is no riddle: the refusal says whose it is and how to free it.
#[test]
fn a_quote_that_a_leftover_stops_says_so() {
    let rig = Rig::new("caps.day = 1");
    rig.fake.make_trouble(Operation::Start, Trouble::LostAnswer);
    for _ in 0..50 {
        rig.fake.make_trouble(Operation::Find, Trouble::Offline);
    }
    let begun = rig.jobs.start("a", &named("dead"), TWO_HOURS, None);
    begun.expect("it begins");
    let failed = rig.result("a");
    assert_eq!(failed.state, State::Failed, "{failed:?}");
    let left = &failed.failure.expect("it failed").left.may_run;
    let need = Form {
        server_type: "cpus=2,mem=2G".to_owned(),
        ..named("next")
    };
    for form in [named("next"), need] {
        let why = rig.jobs.quote_start(&form).expect_err("no room").refusal;
        assert_eq!(why.cause, Cause::CapReached);
        let way = format!("anyrig down {}", left[0]);
        assert!(why.fix.contains(&way), "{why:?}");
    }
}

/// The server that the request key had is gone before the start looks. Nobody chose a place for a new one, so none
/// starts.
#[test]
fn a_server_that_ended_behind_its_request_key_starts_nothing_new() {
    let (rig, _) = two();
    let server = rig.started("demo");
    let config =
        anyrig_config::Config::read(&rig.home.config(), PROVIDERS.names).expect("a config");
    let engine = Engine::open(PROVIDERS, rig.home.clone(), config).expect("an engine");
    let form = Form {
        account: "any".to_owned(),
        ..named("demo")
    };
    let mut wanted = form.wanted(&engine.config).expect("a request");
    let record = rig.record(&server);
    let its = record.server().and_then(|its| its.request.as_ref());
    wanted.key = Some(its.expect("a request").key.clone());
    let wish = crate::choose::Wish {
        key: wanted.key.clone(),
        ..form_wish()
    };
    let chosen = crate::choose::choose(&engine, PROVIDERS, &wish).expect("its server");
    assert_eq!(chosen.why, "request-key");
    chosen.put_into(&mut wanted);
    let id = record.server().and_then(|its| its.provider_id.clone());
    rig.fake.end_in_console(&id.expect("an ID"));
    crate::run(engine.settle(&[])).expect("settled");
    let (_, request) = wanted.request(&engine.config).expect("a request");
    let provider = engine.provider("fake", "p").expect("a provider");
    let life = engine.life(&*provider);
    let started = crate::run(unseen(
        &life,
        &request,
        None,
        wanted.how,
        &anyrig_lifecycle::Stop::default(),
    ));
    let why = chosen.failed(&engine, started.expect_err("nothing new"), None);
    assert!(why.message.contains("ended"), "{why:?}");
    assert_eq!(rig.fake.starts(), 1);
}

/// What a person agrees to for the servers that may follow holds only the logins that a choice would take now. One of
/// strangers or of sessions is among them only when they named it, and a later server is chosen among no others.
#[test]
fn later_servers_run_only_at_the_logins_that_somebody_agreed_to() {
    let engine = |rig: &Rig| {
        let config =
            anyrig_config::Config::read(&rig.home.config(), PROVIDERS.names).expect("a config");
        let providers = Providers { open, ..PROVIDERS };
        Engine::open(providers, rig.home.clone(), config).expect("an engine")
    };
    let agreed = |rig: &Rig, account: &str| {
        let wish = crate::choose::Wish {
            account: Some(account.to_owned()),
            ..form_wish()
        };
        let providers = Providers { open, ..PROVIDERS };
        let all = crate::choose::agreed(&engine(rig), providers, &wish).expect("logins");
        all.into_iter().map(|one| one.profile).collect::<Vec<_>>()
    };
    for makes_it_special in [
        |far: &Fake| far.be_a_market(Market::default()),
        |far: &Fake| drop(far.work_over_a_link()),
    ] {
        let (rig, far) = two();
        assert_eq!(agreed(&rig, "any"), ["far", "p"]);
        makes_it_special(&far);
        assert_eq!(agreed(&rig, "any"), ["p"]);
        assert_eq!(agreed(&rig, "far"), ["far"]);
    }
    // The other one is cheaper by now, and still nobody agreed to it.
    let (rig, _) = two();
    rig.fake.raise_price();
    let wish = crate::choose::Wish {
        among: Some(vec![crate::choose::Pays {
            provider: "fake".to_owned(),
            profile: "p".to_owned(),
        }]),
        asking: crate::Asking::Now,
        ..form_wish()
    };
    let providers = Providers { open, ..PROVIDERS };
    let chosen = crate::choose::choose(&engine(&rig), providers, &wish).expect("a choice");
    assert_eq!(account(&chosen), "work");
}

fn form_wish() -> crate::choose::Wish {
    crate::choose::Wish {
        need: None,
        server_type: Some(TYPE.to_owned()),
        account: Some("any".to_owned()),
        region: None,
        near: None,
        capacity: anyrig_catalog::choosing::Allowed::Any,
        time: Some(SignedDuration::from_hours(2)),
        traffic_out_gib: None,
        sends: Vec::new(),
        among: None,
        but: Vec::new(),
        max_usd: None,
        key: None,
        size: None,
        asking: crate::Asking::WhenOld,
        from: None,
        more: String::new(),
    }
}

/// Several servers go through the same choice, and the plan says why they run there.
#[test]
fn a_group_is_chosen_as_one_server_is() {
    let (rig, far) = two();
    rig.fake.raise_price();
    far.set_quota(TYPE, 2);
    let form = |at_least: &str| Form {
        account: "any".to_owned(),
        server_type: "cpus=2,mem=2G".to_owned(),
        count: "3".to_owned(),
        at_least: at_least.to_owned(),
        time: "2h".to_owned(),
        ..Form::default()
    };
    let all = rig.jobs.quote_start(&form("")).expect("a quote");
    let some = rig.jobs.quote_start(&form("2")).expect("a quote");
    let place = |quote: &crate::jobs::StartQuote| {
        account(quote.chosen.as_ref().expect("chosen")).to_owned()
    };
    assert_eq!(
        (place(&all).as_str(), place(&some).as_str()),
        ("work", "far")
    );
    let Rental::Several(plan) = &some.plan else {
        panic!("three were asked for");
    };
    assert_eq!(plan.servers.len(), 2);
    assert_eq!(
        some.plan.why(),
        some.chosen.as_ref().map(|its| its.reason.as_str())
    );
}
