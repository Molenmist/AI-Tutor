mod lessons;
mod retrieval;
mod security;
mod study;
mod tools;

use ai_core::{AskRequest, AskResponse, DocumentInfo, SystemStatus};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, FromRef, Path, Query, Request, State},
    http::{header, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use model_manager::{registry::Registry, Error, ModelManager};
use rag_engine::Library;
use std::{collections::HashMap, sync::Arc};
use tower_http::services::ServeDir;

type App = State<Arc<ModelManager>>;
type Docs = State<Arc<Library>>;

#[derive(Clone)]
struct Shared {
    manager: Arc<ModelManager>,
    library: Arc<Library>,
    lessons: lessons::Dir,
    store: storage_engine::Store,
    cache: Arc<cag_engine::Cache>,
    retriever: retrieval::Retriever,
}
impl FromRef<Shared> for retrieval::Retriever {
    fn from_ref(s: &Shared) -> Self {
        s.retriever.clone()
    }
}
impl FromRef<Shared> for Arc<cag_engine::Cache> {
    fn from_ref(s: &Shared) -> Self {
        s.cache.clone()
    }
}
impl FromRef<Shared> for storage_engine::Store {
    fn from_ref(s: &Shared) -> Self {
        s.store.clone()
    }
}
impl FromRef<Shared> for lessons::Dir {
    fn from_ref(s: &Shared) -> Self {
        s.lessons.clone()
    }
}
impl FromRef<Shared> for Arc<ModelManager> {
    fn from_ref(s: &Shared) -> Self {
        s.manager.clone()
    }
}
impl FromRef<Shared> for Arc<Library> {
    fn from_ref(s: &Shared) -> Self {
        s.library.clone()
    }
}

fn fail(code: StatusCode, message: impl std::fmt::Display) -> Response {
    (
        code,
        Json(serde_json::json!({ "error": message.to_string() })),
    )
        .into_response()
}

/// Parsing blocks, and a parser panic on a damaged file must become an error response.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, rag_engine::Error> + Send + 'static,
) -> Result<T, Response> {
    use rag_engine::Error as E;
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(fail(
            match e {
                E::Unsupported(_) => StatusCode::UNSUPPORTED_MEDIA_TYPE,
                E::Unreadable(_) => StatusCode::UNPROCESSABLE_ENTITY,
                E::NotFound => StatusCode::NOT_FOUND,
                E::Store(_) => StatusCode::INTERNAL_SERVER_ERROR,
            },
            e,
        )),
        Err(_) => Err(fail(
            StatusCode::UNPROCESSABLE_ENTITY,
            "the document parser failed on this file",
        )),
    }
}

async fn documents(State(lib): Docs) -> Json<Vec<DocumentInfo>> {
    Json(lib.list())
}

async fn upload(
    State(retriever): State<retrieval::Retriever>,
    State(lib): Docs,
    Query(q): Query<HashMap<String, String>>,
    body: Bytes,
) -> Result<Json<DocumentInfo>, Response> {
    let name = q.get("name").cloned().unwrap_or_default();
    if name.is_empty() || name.len() > 200 || name.chars().any(char::is_control) {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "file name must be 1 to 200 bytes",
        ));
    }
    let info = blocking(move || lib.add(&name, &body)).await?;
    retriever.index(&info.id).await;
    Ok(Json(info))
}

async fn remove(
    State(cache): State<Arc<cag_engine::Cache>>,
    State(lib): Docs,
    Path(id): Path<String>,
) -> Result<StatusCode, Response> {
    blocking(move || lib.remove(&id)).await?;
    // Cached answers may quote the removed document.
    cache.clear();
    Ok(StatusCode::NO_CONTENT)
}
struct ApiError(Error);

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        Self(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = match &self.0 {
            Error::UnknownModel(_) => StatusCode::NOT_FOUND,
            Error::Privacy(_) => StatusCode::FORBIDDEN,
            Error::Unsupported(_) => StatusCode::NOT_IMPLEMENTED,
            Error::InsufficientMemory { .. } | Error::NoUsableModel(_) => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Error::QueueFull => StatusCode::TOO_MANY_REQUESTS,
            Error::Timeout => StatusCode::GATEWAY_TIMEOUT,
            Error::Config(_) | Error::Runtime(_) => StatusCode::BAD_GATEWAY,
        };
        tracing::warn!(error = %self.0, "request failed");
        (
            code,
            Json(serde_json::json!({ "error": self.0.to_string() })),
        )
            .into_response()
    }
}

