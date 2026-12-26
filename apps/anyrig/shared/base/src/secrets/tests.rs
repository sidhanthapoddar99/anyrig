use super::*;

/// What every case below has in the place of its secret. Nothing in it looks like a key, so only the rules around it
/// can find it.
const IT: &str = "hunter2";

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|&one| one.to_owned()).collect()
}

fn hidden(all: &[&str]) -> Vec<String> {
    let once = hide_with(&words(all), &[]);
    assert_eq!(hide_with(&once, &[]), once, "a second time changes nothing");
    once
}

#[test]
fn a_secret_behind_its_name_is_hidden_and_the_rest_can_be_read() {
    for (given, shown) in [
        (
            &["tool", "--password", IT, "run"][..],
            &["tool", "--password", MARK, "run"][..],
        ),
        (
            &["tool", "--password=hunter2", "run"],
            &["tool", "--password=[secret]", "run"],
        ),
        (
            &["env", "DB_PASSWORD=hunter2", "make"],
            &["env", "DB_PASSWORD=[secret]", "make"],
        ),
        (
            &["env", "PGPASSWORD=a b hunter2", "psql"],
            &["env", "PGPASSWORD=[secret]", "psql"],
        ),
        (&["tool", "--apiKey", IT], &["tool", "--apiKey", MARK]),
        (&["tool", "--auth", IT], &["tool", "--auth", MARK]),
        (
            &["redis-cli", "config", "set", "requirepass", IT],
            &["redis-cli", "config", "set", "requirepass", MARK],
        ),
        (
            &["curl", "-H", "Authorization: Bearer hunter2", "x.org"],
            &["curl", "-H", "Authorization: [secret]", "x.org"],
        ),
        (
            &["curl", "-H", "X-Api-Key: hunter2", "x.org"],
            &["curl", "-H", "X-Api-Key: [secret]", "x.org"],
        ),
        (
            &["curl", "-d", "{\"user\":\"a\",\"password\": \"hunter2\"}"],
            &["curl", "-d", "{\"user\":\"a\",\"password\": \"[secret]"],
        ),
        (
            &["curl", "https://x.org/?a=b&token=hunter2"],
            &["curl", "https://x.org/?a=b&token=[secret]"],
        ),
        (
            &["docker", "run", "-e", "API_TOKEN=hunter2", "a"],
            &["docker", "run", "-e", "API_TOKEN=[secret]", "a"],
        ),
        (
            &["kubectl", "x", "--from-literal=a=hunter2"],
            &["kubectl", "x", "--from-literal=[secret]"],
        ),
        (
            &["python", "-c", "os.environ[\"A_TOKEN\"] = \"hunter2\""],
            &["python", "-c", "os.environ[\"A_TOKEN\"] = \"[secret]"],
        ),
    ] {
        assert_eq!(hidden(given), words(shown));
    }
}

#[test]
fn a_secret_behind_one_letter_is_hidden_for_the_programs_that_take_one() {
    for (given, shown) in [
        (
            &["mysql", "-uapp", "-phunter2", "shop"][..],
            &["mysql", "-uapp", "-p[secret]", "shop"][..],
        ),
        (
            &["/usr/bin/mysqldump", "-phunter2"],
            &["/usr/bin/mysqldump", "-p[secret]"],
        ),
        (&["mysql", "-p", "shop"], &["mysql", "-p", "shop"]),
        (
            &["sshpass", "-p", IT, "ssh", "host"],
            &["sshpass", "-p", MARK, "ssh", "host"],
        ),
        (
            &["curl", "-su", "me:hunter2", "x.org"],
            &["curl", "-su", MARK, "x.org"],
        ),
        (
            &["curl", "-ume:hunter2", "x.org"],
            &["curl", "-u[secret]", "x.org"],
        ),
        (
            &["sudo", "docker", "login", "-u", "me", "-p", IT],
            &["sudo", "docker", "login", "-u", "me", "-p", MARK],
        ),
        (
            &["docker", "run", "-p", "80:80", "-u", "1000", "a"],
            &["docker", "run", "-p", "80:80", "-u", "1000", "a"],
        ),
        (
            &["redis-cli", "-a", IT, "ping"],
            &["redis-cli", "-a", MARK, "ping"],
        ),
    ] {
        assert_eq!(hidden(given), words(shown));
    }
}

