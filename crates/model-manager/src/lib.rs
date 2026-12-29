pub mod adapters;
pub mod benchmark;
pub mod embedder;
pub mod loader;
pub mod memory;
pub mod policy;
pub mod queue;
pub mod registry;
pub mod router;

pub use loader::ModelManager;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid configuration: {0}")]
    Config(String),
    #[error("unknown model '{0}'")]
    UnknownModel(String),
    #[error("not supported yet: {0}")]
    Unsupported(String),
    #[error("blocked by privacy policy: {0}")]
    Privacy(String),
    #[error("no model can serve this request: {0}")]
    NoUsableModel(String),
    #[error("insufficient memory: need about {need} MB plus {reserve} MB reserve, {available} MB available")]
    InsufficientMemory {
        need: u64,
        reserve: u64,
        available: u64,
    },
    #[error("request queue is full")]
    QueueFull,
    #[error("request timed out")]
    Timeout,
    #[error("runtime error: {0}")]
    Runtime(String),
}

pub type Result<T> = std::result::Result<T, Error>;
