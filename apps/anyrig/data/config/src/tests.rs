use std::{fs, os::unix::fs::PermissionsExt};

use super::*;

const PROVIDERS: &[&str] = &["aws", "azure"];

fn parse(text: &str) -> Result<Config, Refusal> {
    Config::parse(text, Path::new("config.toml"), PROVIDERS)
}

const GOOD: &str = r#"
[defaults]
account = "work"

[caps]
day = 20
month = 150.75

[accounts.work]
provider = "aws"
profile = "work"
region = "us-east-1"
day = "0.35"

[accounts.other]
provider = "azure"
profile = "5f2c9b1e-0c1d-4a77-9f0e-2b7f0f6f3a11"

[servers.homelab]
ssh = "homelab"
"#;

#[test]
fn reads_accounts_caps_and_servers() {
    let config = parse(GOOD).expect("a good file");
    assert_eq!(config.caps.day, Usd::parse("20"));
    assert_eq!(config.caps.month, Usd::parse("150.75"));
    assert_eq!(config.accounts["work"].day, Usd::parse("0.35"));
    assert_eq!(config.servers["homelab"].ssh, "homelab");
    assert_eq!(config.defaults.hours, DEFAULT_HOURS);
}

#[test]
fn says_where_each_value_came_from() {
    let settings = parse(GOOD).expect("a good file").settings();
    let line = |key: &str| settings.iter().find(|s| s.key == key).expect(key).line;
    assert_eq!(line("caps.day"), Some(6));
    assert_eq!(line("accounts.work.region"), Some(12));
    assert_eq!(line("caps.hours"), None);
}

#[test]
fn a_misspelled_cap_is_an_error_with_its_line() {
    let refusal = parse("[caps]\ndya = 20\n").expect_err("no such cap");
    assert_eq!(refusal.cause, Cause::Config);
    assert!(
        refusal.message.starts_with("config.toml:2: "),
        "{}",
        refusal.message
    );
    assert!(refusal.message.contains("dya"));
}

#[test]
fn refuses_a_login_and_never_repeats_it() {
    let secrets = [
        "[accounts.a]\nprovider = \"aws\"\nprofile = \"AKIAIOSFODNN7EXAMPLE\"\n",
        "[accounts.a]\nprovider = \"aws\"\nprofile = \"x\"\nsecret_access_key = \"hunter2hunter2\"\n",
        "[accounts.a]\nprovider = \"aws\"\nprofile = \"wJalrXUtnFEMI0K7MDENGbPxRfiCYEXAMPLEKEY1\"\n",
        "api-token = \"hunter2hunter2\"\n",
    ];
    for text in secrets {
        let refusal = parse(text).expect_err("a login");
        assert_eq!(refusal.cause, Cause::Config);
        for value in ["AKIAIOSFODNN7EXAMPLE", "hunter2", "wJalrXUtnFEMI"] {
            assert!(!format!("{refusal:?}").contains(value), "{refusal:?}");
        }
    }
    // A file that is no TOML at all must not show its content either.
    let refusal = parse("secret = hunter2hunter2\n").expect_err("no TOML");
    assert!(!format!("{refusal:?}").contains("hunter2"), "{refusal:?}");
}

#[test]
fn refuses_what_cannot_be_meant() {
    for text in [
        "[caps]\nday = -5\n",
        "[caps]\nday = \"lots\"\n",
        "[caps]\nhours = 0\n",
        "[caps]\nhours = 48\n",
        "[caps]\nhours = 2\n",
        "[defaults]\naccount = \"none\"\n",
        "[accounts.a]\nprovider = \"awss\"\nprofile = \"x\"\n",
        "[accounts.a]\nprovider = \"aws\"\n",
    ] {
        assert_eq!(parse(text).expect_err(text).cause, Cause::Config);
    }
}

#[test]
fn no_file_gives_the_defaults_and_an_open_file_is_refused() {
    let dir = tempfile::tempdir().expect("a folder");
    let path = dir.path().join("config.toml");
    assert_eq!(
        Config::read(&path, PROVIDERS).expect("defaults"),
        Config::default()
    );
    fs::write(&path, GOOD).expect("written");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
    assert_eq!(
        Config::read(&path, PROVIDERS).expect_err("open").fix,
        format!("chmod 600 {}", path.display())
    );
}

#[test]
fn two_accounts_with_one_login_are_refused_by_both_names() {
    let two = |profile: &str| {
        format!(
            "[accounts.eu]\nprovider = \"aws\"\nprofile = \"work\"\nregion = \"eu-west-1\"\nday = 20\n\n\
             [accounts.us]\nprovider = \"aws\"\nprofile = \"{profile}\"\nregion = \"us-east-1\"\nday = 5\n"
        )
    };
    let refusal = parse(&two("work")).expect_err("one login twice");
    assert_eq!(refusal.cause, Cause::Config);
    assert_eq!(
        refusal.message,
        "config.toml:9: `accounts.us.profile` names the same login as `accounts.eu.profile`"
    );
    parse(&two("other")).expect("two logins");
    // The same name at another provider is another login.
    parse(&two("work").replacen("aws", "azure", 1)).expect("two providers");
}

#[test]
fn an_amount_that_json_cannot_hold_is_refused_with_its_line() {
    for amount in [
        "9007199255",
        "10000000000",
        "\"99999999999999999999\"",
        "1e300",
    ] {
        let refusal = parse(&format!("[caps]\nday = {amount}\n")).expect_err(amount);
        assert!(
            refusal.message.starts_with("config.toml:2: "),
            "{refusal:?}"
        );
        assert!(
            refusal.message.contains("9007199254 dollars"),
            "{refusal:?}"
        );
    }
    let most = parse("[caps]\nday = 9007199254\n").expect("the most");
    assert!(most.caps.day.is_some_and(|day| day.micros() < 1 << 53));
}

#[test]
fn a_rate_and_a_cap_in_units_are_read_from_the_persons_own_file() {
    let text = format!(
        "{GOOD}\n[rates]\ncolab-unit = \"0.05\"\n[credits]\nwarn_days = 7\n[accounts.lab]\n\
         provider = \"aws\"\nprofile = \"lab\"\nunits = 400\n"
    );
    let config = parse(&text).expect("a good file");
    assert_eq!(config.rates.of("compute units"), Usd::parse("0.05"));
    // The rate of one unit says nothing about another one.
    assert_eq!(config.rates.of("AKT"), None);
    assert_eq!(config.credits.warn_days, 7);
    assert_eq!(config.accounts["lab"].units, Some(400));
    let nothing = parse("").expect("an empty file");
    assert_eq!(nothing.rates.of("compute units"), None);
    assert_eq!(nothing.credits.warn_days, 30);
}

#[test]
fn a_unit_that_is_worth_nothing_opens_no_cap() {
    for (text, key) in [
        ("[rates]\ncolab-unit = 0\n", "rates.colab-unit"),
        ("[credits]\nwarn_days = 0\n", "credits.warn_days"),
    ] {
        let refusal = parse(text).expect_err(text);
        assert_eq!(refusal.cause, Cause::Config);
        assert!(refusal.message.contains(key), "{}", refusal.message);
    }
}
