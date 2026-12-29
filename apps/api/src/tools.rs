//! Local tool endpoints named in the UTCP manual. Every call is logged.
use crate::{blocking, fail, Docs};
use ai_core::Diagram;
use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::Response,
    Json,
};
use serde_json::{json, Value};
use std::time::Duration;

pub async fn manual(headers: HeaderMap) -> Json<Value> {
    // The guard has already restricted Host to a loopback name.
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("127.0.0.1:3000");
    Json(utcp_engine::manual(&format!("http://{host}")))
}

pub async fn run(
    State(library): Docs,
    Path(name): Path<String>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, Response> {
    // Audit the tool name only; inputs may contain private text.
    tracing::info!(target: "audit", tool = %name, "tool called");
    let bad = |m: &str| fail(StatusCode::BAD_REQUEST, m);
    let work = async {
        match name.as_str() {
            "calculator" => {
                let e = input["expression"]
                    .as_str()
                    .ok_or_else(|| bad("expression is required"))?;
                utcp_engine::calculate(e)
                    .map(|v| json!({ "result": v }))
                    .map_err(|e| bad(&e))
            }
            "knowledge_search" => {
                let q = input["query"]
                    .as_str()
                    .filter(|q| q.len() <= 800)
                    .ok_or_else(|| bad("query is required"))?
                    .to_string();
                Ok(json!({ "passages": blocking(move || library.search(&q, 4)).await? }))
            }
            "diagram_generator" => {
                let d: Diagram =
                    serde_json::from_value(input.clone()).map_err(|e| bad(&e.to_string()))?;
                if d.nodes.iter().any(|n| n.len() > 200) {
                    return Err(bad("labels must be under 200 bytes"));
                }
                visual_engine::render(&d, None)
                    .map(|svg| json!({ "svg": svg }))
                    .ok_or_else(|| bad("need a kind and 2 to 6 nodes"))
            }
            _ => Err(fail(StatusCode::NOT_FOUND, "unknown or disabled tool")),
        }
    };
    tokio::time::timeout(Duration::from_secs(20), work)
        .await
        .map_err(|_| fail(StatusCode::GATEWAY_TIMEOUT, "tool timed out"))?
        .map(Json)
}
