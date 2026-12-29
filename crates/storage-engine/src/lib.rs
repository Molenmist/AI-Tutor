//! SQLite storage for quizzes and attempts. Callers see no SQL, so another database can replace it.
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    SqlitePool,
};
use std::path::Path;

pub type Result<T> = std::result::Result<T, sqlx::Error>;

#[derive(Clone)]
pub struct Store(SqlitePool);

pub struct AttemptRow {
    pub lesson_id: String,
    pub title: String,
    pub score: f64,
    pub days_ago: i64,
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await?;
        sqlx::migrate!("../../migrations").run(&pool).await?;
        Ok(Self(pool))
    }

    pub async fn add_quiz(&self, lesson_id: &str, title: &str, questions: &str) -> Result<i64> {
        sqlx::query("INSERT INTO quizzes (lesson_id, title, questions) VALUES (?, ?, ?)")
            .bind(lesson_id)
            .bind(title)
            .bind(questions)
            .execute(&self.0)
            .await
            .map(|r| r.last_insert_rowid())
    }

    pub async fn quiz_questions(&self, id: i64) -> Result<Option<String>> {
        sqlx::query_scalar("SELECT questions FROM quizzes WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.0)
            .await
    }

    pub async fn add_attempt(&self, quiz: i64, score: f64, answers: &str) -> Result<()> {
        sqlx::query("INSERT INTO attempts (quiz_id, score, answers) VALUES (?, ?, ?)")
            .bind(quiz)
            .bind(score)
            .bind(answers)
            .execute(&self.0)
            .await
            .map(|_| ())
    }

    /// All attempts, newest first.
    pub async fn attempts(&self) -> Result<Vec<AttemptRow>> {
        let rows: Vec<(String, String, f64, i64)> = sqlx::query_as(
            "SELECT q.lesson_id, q.title, a.score, (unixepoch() - a.created_at) / 86400
             FROM attempts a JOIN quizzes q ON q.id = a.quiz_id ORDER BY a.id DESC",
        )
        .fetch_all(&self.0)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(lesson_id, title, score, days_ago)| AttemptRow {
                lesson_id,
                title,
                score,
                days_ago,
            })
            .collect())
    }
}
