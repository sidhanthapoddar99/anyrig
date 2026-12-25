//! The web app's files.

use std::{borrow::Cow, sync::Arc};

use axum::{
    extract::State,
    http::{StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
};
use rust_embed::{EmbeddedFile, RustEmbed};

use crate::App as Service;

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
pub(crate) async fn serve(State(service): State<Arc<Service>>, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path != INDEX
        && let Some(file) = App::get(path)
    {
        return send(path, file);
    }
    if path.starts_with("assets/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    match App::get(INDEX) {
        Some(mut file) => {
            file.data = stamped(&file.data, &service.version.version).into();
            send(INDEX, file)
        }
        None => (StatusCode::SERVICE_UNAVAILABLE, Html(MISSING)).into_response(),
    }
}

/// The page with the version of the program that it came with. It compares that with the one that answers it
/// later, because an open page outlives an update.
fn stamped(page: &[u8], version: &str) -> Vec<u8> {
    let page: Cow<'_, str> = String::from_utf8_lossy(page);
    let stamp = format!("<head><meta name=\"anyrig-version\" content=\"{version}\" />");
    page.replacen("<head>", &stamp, 1).into_bytes()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_carries_its_version() {
        let page = stamped(b"<html>\n<head>\n<title>anyrig</title></head>", "1.2.3");
        let page = String::from_utf8(page).expect("text");
        assert!(page.contains(r#"<head><meta name="anyrig-version" content="1.2.3" />"#));
    }
}
