use crate::{fail, ApiError, App};
use ai_core::{AskRequest, Lesson, LessonRequest, LessonSummary, TaskKind};
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone)]
pub struct Dir(pub Arc<PathBuf>);

pub async fn create(
    State(manager): App,
    State(retriever): State<crate::retrieval::Retriever>,
    State(dir): State<Dir>,
    Json(req): Json<LessonRequest>,
) -> Result<Json<Lesson>, Response> {
    let topic = req.topic.trim().to_string();
    if topic.is_empty() || topic.len() > 800 {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "topic must be 1 to 800 bytes",
        ));
    }
    let mut sources = Vec::new();
    if req.use_documents {
        let query = topic.clone();
        sources = retriever.search(query).await?;
        if sources.is_empty() {
            return Err(fail(
                StatusCode::NOT_FOUND,
                "Nothing in your documents matches this topic.",
            ));
        }
    }
    let ask = AskRequest {
        prompt: lesson_engine::prompt(&topic, &sources),
        task: TaskKind::LessonGeneration,
        model_id: None,
        max_tokens: None,
        use_documents: false,
    };
    let answer = manager
        .ask_structured(&ask, &lesson_engine::schema())
        .await
        .map_err(|e| ApiError(e).into_response())?;
    let mut lesson =
        lesson_engine::parse(&answer.text).map_err(|e| fail(StatusCode::BAD_GATEWAY, e))?;
    lesson.sources = sources;
    lesson.model_id = answer.model_id;
    lesson_engine::save(&dir.0, &mut lesson)
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(lesson))
}

pub async fn list(State(dir): State<Dir>) -> Json<Vec<LessonSummary>> {
    Json(lesson_engine::list(&dir.0))
}

pub async fn open(
    State(dir): State<Dir>,
    Path(id): Path<String>,
) -> Result<Json<Lesson>, Response> {
    lesson_engine::load(&dir.0, &id)
        .map(Json)
        .map_err(|_| fail(StatusCode::NOT_FOUND, "lesson not found"))
}

pub async fn pptx(State(dir): State<Dir>, Path(id): Path<String>) -> Result<Response, Response> {
    let lesson = lesson_engine::load(&dir.0, &id)
        .map_err(|_| fail(StatusCode::NOT_FOUND, "lesson not found"))?;
    let bytes =
        pptx_engine::export(&lesson).map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let headers = [
        (
            header::CONTENT_TYPE,
            "application/vnd.openxmlformats-officedocument.presentationml.presentation".to_string(),
        ),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"lesson-{}.pptx\"", lesson.id),
        ),
    ];
    Ok((headers, bytes).into_response())
}
