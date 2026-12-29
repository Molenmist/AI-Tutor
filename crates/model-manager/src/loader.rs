//! Single-slot model lifecycle: at most one model is loaded by this process.
use crate::{
    adapters::{
        bitnet, cloud::Cloud, llamacpp::LlamaServer, ollama::Ollama, Backend, Instance, Prompt,
    },
    benchmark::Recorder,
    memory::{self, MemoryProbe, SystemProbe},
    policy::{self, Consent},
    queue::Queue,
    registry::{ModelSpec, Registry},
    router, Error, Result,
};
use ai_core::{AskRequest, AskResponse, ModelStatus, RuntimeKind, SystemStatus};
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

pub type Backends = HashMap<RuntimeKind, Arc<dyn Backend>>;

#[derive(Clone)]
struct Active {
    id: String,
    estimate_mb: u64,
    pid: Option<u32>,
}

type Slot = Option<Box<dyn Instance>>;

pub struct ModelManager {
    registry: Registry,
    backends: Backends,
    probe: Arc<dyn MemoryProbe>,
    queue: Queue,
    slot: Mutex<Slot>,
    /// Kept apart from `slot` so status never waits for inference.
    active: RwLock<Option<Active>>,
    stats: Recorder,
}

impl ModelManager {
    pub fn new(registry: Registry) -> Self {
        let s = &registry.settings;
        let mut b: Backends = HashMap::new();
        b.insert(
            RuntimeKind::Llamacpp,
            Arc::new(LlamaServer {
                binary: s.llamacpp_server.clone(),
                threads: s.threads,
                extra_args: &["--cache-ram", "0"],
            }),
        );
        b.insert(
            RuntimeKind::Bitnet,
            Arc::new(bitnet::backend(s.bitnet_server.clone(), s.threads)),
        );
        b.insert(
            RuntimeKind::Ollama,
            Arc::new(Ollama {
                url: s.ollama_url.clone(),
                threads: s.threads,
            }),
        );
        b.insert(RuntimeKind::Cloud, Arc::new(Cloud));
        Self::with(registry, b, Arc::new(SystemProbe))
    }

    pub fn with(registry: Registry, backends: Backends, probe: Arc<dyn MemoryProbe>) -> Self {
        let queue = Queue::new(registry.settings.max_waiting);
        Self {
            registry,
            backends,
            probe,
            queue,
            slot: Mutex::new(None),
            active: RwLock::new(None),
            stats: Recorder::default(),
        }
    }