/// There is no login yet, so block other websites from driving this local API:
/// reject foreign Host names (DNS rebinding) and require a custom header on
/// POST, which a cross-origin page cannot send without a CORS grant we never give.
async fn local_guard(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let name = host.rsplit_once(':').map_or(host, |(h, _)| h);
    let local = matches!(name, "127.0.0.1" | "localhost");
    let client_ok = matches!(*req.method(), Method::GET | Method::HEAD)
        || req.headers().contains_key("x-avt-client");
    if local && client_ok {
        next.run(req).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

async fn status(State(m): App) -> Json<SystemStatus> {
    Json(m.status())
}

async fn ask(
    State(m): App,
    State(retriever): State<retrieval::Retriever>,
    State(cache): State<Arc<cag_engine::Cache>>,
    Json(mut req): Json<AskRequest>,
) -> Result<Json<AskResponse>, Response> {
    let len = req.prompt.trim().len();
    if len == 0 || len > 8000 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "question must be 1 to 8000 bytes"})),
        )
            .into_response());
    }
    let mut sources = Vec::new();
    if req.use_documents {
        let question = req.prompt.clone();
        sources = retriever.search(question).await?;
        if sources.is_empty() {
            return Err(fail(
                StatusCode::NOT_FOUND,
                "Nothing in your documents matches this question.",
            ));
        }
        req.prompt = rag_engine::grounded_prompt(&req.prompt, &sources);
    }
    // The key holds the full prompt, so changed documents produce a different key.
    let key = serde_json::to_string(&(&req, m.fingerprint())).unwrap_or_default();
    if let Some(mut hit) = cache
        .get(&key)
        .and_then(|v| serde_json::from_str::<AskResponse>(&v).ok())
    {
        hit.cached = true;
        return Ok(Json(hit));
    }
    let mut answer = m.ask(&req).await.map_err(|e| ApiError(e).into_response())?;
    answer.sources = sources;
    if let Ok(v) = serde_json::to_string(&answer) {
        cache.put(key, v);
    }
    Ok(Json(answer))
}

