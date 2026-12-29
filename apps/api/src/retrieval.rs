//! Keyword search, plus search by meaning when an embedding model is configured.
//! Embedding failures fall back to keywords and are logged.
use crate::blocking;
use ai_core::Source;
use axum::response::Response;
use model_manager::{embedder::Embedder, registry::Settings};
use rag_engine::Library;
use std::sync::Arc;

#[derive(Clone)]
pub struct Retriever {
    library: Arc<Library>,
    embedder: Option<Arc<Embedder>>,
}

impl Retriever {
    pub fn new(library: Arc<Library>, settings: &Settings) -> Self {
        Self {
            library,
            embedder: Embedder::new(settings).map(Arc::new),
        }
    }

    pub async fn index(&self, id: &str) {
        let Some(embedder) = &self.embedder else {
            return;
        };
        if !self.library.needs_vectors(id) {
            return;
        }
        let (lib, doc) = (self.library.clone(), id.to_string());
        let Ok(chunks) = blocking(move || lib.chunk_list(&doc)).await else {
            return;
        };
        let mut vectors = Vec::with_capacity(chunks.len());
        for c in &chunks {
            match embedder.embed(&c.text).await {
                Ok(v) => vectors.push(v),
                Err(e) => return tracing::warn!(error = %e, "document is keyword-searchable only"),
            }
        }
        let (lib, doc) = (self.library.clone(), id.to_string());
        if blocking(move || lib.store_vectors(&doc, chunks, vectors))
            .await
            .is_err()
        {
            tracing::warn!("could not save embeddings");
        }
    }

    pub async fn search(&self, question: String) -> Result<Vec<Source>, Response> {
        let (lib, q) = (self.library.clone(), question.clone());
        let keyword = blocking(move || lib.search(&q, 4)).await?;
        let Some(embedder) = &self.embedder else {
            return Ok(keyword);
        };
        match embedder.embed(&question).await {
            Ok(vector) => {
                let (lib, min) = (self.library.clone(), embedder.min_similarity);
                let semantic = blocking(move || lib.semantic_search(&vector, min, 4)).await?;
                Ok(rag_engine::fuse(keyword, semantic, 4))
            }
            Err(e) => {
                tracing::warn!(error = %e, "semantic search unavailable");
                Ok(keyword)
            }
        }
    }
}