    fn active(&self) -> Option<Active> {
        self.active
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    fn set_active(&self, a: Option<Active>) {
        *self.active.write().unwrap_or_else(|e| e.into_inner()) = a;
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(self.registry.settings.timeout_secs)
    }

    /// Policy and memory checks that need no side effects.
    fn check(&self, spec: &ModelSpec) -> Result<u64> {
        policy::authorise(
            self.registry.settings.privacy_mode,
            spec.runtime,
            Consent::default(),
        )?;
        if spec.runtime == RuntimeKind::Cloud {
            return Err(Error::Unsupported("cloud providers".into()));
        }
        let need = memory::estimate_mb(spec)
            .ok_or_else(|| Error::Runtime("model file not installed".into()))?;
        let active = self.active();
        if active.as_ref().is_some_and(|a| a.id == spec.id) {
            return Ok(need);
        }
        let freed = active.map_or(0, |a| a.estimate_mb);
        memory::admit(
            need,
            self.registry.settings.reserve_ram_mb,
            self.probe.available_mb(),
            freed,
        )?;
        Ok(need)
    }

    async fn drop_model(&self, slot: &mut Slot) -> Result<()> {
        self.set_active(None);
        match slot.take() {
            Some(instance) => instance.unload().await,
            None => Ok(()),
        }
    }

    /// Make `spec` the loaded, healthy model.
    async fn ensure(&self, slot: &mut Slot, spec: &ModelSpec) -> Result<()> {
        let need = self.check(spec)?;
        if self.active().is_some_and(|a| a.id == spec.id) {
            if let Some(instance) = slot.as_mut() {
                if instance.healthy().await {
                    return Ok(());
                }
                tracing::warn!(model = %spec.id, "model unhealthy, restarting");
            }
        }
        if let Err(e) = self.drop_model(slot).await {
            tracing::warn!(error = %e, "unload failed");
        }
        // Re-check against what is really free now.
        memory::admit(
            need,
            self.registry.settings.reserve_ram_mb,
            self.probe.available_mb(),
            0,
        )?;
        let backend = self
            .backends
            .get(&spec.runtime)
            .ok_or_else(|| Error::Unsupported(format!("runtime {:?}", spec.runtime)))?;
        let instance = backend.load(spec).await?;
        self.set_active(Some(Active {
            id: spec.id.clone(),
            estimate_mb: need,
            pid: instance.pid(),
        }));
        *slot = Some(instance);
        tracing::info!(model = %spec.id, estimate_mb = need, "model loaded");
        Ok(())
    }

    pub async fn load(&self, id: &str) -> Result<()> {
        let spec = self.registry.get(id)?;
        let work = async {
            let _permit = self.queue.acquire().await?;
            let mut slot = self.slot.lock().await;
            self.ensure(&mut slot, spec).await
        };
        tokio::time::timeout(self.timeout(), work)
            .await
            .map_err(|_| Error::Timeout)?
    }

    pub async fn unload(&self) -> Result<()> {
        let work = async {
            let _permit = self.queue.acquire().await?;
            let mut slot = self.slot.lock().await;
            self.drop_model(&mut slot).await
        };
        tokio::time::timeout(self.timeout(), work)
            .await
            .map_err(|_| Error::Timeout)?
    }

    /// Queue, route, load and generate. Dropping the future cancels the request.
    pub async fn ask(&self, req: &AskRequest) -> Result<AskResponse> {
        let limit = self.registry.settings.max_tokens;
        let max_tokens = req.max_tokens.unwrap_or(limit).clamp(1, limit);
        tokio::time::timeout(self.timeout(), self.ask_inner(req, max_tokens, None))
            .await
            .map_err(|_| Error::Timeout)?
    }

    /// Long, schema-constrained generation with the lesson limits.
    pub async fn ask_structured(
        &self,
        req: &AskRequest,
        schema: &serde_json::Value,
    ) -> Result<AskResponse> {
        let s = &self.registry.settings;
        let timeout = Duration::from_secs(s.lesson_timeout_secs);
        tokio::time::timeout(
            timeout,
            self.ask_inner(req, s.lesson_max_tokens, Some(schema)),
        )
        .await
        .map_err(|_| Error::Timeout)?
    }

    async fn ask_inner(
        &self,
        req: &AskRequest,
        max_tokens: u32,
        schema: Option<&serde_json::Value>,
    ) -> Result<AskResponse> {
        let _permit = self.queue.acquire().await?;
        let mut slot = self.slot.lock().await;
        let loaded = self.active().map(|a| a.id);
        let ids = router::candidates(
            &self.registry,
            req.task,
            req.model_id.as_deref(),
            loaded.as_deref(),
        )?;

        let mut skipped = Vec::new();
        let mut chosen = None;
        for id in &ids {
            let spec = self.registry.get(id)?;
            match self.check(spec) {
                Ok(_) => {
                    chosen = Some(spec);
                    break;
                }
                Err(e) if req.model_id.is_some() => return Err(e),
                Err(e) => skipped.push(format!("{id}: {e}")),
            }
        }
        let spec = chosen.ok_or_else(|| Error::NoUsableModel(skipped.join("; ")))?;

        let mut retried = false;
        loop {
            self.ensure(&mut slot, spec).await?;
            let instance = slot
                .as_mut()
                .ok_or_else(|| Error::Runtime("model slot empty".into()))?;
            let start = Instant::now();
            match instance
                .generate(Prompt {
                    text: &req.prompt,
                    max_tokens,
                    schema,
                })
                .await
            {
                Ok(g) => {
                    let latency = start.elapsed();
                    self.stats.record(&spec.id, latency, g.tokens_per_second);
                    return Ok(AskResponse {
                        text: g.text,
                        model_id: spec.id.clone(),
                        runtime: spec.runtime,
                        latency_ms: latency.as_millis() as u64,
                        tokens_per_second: g.tokens_per_second,
                        skipped,
                        sources: Vec::new(),
                        cached: false,
                    });
                }
                // Retry once, and only if the runtime actually died.
                Err(e) if !retried && !instance.healthy().await => {
                    tracing::warn!(error = %e, "runtime crashed, retrying once");
                    retried = true;
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub fn settings(&self) -> &crate::registry::Settings {
        &self.registry.settings
    }

    /// Changes when the configured models or their files change.
    pub fn fingerprint(&self) -> String {
        self.registry
            .models
            .iter()
            .map(|m| {
                let modified = m
                    .path
                    .as_ref()
                    .and_then(|p| std::fs::metadata(p).ok())
                    .and_then(|x| x.modified().ok());
                format!(
                    "{}|{:?}|{:?}|{}|{:?}|{modified:?};",
                    m.id,
                    m.tag,
                    m.path,
                    m.context,
                    memory::weights_mb(m)
                )
            })
            .collect()
    }

    pub fn status(&self) -> SystemStatus {
        let active = self.active();
        let s = &self.registry.settings;
        let models = self
            .registry
            .models
            .iter()
            .map(|m| {
                let stats = self.stats.get(&m.id);
                let weights = memory::weights_mb(m);
                ModelStatus {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    runtime: m.runtime,
                    licence: m.licence.clone(),
                    tasks: m.tasks.clone(),
                    // For Ollama this only means "configured"; the daemon is asked at load time.
                    installed: weights.is_some(),
                    weights_mb: weights,
                    estimated_ram_mb: memory::estimate_mb(m),
                    fits_now: self.check(m).is_ok(),
                    loaded: active.as_ref().is_some_and(|a| a.id == m.id),
                    runs: stats.runs,
                    mean_latency_ms: stats.mean_latency_ms(),
                    last_tokens_per_second: stats.last_tokens_per_second,
                }
            })
            .collect();
        SystemStatus {
            privacy_mode: s.privacy_mode,
            total_ram_mb: self.probe.total_mb(),
            available_ram_mb: self.probe.available_mb(),
            reserve_ram_mb: s.reserve_ram_mb,
            active_rss_mb: active
                .as_ref()
                .and_then(|a| a.pid)
                .and_then(|p| self.probe.process_rss_mb(p)),
            active_model: active.map(|a| a.id),
            busy: self.queue.busy(),
            waiting: self.queue.waiting(),
            models,
        }
    }
}
