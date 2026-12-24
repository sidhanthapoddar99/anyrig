//! The local service: the API under `/api` and the web app that is packed into the program. It answers
//! only on this computer.

mod page;

use std::{io, net::Ipv4Addr};

use anyrig_types::{
    answer::{Envelope, Version},
    cause::{Cause, Refusal},
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use tokio::net::TcpListener;

/// The page runs only what came with it, talks only to this service, and stands in no other page.
const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'";

/// Takes the port, on this computer's own address only. Port 0 takes any free one.
pub async fn listen(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await
}

/// Answers until `stop` is done, and then finishes the answers it has begun.
pub async fn run(
    listener: TcpListener,
    version: Version,
    stop: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    axum::serve(listener, router(version))
        .with_graceful_shutdown(stop)
        .await
}

fn router(version: Version) -> Router {
    Router::new()
        .route(
            "/api/version",
            get(|State(version): State<Version>| async { answer(Ok(version)) }),
        )
        .route("/api/{*rest}", get(no_such_answer))
        .fallback(page::serve)
        .layer(middleware::from_fn(guard))
        .with_state(version)
}

/// Refuses a request that was made under another host's name. A web page anywhere can point a name of its
/// own at 127.0.0.1, and the browser would then let that page read every answer.
async fn guard(request: Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    if !["127.0.0.1", "localhost"].contains(&name) {
        return answer::<()>(Err(Refusal::new(
            Cause::NotAllowed,
            "This service answers only under this computer's own name",
            "Open it as http://127.0.0.1 with its port",
        )));
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(POLICY),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn no_such_answer(request: Request) -> Response {
    answer::<()>(Err(Refusal::new(
        Cause::NotFound,
        format!("There is nothing at {}", request.uri().path()),
        "Update anyrig if a newer version has it: anyrig update",
    )))
}

fn answer<T: Serialize>(result: Result<T, Refusal>) -> Response {
    let status = match &result {
        Ok(_) => StatusCode::OK,
        Err(refusal) => match refusal.cause {
            Cause::NotFound => StatusCode::NOT_FOUND,
            Cause::NotAllowed => StatusCode::FORBIDDEN,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        },
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(Envelope::new(result)),
    )
        .into_response()
}

#[cfg(test)]
mod tests;
