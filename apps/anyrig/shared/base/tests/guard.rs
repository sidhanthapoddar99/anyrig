//! The guard that Cargo's runner puts around each test (`.cargo/config.toml`). Without it a test could
//! find a real login of this computer and use it.
#![cfg(unix)]

use std::{
    env, fs,
    path::{Path, PathBuf},
};

const PROGRAMS: [&str; 8] = [
    "akash", "aws", "az", "bq", "colab", "gcloud", "gsutil", "vastai",
];

/// Where a program of that name is found first. Nothing starts it.
fn found(name: &str) -> PathBuf {
    let path = env::var_os("PATH").expect("a PATH");
    env::split_paths(&path)
        .map(|folder| folder.join(name))
        .find(|file| file.is_file())
        .unwrap_or_else(|| panic!("{name} is not blocked"))
}

#[test]
fn a_test_finds_only_the_blocked_programs_of_the_providers() {
    let refuse =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../.fastgate/scripts/bin/refuse");
    let refuse = fs::canonicalize(refuse).expect("the guard");
    for name in PROGRAMS {
        assert_eq!(
            fs::canonicalize(found(name)).expect("a file"),
            refuse,
            "{name}"
        );
    }
}

#[test]
fn a_test_has_a_home_without_a_login() {
    let given = env::var_os("TEST_HOME").map_or(PathBuf::from("/dev/null"), PathBuf::from);
    assert_eq!(env::var_os("HOME").map(PathBuf::from), Some(given.clone()));
    for name in [
        "AWS_CONFIG_FILE",
        "AWS_SHARED_CREDENTIALS_FILE",
        "AZURE_CONFIG_DIR",
        "CLOUDSDK_CONFIG",
        "XDG_CONFIG_HOME",
    ] {
        let place = PathBuf::from(env::var_os(name).unwrap_or_else(|| panic!("{name} is not set")));
        assert!(place.starts_with(&given), "{name} is {}", place.display());
        assert!(!place.exists(), "{name} is {}", place.display());
    }
}
