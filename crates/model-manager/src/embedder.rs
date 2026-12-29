//! Optional small embedding model, kept loaded next to the chat model.
//! Off unless configured, and only started when memory allows.
use crate::{
    adapters::{llamacpp::LlamaServer, Backend, Instance},
    memory::{self, MemoryProbe, SystemProbe},
    registry::{ModelSpec, Settings},
    Error, Result,
};
use ai_core::{RuntimeKind, TaskKind};
use std::time::Duration;
use tokio::sync::Mutex;

pub struct Embedder {
    backend: LlamaServer,
    spec: ModelSpec,
    reserve: u64,
    pub min_similarity: f32,
    slot: Mutex<Option<Box<dyn Instance>>>,
}

impl Embedder {
    pub fn new(s: &Settings) -> Option<Self> {
        let path = s.embedding_model.clone()?;
        Some(Self {
            backend: LlamaServer {
                binary: s.llamacpp_server.clone(),
                threads: s.threads,
                extra_args: &["--embeddings", "--cache-ram", "0"],
            },
            spec: ModelSpec {
                id: "embedding".into(),
                name: "Embedding model".into(),
                runtime: RuntimeKind::Llamacpp,
                licence: String::new(),
                tasks: vec![TaskKind::DocumentRetrieval],
                path: Some(path),
                tag: None,
                weights_mb: None,
                context: 512,
                kv_kib_per_token: 32,
                overhead_mb: 200,
            },
            reserve: s.reserve_ram_mb,
            min_similarity: s.semantic_min_similarity,
            slot: Mutex::new(None),
        })
    }

    pub async fn embed(&self, text: &str) -> Result<Vec<f32>> {
        let work = async {
            let mut slot = self.slot.lock().await;
            let alive = match slot.as_mut() {
                Some(i) => i.healthy().await,
                None => false,
            };
            if !alive {
                *slot = None;
                let need = memory::estimate_mb(&self.spec)
                    .ok_or_else(|| Error::Runtime("embedding model not installed".into()))?;
                memory::admit(need, self.reserve, SystemProbe.available_mb(), 0)?;
                *slot = Some(self.backend.load(&self.spec).await?);
            }
            slot.as_mut()
                .ok_or_else(|| Error::Runtime("embedder not loaded".into()))?
                .embed(text)
                .await
        };
        tokio::time::timeout(Duration::from_secs(120), work)
            .await
            .map_err(|_| Error::Timeout)?
    }
}
