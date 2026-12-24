//! The web app's files.

use axum::{
    http::{StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
};
use rust_embed::{EmbeddedFile, RustEmbed};

/// What the web app's build wrote. A release holds the files themselves. Any other build reads them from
/// the folder each time, so a new build of the web app shows at once.
#[derive(RustEmbed)]
#[folder = "../../../web/dist/"]
#[allow_missing = true]
struct App;

const INDEX: &str = "index.html";
const MISSING: &str =
    "<!doctype html><title>anyrig</title><p>The web app is not built. Run: ctl build --web</p>";

/// The file at that path, or the app itself, because the app has routes of its own that are no files. A
/// path that looks like a file and is none is a real miss.
pub(crate) async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if let Some(file) = App::get(path) {
        return send(path, file);
    }
    if path.starts_with("assets/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    match App::get(INDEX) {
        Some(file) => send(INDEX, file),
        None => (StatusCode::SERVICE_UNAVAILABLE, Html(MISSING)).into_response(),
    }
}

fn send(path: &str, file: EmbeddedFile) -> Response {
    // The build puts a hash of the content into every name under assets/, so those never change.
    let keep = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let kind = file.metadata.mimetype().to_owned();
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, keep.to_owned()),
        ],
        file.data,
    )
        .into_response()
}
