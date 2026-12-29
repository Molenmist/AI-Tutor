//! Vector search over stored chunk embeddings, and rank fusion with keyword hits.
//! A linear scan is adequate for a personal library; no vector database is used.
use crate::{store, Error, Library};
use ai_core::Source;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Embedded {
    document: String,
    location: String,
    text: String,
    vector: Vec<f32>,
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    let n = norm(a) * norm(b);
    if n > 0.0 {
        dot / n
    } else {
        0.0
    }
}

/// Reciprocal rank fusion: passages ranked well by either search rise to the top.
pub fn fuse(keyword: Vec<Source>, semantic: Vec<Source>, limit: usize) -> Vec<Source> {
    let mut all: Vec<(f64, Source)> = Vec::new();
    for list in [keyword, semantic] {
        for (rank, s) in list.into_iter().enumerate() {
            let score = 1.0 / (60.0 + rank as f64);
            match all
                .iter_mut()
                .find(|(_, x)| x.text == s.text && x.document == s.document)
            {
                Some(hit) => hit.0 += score,
                None => all.push((score, s)),
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter()
        .take(limit)
        .enumerate()
        .map(|(i, (_, mut s))| {
            s.number = i + 1;
            s
        })
        .collect()
}

impl Library {
    fn vector_file(&self, id: &str) -> std::path::PathBuf {
        self.dir.join("vectors").join(format!("{id}.json"))
    }

    pub fn needs_vectors(&self, id: &str) -> bool {
        !self.vector_file(id).is_file()
    }

    /// `vectors` must match `chunk_list(id)` in order.
    pub fn store_vectors(
        &self,
        id: &str,
        chunks: Vec<Source>,
        vectors: Vec<Vec<f32>>,
    ) -> Result<(), Error> {
        // Holding the lock keeps a concurrent removal from leaving an orphan file.
        let documents = self.documents.lock().unwrap_or_else(|e| e.into_inner());
        if !documents.iter().any(|d| d.id == id) || chunks.len() != vectors.len() {
            return Err(Error::NotFound);
        }
        let rows: Vec<Embedded> = chunks
            .into_iter()
            .zip(vectors)
            .map(|(c, vector)| Embedded {
                document: c.document,
                location: c.location,
                text: c.text,
                vector,
            })
            .collect();
        std::fs::create_dir_all(self.dir.join("vectors")).map_err(store)?;
        std::fs::write(
            self.vector_file(id),
            serde_json::to_vec(&rows).map_err(store)?,
        )
        .map_err(store)
    }

    pub(crate) fn remove_vectors(&self, id: &str) -> Result<(), Error> {
        match std::fs::remove_file(self.vector_file(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(store(e)),
            _ => Ok(()),
        }
    }

    pub fn semantic_search(
        &self,
        query: &[f32],
        min: f32,
        limit: usize,
    ) -> Result<Vec<Source>, Error> {
        let mut best: Vec<(f32, Source)> = Vec::new();
        for d in self.list() {
            let bytes = match std::fs::read(self.vector_file(&d.id)) {
                Ok(b) => b,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(store(e)),
            };
            for r in serde_json::from_slice::<Vec<Embedded>>(&bytes).map_err(store)? {
                let score = cosine(query, &r.vector);
                if score >= min {
                    best.push((
                        score,
                        Source {
                            number: 0,
                            document: r.document,
                            location: r.location,
                            text: r.text,
                        },
                    ));
                }
            }
            best.sort_by(|a, b| b.0.total_cmp(&a.0));
            best.truncate(limit);
        }
        Ok(best.into_iter().map(|(_, s)| s).collect())
    }
}
