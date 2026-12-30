pub mod admin;
pub mod ai;
pub mod cluster;
pub mod csp;
pub mod project;
pub mod routes;
pub mod search;
pub mod trace;

/// An answer sent as one JSON object per line, each as soon as it is known.
fn json_lines(rx: tokio::sync::mpsc::Receiver<serde_json::Value>) -> impl axum::response::IntoResponse + use<> {
    let lines = futures::stream::unfold(rx, |mut rx| async move {
        let line = rx.recv().await?;
        Some((Ok::<_, std::convert::Infallible>(format!("{line}\n")), rx))
    });
    (
        [(axum::http::header::CONTENT_TYPE, "application/x-ndjson")],
        axum::body::Body::from_stream(lines),
    )
}
