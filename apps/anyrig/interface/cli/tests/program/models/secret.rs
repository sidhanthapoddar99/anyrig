use super::*;

const SECRET: &str = "hf_nobody.may/read*this$1";

#[test]
fn a_secret_lies_on_the_server_and_nowhere_else() {
    let served = Served::new();
    let script = served.script();
    let words = served.words(&["--secret", "HF_TOKEN"], &script);
    let output = served
        .computer
        .command(&words)
        .env("HF_TOKEN", SECRET)
        .output()
        .expect("it starts");
    let answer = is_running(&output);
    assert_eq!(answer["result"]["model"]["secrets"], json!(["HF_TOKEN"]));
    assert!(!text(&output.stdout).contains(SECRET));

    let seen: Vec<_> = processes()
        .into_iter()
        .filter(|line| line.contains(SECRET))
        .collect();
    assert_eq!(seen, [""; 0], "a list of processes shows it");
    assert_eq!(served.computer.files_with(SECRET), Vec::<PathBuf>::new());
    let server = served.computer.cloud().server_folder(&served.server());
    let found = holds(&server.expect("a folder"), SECRET);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].ends_with("env"), "{found:?}");
    let mode = fs::metadata(&found[0]).expect("there").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // The program printed it, and the mark stands in its place.
    served.computer.result(&["models", "end", "chat", "--yes"]);
    let job = served.show()["job"].as_str().expect("a job").to_owned();
    let said = served.computer.run(&["jobs", "output", &job]);
    assert!(
        text(&said.stdout).contains("loading with [secret]"),
        "{said:?}"
    );
    assert_eq!(served.computer.files_with(SECRET), Vec::<PathBuf>::new());
    served.is_over("ended");
}

#[test]
fn a_secret_that_is_not_set_starts_nothing() {
    let served = Served::new();
    let script = served.script();
    for (given, says) in [
        ("ANYRIG_NOT_SET", "is not set on this computer"),
        ("HF_TOKEN=abc", "is no name of a variable"),
    ] {
        let words = served.words(&["--secret", given], &script);
        let (code, answer) = served.computer.json_of(&words);
        assert_eq!(code, i32::from(Cause::Usage.exit_code()), "{answer}");
        let said = answer["error"].to_string();
        assert!(said.contains(says) && !said.contains("abc"), "{said}");
    }
    assert_eq!(served.computer.cloud().starts(), 0);
}

/// One that somebody types into the command has to be kept for a restart, and goes with the model.
#[test]
fn a_secret_in_the_command_is_never_shown_and_goes_with_the_model() {
    // Another one than above, because that test looks at every process of this computer.
    const TYPED: &str = "nobody may/read this one";
    let served = Served::new();
    let script = served.script();
    let mut words = served.words(&[], &script);
    words.extend(["--password", TYPED]);
    let shown = served.computer.result_of(&words);
    assert!(!shown.to_string().contains(TYPED), "{shown}");
    let shown = served.show();
    assert_eq!(shown["runs"]["words"][3], "[secret]", "{shown}");
    served.computer.result(&["models", "end", "chat", "--yes"]);
    served.is_over("ended");
    assert_eq!(served.computer.files_with(TYPED), Vec::<PathBuf>::new());
}
