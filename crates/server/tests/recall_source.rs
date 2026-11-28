//! The real HTTP fetcher against a stand-in CPSC on 127.0.0.1: the
//! request it sends, conditional requests, and the size limit.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::routing::get;
use housewright_server::recalls::{Fetch, MAX_SOURCE_BYTES, UreqFetch};

#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<(String, HeaderMap)>>>);

async fn recall(
    axum::extract::State(seen): axum::extract::State<Seen>,
    uri: Uri,
    headers: HeaderMap,
) -> axum::response::Response {
    seen.0
        .lock()
        .unwrap()
        .push((uri.to_string(), headers.clone()));
    if uri.query().unwrap_or("").contains("RecallDateStart=1999") {
        // Bigger than the server will read.
        return vec![b' '; MAX_SOURCE_BYTES as usize + 10].into_response();
    }
    if headers.get("if-none-match").and_then(|v| v.to_str().ok()) == Some("\"v1\"") {
        return (StatusCode::NOT_MODIFIED, [("etag", "\"v1\"")]).into_response();
    }
    ([("etag", "\"v1\"")], "[]").into_response()
}

#[test]
fn the_fetcher_is_polite_and_bounded() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let seen = Seen::default();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new()
        .route("/RestWebServices/Recall", get(recall))
        .with_state(seen.clone());
    let server = rt.spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base = format!("http://{addr}/RestWebServices/Recall");
    let f = UreqFetch::default();
    let url = format!("{base}?format=json&RecallDateStart=2026-11-01&RecallDateEnd=2026-11-28");
    let r = f.get(&url, None, None).unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.body, b"[]");
    assert_eq!(r.etag.as_deref(), Some("\"v1\""));
    let r = f.get(&url, Some("\"v1\""), None).unwrap();
    assert_eq!(r.status, 304);
    let big = format!("{base}?format=json&RecallDateStart=1999-01-01&RecallDateEnd=1999-12-31");
    assert!(f.get(&big, None, None).is_err(), "over the size limit");
    let seen = seen.0.lock().unwrap();
    let (u, h) = &seen[0];
    assert!(u.ends_with("?format=json&RecallDateStart=2026-11-01&RecallDateEnd=2026-11-28"));
    assert_eq!(
        h.get("user-agent").unwrap().to_str().unwrap(),
        "Housewright sync server (recall feed)"
    );
    assert!(h.get("cookie").is_none());
    server.abort();
}
