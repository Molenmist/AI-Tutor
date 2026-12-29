use crate::{Error, Result};
use ai_core::{PrivacyMode, RuntimeKind, TaskKind};
use serde::Deserialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSpec {
    pub id: String,
    pub name: String,
    pub runtime: RuntimeKind,
    pub licence: String,
    pub tasks: Vec<TaskKind>,
    /// GGUF file for bitnet / llamacpp.
    pub path: Option<PathBuf>,
    /// Model tag for Ollama.
    pub tag: Option<String>,
    /// Used when there is no local file to measure (Ollama).
    pub weights_mb: Option<u64>,
    pub context: u32,
    /// Assumed KV-cache cost per context token. Verify with benchmarks.
    pub kv_kib_per_token: u32,
    pub overhead_mb: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub privacy_mode: PrivacyMode,
    pub threads: usize,
    pub reserve_ram_mb: u64,
    pub max_waiting: usize,
    pub timeout_secs: u64,
    pub max_tokens: u32,
    /// Lessons are long, so they get their own limits.
    pub lesson_max_tokens: u32,
    pub lesson_timeout_secs: u64,
    pub llamacpp_server: PathBuf,
    pub bitnet_server: PathBuf,
    pub ollama_url: String,
    /// Set to a GGUF embedding model to add search by meaning.
    pub embedding_model: Option<PathBuf>,
    pub semantic_min_similarity: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            privacy_mode: PrivacyMode::LocalOnly,
            threads: 4,
            reserve_ram_mb: 1500,
            max_waiting: 4,
            timeout_secs: 300,
            max_tokens: 512,
            lesson_max_tokens: 2000,
            lesson_timeout_secs: 900,
            llamacpp_server: "bin/llama-server".into(),
            bitnet_server: "bin/bitnet-llama-server".into(),
            ollama_url: "http://127.0.0.1:11434".into(),
            embedding_model: None,
            semantic_min_similarity: 0.35,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    #[serde(default)]
    pub settings: Settings,
    /// Task -> model ids, most preferred first.
    pub routing: HashMap<TaskKind, Vec<String>>,
    pub models: Vec<ModelSpec>,
}

impl Registry {
    pub fn parse(text: &str) -> Result<Self> {
        let reg: Registry = toml::from_str(text).map_err(|e| Error::Config(e.to_string()))?;
        let mut seen = std::collections::HashSet::new();
        for m in &reg.models {
            if !seen.insert(&m.id) {
                return Err(Error::Config(format!("duplicate model id {}", m.id)));
            }
            if m.context == 0 {
                return Err(Error::Config(format!("{}: context must be above 0", m.id)));
            }
        }
        if let Some(id) = reg.routing.values().flatten().find(|id| !seen.contains(id)) {
            return Err(Error::Config(format!("routing names unknown model {id}")));
        }
        if reg.settings.threads == 0 || reg.settings.timeout_secs == 0 {
            return Err(Error::Config(
                "threads and timeout_secs must be above 0".into(),
            ));
        }
        Ok(reg)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::Config(format!("{}: {e}", path.display())))?;
        Self::parse(&text)
    }

    pub fn get(&self, id: &str) -> Result<&ModelSpec> {
        self.models
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| Error::UnknownModel(id.into()))
    }
}
