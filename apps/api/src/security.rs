//! Login, sessions and rate limits.
use crate::fail;
use auth_engine::{Auth, RateLimit};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

pub struct Security {
    pub auth: Auth,
    logins: RateLimit,
    model_calls: RateLimit,
}

impl Security {
    pub fn new(auth: Auth) -> Arc<Self> {
        Arc::new(Self {
            auth,
            logins: RateLimit::new(5, Duration::from_secs(60)),
            model_calls: RateLimit::new(30, Duration::from_secs(60)),
        })
    }
    fn signed_in(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::COOKIE)
            .and_then(|h| h.to_str().ok())
            .into_iter()
            .flat_map(|h| h.split(';'))
            .filter_map(|c| c.trim().strip_prefix("avt_session="))
            .any(|t| self.auth.valid(t))
    }
}

pub async fn guard(State(s): State<Arc<Security>>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let open =
        !path.starts_with("/api/") || path == "/api/health" || path.starts_with("/api/auth/");
    if !open && s.auth.required() && !s.signed_in(req.headers()) {
        return fail(StatusCode::UNAUTHORIZED, "please sign in");
    }
    let expensive = req.method() == axum::http::Method::POST
        && (path == "/api/ask" || path == "/api/lessons" || path.ends_with("/quiz"));
    if expensive && !s.model_calls.allow() {
        return fail(
            StatusCode::TOO_MANY_REQUESTS,
            "too many requests; wait a minute",
        );
    }
    next.run(req).await
}

pub async fn status(State(s): State<Arc<Security>>, headers: HeaderMap) -> Json<Value> {
    let required = s.auth.required();
    Json(json!({"required": required, "signed_in": !required || s.signed_in(&headers)}))
}

fn session(s: &Security) -> Response {
    let cookie = format!(
        "avt_session={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200",
        s.auth.start_session()
    );
    ([(header::SET_COOKIE, cookie)], StatusCode::NO_CONTENT).into_response()
}

pub async fn login(State(s): State<Arc<Security>>, Json(body): Json<Value>) -> Response {
    if !s.logins.allow() {
        return fail(
            StatusCode::TOO_MANY_REQUESTS,
            "too many attempts; wait a minute",
        );
    }
    let password = body["password"].as_str().unwrap_or("").to_string();
    let check = s.clone();
    // Password hashing is deliberately slow.
    match tokio::task::spawn_blocking(move || check.auth.verify(&password)).await {
        Ok(true) => session(&s),
        _ => fail(StatusCode::UNAUTHORIZED, "wrong password"),
    }
}

/// Sets the first password, or changes it when the current one is given.
pub async fn password(
    State(s): State<Arc<Security>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if s.auth.required() {
        if !s.logins.allow() {
            return fail(
                StatusCode::TOO_MANY_REQUESTS,
                "too many attempts; wait a minute",
            );
        }
        if !s.signed_in(&headers) || !s.auth.verify(body["current"].as_str().unwrap_or("")) {
            return fail(StatusCode::UNAUTHORIZED, "current password is wrong");
        }
    }
    match s.auth.set_password(body["new"].as_str().unwrap_or("")) {
        Ok(()) => session(&s),
        Err(e) => fail(StatusCode::BAD_REQUEST, e),
    }
}
