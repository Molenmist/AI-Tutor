//! Narration audio, quizzes and progress.
use crate::{fail, lessons::Dir, ApiError, App};
use ai_core::{AskRequest, QuizResult, QuizView, TaskKind, TopicProgress};
use audio_engine::{Espeak, TtsProvider};
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use storage_engine::Store;

type Db = State<Store>;

fn internal(e: impl std::fmt::Display) -> Response {
    fail(StatusCode::INTERNAL_SERVER_ERROR, e)
}

fn lesson(dir: &Dir, id: &str) -> Result<ai_core::Lesson, Response> {
    lesson_engine::load(&dir.0, id).map_err(|_| fail(StatusCode::NOT_FOUND, "lesson not found"))
}

/// `slide` counts from 1.
pub async fn audio(
    State(dir): State<Dir>,
    Path((id, slide)): Path<(String, usize)>,
) -> Result<Response, Response> {
    let lesson = lesson(&dir, &id)?;
    let text = slide
        .checked_sub(1)
        .and_then(|i| lesson.slides.get(i))
        .map(|s| s.narration.clone())
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "slide not found"))?;
    let binary = std::env::var_os("AVT_TTS")
        .unwrap_or_else(|| "espeak-ng".into())
        .into();
    let wav = Espeak { binary }
        .synthesise(&text, 160)
        .await
        .map_err(|e| fail(StatusCode::SERVICE_UNAVAILABLE, e))?;
    let headers = [
        (header::CONTENT_TYPE, "audio/wav".to_string()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"slide-{slide}.wav\""),
        ),
    ];
    Ok((headers, wav).into_response())
}

async fn progress_list(db: &Store) -> Result<Vec<TopicProgress>, Response> {
    let rows = db.attempts().await.map_err(internal)?;
    let mut out: Vec<TopicProgress> = Vec::new();
    for row in &rows {
        if out.iter().any(|p| p.lesson_id == row.lesson_id) {
            continue;
        }
        let scores: Vec<f64> = rows
            .iter()
            .filter(|r| r.lesson_id == row.lesson_id)
            .map(|r| r.score)
            .collect();
        let mastery = assessment_engine::mastery(&scores).unwrap_or(0.0);
        out.push(TopicProgress {
            lesson_id: row.lesson_id.clone(),
            title: row.title.clone(),
            attempts: scores.len() as u32,
            mastery,
            revise: assessment_engine::needs_revision(mastery, row.days_ago),
        });
    }
    Ok(out)
}

pub async fn progress(State(db): Db) -> Result<Json<Vec<TopicProgress>>, Response> {
    progress_list(&db).await.map(Json)
}

pub async fn create_quiz(
    State(manager): App,
    State(dir): State<Dir>,
    State(db): Db,
    Path(id): Path<String>,
) -> Result<Json<QuizView>, Response> {
    let lesson = lesson(&dir, &id)?;
    let mastery = progress_list(&db)
        .await?
        .iter()
        .find(|p| p.lesson_id == id)
        .map(|p| p.mastery);
    let level = assessment_engine::level(mastery);
    let ask = AskRequest {
        prompt: assessment_engine::prompt(&lesson, level),
        task: TaskKind::LessonGeneration,
        model_id: None,
        max_tokens: None,
        use_documents: false,
    };
    let answer = manager
        .ask_structured(&ask, &assessment_engine::schema())
        .await
        .map_err(|e| ApiError(e).into_response())?;
    let questions =
        assessment_engine::parse(&answer.text).map_err(|e| fail(StatusCode::BAD_GATEWAY, e))?;
    let stored = serde_json::to_string(&questions).map_err(internal)?;
    let quiz_id = db
        .add_quiz(&id, &lesson.title, &stored)
        .await
        .map_err(internal)?;
    Ok(Json(QuizView {
        id: quiz_id,
        title: lesson.title,
        level: level.into(),
        questions: assessment_engine::views(&questions),
    }))
}

pub async fn submit(
    State(db): Db,
    Path(id): Path<i64>,
    Json(answers): Json<Vec<String>>,
) -> Result<Json<QuizResult>, Response> {
    let stored = db
        .quiz_questions(id)
        .await
        .map_err(internal)?
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "quiz not found"))?;
    let questions: Vec<assessment_engine::Question> =
        serde_json::from_str(&stored).map_err(internal)?;
    if answers.len() != questions.len() || answers.iter().any(|a| a.len() > 500) {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "send one answer of up to 500 bytes per question",
        ));
    }
    let result = assessment_engine::grade(&questions, &answers);
    let saved = serde_json::to_string(&answers).map_err(internal)?;
    db.add_attempt(id, result.score, &saved)
        .await
        .map_err(internal)?;
    Ok(Json(result))
}
