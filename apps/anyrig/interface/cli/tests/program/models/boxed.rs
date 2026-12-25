use super::*;

/// Docker as the server has it: it writes down how it was called, says that it can reach the GPU, and runs the model
/// of this test in place of the image.
const DOCKER: &str = r#"#!/bin/sh
printf '%s\n' "$*" >>'@FOLDER@/docker'
verb=$1
shift
case $verb in
  info) echo '{"nvidia":{},"runc":{}}' ;;
  inspect) echo sha256:1 ;;
  image) echo 'vllm/vllm-openai@sha256:@DIGEST@' ;;
  run)
    while [ "$1" != --env-file ]; do shift; done
    while IFS= read -r one; do export "$one"; done <"$2"
    exec python3 '@FOLDER@/model.py'
    ;;
esac
"#;

/// Starts vLLM on a server with a GPU and Docker.
fn starts(served: &Served) -> Value {
    let folder = served.folder().display().to_string();
    let docker = DOCKER.replace("@FOLDER@", &folder);
    let docker = docker.replace("@DIGEST@", &"7".repeat(64));
    let gpu = "#!/bin/sh\necho 'GPU 0'\n";
    let words = vllm(served, &["--vllm", "Qwen/Qwen3-8B"]);
    let (code, mut answer) = served.runs_with(&words, &[("docker", &docker), ("nvidia-smi", gpu)]);
    assert_eq!(code, 0, "{answer}");
    answer["result"]["model"].take()
}

fn vllm<'w>(served: &'w Served, more: &[&'w str]) -> Vec<&'w str> {
    let start = [
        "models",
        "start",
        "chat",
        "--type",
        "t3.small",
        "--for",
        "4h",
        "--yes",
        "--json",
        "--port",
        &served.port,
    ];
    [&start[..], more].concat()
}

#[test]
fn vllm_runs_from_a_fixed_image_that_only_the_server_itself_reaches() {
    let served = Served::new();
    served.says("numbers", QUIET);
    let model = starts(&served);
    assert_eq!(model["state"], "answering", "{model}");

    let calls = served.lines("docker");
    let run = calls
        .iter()
        .find(|line| line.starts_with("run "))
        .expect("it ran");
    let port = &served.port;
    assert!(
        run.contains(&format!(" -p 127.0.0.1:{port}:{port} ")),
        "{run}"
    );
    assert!(
        run.contains("vllm/vllm-openai:v") && run.contains("@sha256:"),
        "{run}"
    );
    assert!(
        run.ends_with(&format!("--model Qwen/Qwen3-8B --port {port}")),
        "{run}"
    );

    // Its key is in one file here, and whoever asks for it gets it.
    let file = model["key_file"].as_str().expect("a file");
    let key = fs::read_to_string(file).expect("the key");
    assert!(!calls.concat().contains(&key));
    assert!(processes().iter().all(|line| !line.contains(&key)));
    let said = served.computer.run(&["models", "show", "chat", "--key"]);
    assert_eq!(text(&said.stdout).trim(), key);
    let (code, _) = served.computer.json(&["models", "show", "chat", "--key"]);
    assert_eq!(code, i32::from(Cause::Usage.exit_code()));

    let ended = served.computer.result(&["models", "end", "chat", "--yes"]);
    assert_eq!(ended["model"]["state"], "gone", "{ended}");
    assert!(!Path::new(file).exists(), "the key stays");
    served.is_over("ended");
}

#[test]
fn only_who_has_the_key_is_answered() {
    let served = Served::watched();
    let model = starts(&served);
    let key = fs::read_to_string(model["key_file"].as_str().expect("a file")).expect("the key");
    let address = address(&model).to_owned();
    served.comes_by_itself("an answer", |_| {
        asks(&address, "/v1/models", &key).is_some_and(|it| it.ends_with("a model"))
    });
    let other = asks(&address, "/v1/models", "another").expect("an answer");
    assert!(other.contains(" 401 "), "{other}");
}

#[test]
fn a_server_that_cannot_run_it_ends_at_once() {
    let served = Served::new();
    let words = vllm(&served, &["--vllm", "Qwen/Qwen3-8B"]);
    let (code, answer) = served.computer.json_of(&words);
    assert_eq!(code, i32::from(Cause::Unsupported.exit_code()), "{answer}");
    served.is_over("no GPU");
}

#[test]
fn an_image_without_a_version_starts_nothing() {
    let served = Served::new();
    for image in ["me/model", "me/model:latest", "me/model@sha256:12"] {
        let words = vllm(&served, &["--container", image]);
        let (code, answer) = served.computer.json_of(&words);
        assert_eq!(
            code,
            i32::from(Cause::Usage.exit_code()),
            "{image}: {answer}"
        );
    }
    assert_eq!(served.computer.cloud().starts(), 0);
}
