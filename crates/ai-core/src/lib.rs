//! Types shared by the API, the model manager and the WASM frontend.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PrivacyMode {
    #[default]
    #[serde(rename = "LOCAL_ONLY")]
    LocalOnly,
    #[serde(rename = "LOCAL_FIRST")]
    LocalFirst,
    #[serde(rename = "CLOUD_ALLOWED")]
    CloudAllowed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    SimpleQuestion,
    EverydayExplanation,
    ComplexReasoning,
    LessonGeneration,
    Coding,
    ImageUnderstanding,
    DocumentRetrieval,
    Narration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeKind {
    Bitnet,
    Llamacpp,
    Ollama,
    Cloud,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskRequest {
    pub prompt: String,
    pub task: TaskKind,
    /// Pin a model. No other model is substituted if it cannot run.
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// Ground the answer in the uploaded documents.
    #[serde(default)]
    pub use_documents: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentInfo {
    pub id: String,
    pub name: String,
    pub chunks: usize,
}

/// A passage that was given to the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub number: usize,
    pub document: String,
    pub location: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskResponse {
    pub text: String,
    pub model_id: String,
    pub runtime: RuntimeKind,
    pub latency_ms: u64,
    pub tokens_per_second: Option<f64>,
    /// Preferred models that were passed over, with the reason.
    pub skipped: Vec<String>,
    /// Served from the answer cache.
    #[serde(default)]
    pub cached: bool,
    #[serde(default)]
    pub sources: Vec<Source>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelStatus {
    pub id: String,
    pub name: String,
    pub runtime: RuntimeKind,
    pub licence: String,
    pub tasks: Vec<TaskKind>,
    pub installed: bool,
    pub weights_mb: Option<u64>,
    pub estimated_ram_mb: Option<u64>,
    pub fits_now: bool,
    pub loaded: bool,
    pub runs: u64,
    pub mean_latency_ms: Option<u64>,
    pub last_tokens_per_second: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemStatus {
    pub privacy_mode: PrivacyMode,
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
    pub reserve_ram_mb: u64,
    pub active_model: Option<String>,
    /// Resident memory of the inference process, when we own it.
    pub active_rss_mb: Option<u64>,
    pub busy: bool,
    pub waiting: usize,
    pub models: Vec<ModelStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagramKind {
    #[default]
    None,
    Flow,
    Cycle,
    ConceptMap,
}

/// Flow and cycle nodes are in order. A concept map's first node is the centre.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Diagram {
    pub kind: DiagramKind,
    pub nodes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    pub heading: String,
    pub points: Vec<String>,
    pub narration: String,
    #[serde(default)]
    pub diagram: Diagram,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lesson {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub slides: Vec<Slide>,
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LessonRequest {
    pub topic: String,
    #[serde(default)]
    pub use_documents: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LessonSummary {
    pub id: String,
    pub title: String,
}

/// A question as shown to the learner: no answer key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionView {
    pub prompt: String,
    /// Empty for short-answer questions.
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuizView {
    pub id: i64,
    pub title: String,
    pub level: String,
    pub questions: Vec<QuestionView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Feedback {
    pub correct: bool,
    pub expected: String,
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuizResult {
    pub score: f64,
    pub feedback: Vec<Feedback>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicProgress {
    pub lesson_id: String,
    pub title: String,
    pub attempts: u32,
    pub mastery: f64,
    pub revise: bool,
}