/// Where a secret ends in a script is for a shell to say, so all behind its beginning goes.
#[test]
fn nothing_of_a_script_is_shown_behind_a_secret() {
    for (script, shown) in [
        ("export TOKEN=hunter2; make", "export TOKEN=[secret]"),
        ("cd a && mysql -phunter2 shop", "cd a && mysql -p[secret]"),
        ("tool --password 'a hunter2' x", "tool --password '[secret]"),
        ("tool --password \\\n  hunter2", "tool --password [secret]"),
        (
            "cat <<E >a\npassword: a hunter2\nE",
            "cat <<E >a\npassword: [secret]",
        ),
        ("echo a; password = hunter2", "echo a; password = [secret]"),
        (
            "machine a login b password hunter2",
            "machine a login b password [secret]",
        ),
    ] {
        assert_eq!(hidden(&["sh", "-c", script]), words(&["sh", "-c", shown]));
    }
}

/// An option that takes no value stands before the one that takes the secret.
#[test]
fn an_option_in_the_place_of_a_secret_does_not_show_the_one_behind_it() {
    let shown = hidden(&["tool", "--use-token", "--password", IT, "a"]);
    assert_eq!(shown, words(&["tool", "--use-token", MARK, MARK, "a"]));
    let shown = hidden(&["tool", "--use-token", "--password=hunter2", "a"]);
    assert_eq!(shown, words(&["tool", "--use-token", MARK, "a"]));
}

#[test]
fn a_login_in_an_address_is_hidden() {
    for (given, shown) in [
        (
            "postgres://app:hunter2@db/shop",
            "postgres://app:[secret]@db/shop",
        ),
        (
            "postgres://app:a@hunter2@db/shop",
            "postgres://app:[secret]@db/shop",
        ),
        (
            "postgres://app:a/hunter2@db/shop",
            "postgres://app:[secret]@db/shop",
        ),
        ("redis://:hunter2@db", "redis://:[secret]@db"),
        (
            "https://hunter2@x.org/a.git",
            "https://[secret]@x.org/a.git",
        ),
        (
            "a://b:hunter2@c d://e:hunter2@f",
            "a://b:[secret]@c d://e:[secret]@f",
        ),
        ("ssh://git@x.org/a.git", "ssh://git@x.org/a.git"),
        ("https://x.org:8080/a?b=c", "https://x.org:8080/a?b=c"),
    ] {
        assert_eq!(hidden(&["get", given]), words(&["get", shown]));
    }
}

/// The keys are put together here, so that no search for keys finds one in this file.
#[test]
fn a_key_is_known_by_how_it_looks() {
    let long = "a1B2c3D4e5F6g7H8i9J0".repeat(2);
    let all = [
        ["AKIA", "ABCDEFGHIJKLMNO2"].concat(),
        ["ghp_", &long].concat(),
        ["hf_", &long].concat(),
        ["sk-", "proj-abcdefgh1234"].concat(),
        long,
    ];
    for key in all {
        assert_eq!(hidden(&["tool", &key, "a"]), words(&["tool", MARK, "a"]));
        let script = format!("tool {key}, a");
        assert_eq!(hidden(&[&script]), words(&["tool [secret], a"]));
    }
    let pem = ["-----BEGIN RSA PRIVATE", " KEY-----\nabc\n"].concat();
    assert_eq!(hidden(&["echo", &pem]), words(&["echo", MARK]));
}

/// The shell has put the value there, and no name stands beside it.
#[test]
fn the_value_of_a_variable_with_a_secret_is_hidden_anywhere() {
    let values = ["open sesame".to_owned()];
    let shown = hide_with(&words(&["tool", "open sesame", "x=open sesame."]), &values);
    assert_eq!(shown, words(&["tool", MARK, "x=[secret]."]));
}

/// A list of commands is of no use when nothing in it can be read.
#[test]
fn a_command_without_a_secret_stays_as_it_is() {
    for command in [
        &[
            "python",
            "train.py",
            "--max-tokens",
            "4096",
            "--tokenizer",
            "a/b",
        ][..],
        &[
            "python",
            "-m",
            "vllm.entrypoints.openai.api_server",
            "--model",
            "Qwen/Qwen3-8B",
        ],
        &[
            "sh",
            "-c",
            "cd /a/B1 && make -j8 2>&1 | tee out.log; echo \"$?\"",
        ],
        &[
            "tool",
            "--password-stdin",
            "--token-file",
            "/run/a",
            "--no-password",
            "x",
        ],
        &["docker", "run", "-e", "HF_TOKEN", "a/b:c", "serve"],
        &[
            "git",
            "checkout",
            "3f786850e387550fdab836ed7e6dc881de23001b",
        ],
        &["rsync", "-a", "a:b", "c:/d", "--exclude=*.tmp"],
        &["mysql.server", "start"],
        &["ls", "-la", "keys", "ends: a, b"],
        &["é", "–", "日本語 = x", ""],
    ] {
        assert_eq!(hidden(command), words(command));
    }
}
