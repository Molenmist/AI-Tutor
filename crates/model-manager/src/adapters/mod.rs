pub mod bitnet;
pub mod cloud;
pub mod llamacpp;
pub mod ollama;

use crate::{registry::ModelSpec, Result};
use async_trait::async_trait;

pub struct Prompt<'a> {
    pub text: &'a str,
    pub max_tokens: u32,
    /// Constrain output to this JSON schema.
    pub schema: Option<&'a serde_json::Value>,
}

pub struct Generation {
    pub text: String,
    pub tokens_per_second: Option<f64>,
}

#[async_trait]
pub trait Backend: Send + Sync {
    async fn load(&self, spec: &ModelSpec) -> Result<Box<dyn Instance>>;
}

/// A loaded model. Dropping it must release its resources as far as the runtime allows.
#[async_trait]
pub trait Instance: Send {
    async fn healthy(&mut self) -> bool;
    async fn generate(&mut self, prompt: Prompt<'_>) -> Result<Generation>;
    async fn embed(&mut self, _text: &str) -> Result<Vec<f32>> {
        Err(crate::Error::Unsupported(
            "embeddings on this runtime".into(),
        ))
    }
    async fn unload(self: Box<Self>) -> Result<()>;
    fn pid(&self) -> Option<u32> {
        None
    }
}

pub(crate) const SYSTEM: &str =
    "You are a patient teacher. Explain clearly and say when you are unsure.";

pub(crate) fn http() -> Result<reqwest::Client> {
    // Never route local traffic through a system proxy or follow redirects.
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| crate::Error::Runtime(e.to_string()))
}