async fn load(State(m): App, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    m.load(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unload(State(m): App) -> Result<StatusCode, ApiError> {
    m.unload().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn router(
    manager: Arc<ModelManager>,
    library: Arc<Library>,
    web_dir: &str,
    lessons_dir: std::path::PathBuf,
    store: storage_engine::Store,
    security: Arc<security::Security>,
) -> Router {
    let retriever = retrieval::Retriever::new(library.clone(), manager.settings());
    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/status", get(status))
        .route("/api/ask", post(ask))
        .route("/api/lessons", get(lessons::list).post(lessons::create))
        .route("/api/lessons/{id}", get(lessons::open))
        .route("/api/lessons/{id}/pptx", get(lessons::pptx))
        .route("/api/lessons/{id}/audio/{slide}", get(study::audio))
        .route("/api/lessons/{id}/quiz", post(study::create_quiz))
        .route("/api/quizzes/{id}", post(study::submit))
        .route("/api/progress", get(study::progress))
        .route("/api/utcp", get(tools::manual))
        .route("/api/tools/{name}", post(tools::run))
        .route(
            "/api/documents",
            get(documents)
                .post(upload)
                .layer(DefaultBodyLimit::max(20 * 1024 * 1024)),
        )
        .route("/api/documents/{id}", delete(remove))
        .route("/api/models/{id}/load", post(load))
        .route("/api/models/unload", post(unload))
        .fallback_service(ServeDir::new(web_dir))
        .merge(
            Router::new()
                .route("/api/auth/status", get(security::status))
                .route("/api/auth/login", post(security::login))
                .route("/api/auth/password", post(security::password))
                .with_state(security.clone()),
        )
        .layer(middleware::from_fn_with_state(
            security.clone(),
            security::guard,
        ))
        .layer(middleware::from_fn(local_guard))
        .with_state(Shared {
            manager,
            library,
            lessons: lessons::Dir(lessons_dir.into()),
            retriever,
            cache: Arc::new(cag_engine::Cache::new(
                4 * 1024 * 1024,
                std::time::Duration::from_secs(3600),
            )),
            store,
        })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let config = std::env::var("AVT_CONFIG").unwrap_or_else(|_| "configs/models.toml".into());
    let manager = Arc::new(ModelManager::new(Registry::load(config.as_ref())?));
    let port: u16 = std::env::var("AVT_PORT")
        .ok()
        .map(|p| p.parse())
        .transpose()?
        .unwrap_or(3000);
    let data = std::env::var("AVT_DATA").unwrap_or_else(|_| "data".into());
    let library = Arc::new(Library::open(data.as_ref())?);
    let store = storage_engine::Store::open(&std::path::Path::new(&data).join("avt.db")).await?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    tracing::info!("listening on http://{}", listener.local_addr()?);
    let shutdown = manager.clone();
    axum::serve(
        listener,
        router(
            manager,
            library,
            "apps/frontend/dist",
            std::path::Path::new(&data).join("lessons"),
            store,
            security::Security::new(auth_engine::Auth::open(
                std::path::Path::new(&data).join("password.hash"),
            )?),
        ),
    )
    .with_graceful_shutdown(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = shutdown.unload().await;
    })
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    async fn code(method: &str, uri: &str, host: &str, client: bool, body: &str) -> StatusCode {
        let reg = Registry::parse("models = []\n[routing]").expect("config");
        let dir = std::env::temp_dir().join(format!("avt-api-{}", std::process::id()));
        let library = Arc::new(Library::open(&dir).expect("library"));
        let app = router(
            Arc::new(ModelManager::new(reg)),
            library,
            "none",
            dir.join("lessons"),
            storage_engine::Store::open(&dir.join("test.db"))
                .await
                .expect("db"),
            security::Security::new(
                auth_engine::Auth::open(dir.join("password.hash")).expect("auth"),
            ),
        );
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", host)
            .header("content-type", "application/json");
        if client {
            req = req.header("x-avt-client", "1");
        }
        app.oneshot(req.body(Body::from(body.to_string())).expect("request"))
            .await
            .expect("response")
            .status()
    }

    #[tokio::test]
    async fn guard_and_errors() {
        assert_eq!(
            code("GET", "/api/utcp", "localhost:3000", false, "").await,
            StatusCode::OK
        );
        let sum = r#"{"expression":"6*7"}"#;
        assert_eq!(
            code("POST", "/api/tools/calculator", "localhost:3000", true, sum).await,
            StatusCode::OK
        );
        assert_eq!(
            code(
                "POST",
                "/api/tools/web_search",
                "localhost:3000",
                true,
                "{}"
            )
            .await,
            StatusCode::NOT_FOUND
        );
        let pw = r#"{"new":"long enough"}"#;
        let _ = std::fs::remove_file(
            std::env::temp_dir()
                .join(format!("avt-api-{}", std::process::id()))
                .join("password.hash"),
        );
        assert_eq!(
            code("POST", "/api/auth/password", "localhost:3000", true, pw).await,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            code("GET", "/api/status", "localhost:3000", false, "").await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            code("POST", "/api/auth/password", "localhost:3000", true, pw).await,
            StatusCode::UNAUTHORIZED
        );
        std::fs::remove_file(
            std::env::temp_dir()
                .join(format!("avt-api-{}", std::process::id()))
                .join("password.hash"),
        )
        .expect("cleanup");
        assert_eq!(
            code("GET", "/api/status", "127.0.0.1:3000", false, "").await,
            StatusCode::OK
        );
        assert_eq!(
            code("GET", "/api/status", "evil.example", false, "").await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            code("POST", "/api/models/unload", "localhost:3000", false, "").await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            code("POST", "/api/models/nope/load", "localhost:3000", true, "").await,
            StatusCode::NOT_FOUND
        );
        let empty = r#"{"prompt":" ","task":"coding"}"#;
        assert_eq!(
            code("POST", "/api/ask", "localhost:3000", true, empty).await,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            code("DELETE", "/api/documents/x", "localhost:3000", false, "").await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            code(
                "POST",
                "/api/documents?name=a.exe",
                "localhost:3000",
                true,
                "MZ"
            )
            .await,
            StatusCode::UNSUPPORTED_MEDIA_TYPE
        );
        let none = r#"{"prompt":"volcano","task":"coding","use_documents":true}"#;
        assert_eq!(
            code("POST", "/api/ask", "localhost:3000", true, none).await,
            StatusCode::NOT_FOUND
        );
    }
}
