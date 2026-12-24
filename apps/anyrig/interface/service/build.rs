//! A program that people install must hold the web app, so a release build without it stops here. Any
//! other build goes on, and shows a page that says what is missing.

use std::{env, path::Path};

fn main() {
    let built = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"))
        .join("../../../web/dist");
    println!("cargo::rerun-if-changed={}", built.display());
    if env::var("PROFILE").as_deref() == Ok("release") && !built.join("index.html").is_file() {
        println!(
            "cargo::error=The web app is not built, so the program would have no page. Run: ctl build"
        );
    }
}
