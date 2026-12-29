//! Lifecycle tests with a test-only backend. No real inference happens here.
use ai_core::{AskRequest, PrivacyMode, RuntimeKind, TaskKind};
use async_trait::async_trait;
use model_manager::{
    adapters::{Backend, Generation, Instance, Prompt},
    memory::MemoryProbe,
    policy::{self, Consent},
    registry::{ModelSpec, Registry},
    Error, ModelManager, Result,
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc,
    },
};

#[derive(Default)]
struct Counters {
    live: AtomicUsize,
    peak: AtomicUsize,
    loads: AtomicUsize,
    crash_next: AtomicUsize,
}
struct Fake(Arc<Counters>);
struct FakeModel(Arc<Counters>, String, bool);

#[async_trait]
impl Backend for Fake {
    async fn load(&self, spec: &ModelSpec) -> Result<Box<dyn Instance>> {
        self.0.loads.fetch_add(1, SeqCst);
        let now = self.0.live.fetch_add(1, SeqCst) + 1;
        self.0.peak.fetch_max(now, SeqCst);
        Ok(Box::new(FakeModel(self.0.clone(), spec.id.clone(), true)))
    }
}
#[async_trait]
impl Instance for FakeModel {
    async fn healthy(&mut self) -> bool {
        self.2
    }
    async fn generate(&mut self, _: Prompt<'_>) -> Result<Generation> {
        if self.0.crash_next.swap(0, SeqCst) == 1 {
            self.2 = false;
            return Err(Error::Runtime("crash".into()));
        }
        tokio::task::yield_now().await;
        Ok(Generation {
            text: self.1.clone(),
            tokens_per_second: None,
        })
    }
    async fn unload(self: Box<Self>) -> Result<()> {
        self.0.live.fetch_sub(1, SeqCst);
        Ok(())
    }
}

struct Ram(u64);
impl MemoryProbe for Ram {
    fn total_mb(&self) -> u64 {
        8192
    }
    fn available_mb(&self) -> u64 {
        self.0
    }
}

const CONFIG: &str = r#"
[routing]
simple_question = ["small", "big"]
complex_reasoning = ["big", "small"]
[[models]]
id = "small"
name = "Small"
runtime = "llamacpp"
licence = "test"
tasks = ["simple_question"]
weights_mb = 1000
context = 1024
kv_kib_per_token = 100
overhead_mb = 100
[[models]]
id = "big"
name = "Big"
runtime = "llamacpp"
licence = "test"
tasks = ["complex_reasoning", "simple_question"]
weights_mb = 3000
context = 1024
kv_kib_per_token = 100
overhead_mb = 100
"#;

fn setup(ram: u64) -> (ModelManager, Arc<Counters>) {
    let c = Arc::new(Counters::default());
    let mut b: model_manager::loader::Backends = HashMap::new();
    b.insert(RuntimeKind::Llamacpp, Arc::new(Fake(c.clone())));
    (
        ModelManager::with(Registry::parse(CONFIG).unwrap(), b, Arc::new(Ram(ram))),
        c,
    )
}

fn ask(task: TaskKind, pin: Option<&str>) -> AskRequest {
    AskRequest {
        prompt: "q".into(),
        task,
        model_id: pin.map(Into::into),
        max_tokens: None,
        use_documents: false,
    }
}

#[tokio::test]
async fn only_one_model_is_ever_loaded() {
    let (m, c) = setup(8000);
    let small = ask(TaskKind::SimpleQuestion, Some("small"));
    let big = ask(TaskKind::ComplexReasoning, None);
    let (a, b) = tokio::join!(m.ask(&small), m.ask(&big));
    assert!(a.is_ok() && b.is_ok());
    assert_eq!(c.peak.load(SeqCst), 1);
    m.unload().await.unwrap();
    assert_eq!(c.live.load(SeqCst), 0);
}

#[tokio::test]
async fn loaded_model_is_reused_when_adequate() {
    let (m, c) = setup(8000);
    m.load("big").await.unwrap();
    let r = m.ask(&ask(TaskKind::SimpleQuestion, None)).await.unwrap();
    assert_eq!((r.model_id.as_str(), c.loads.load(SeqCst)), ("big", 1));
}

#[tokio::test]
async fn low_memory_skips_with_reason_but_never_replaces_a_pinned_model() {
    let (m, _) = setup(3000);
    let r = m.ask(&ask(TaskKind::ComplexReasoning, None)).await.unwrap();
    assert_eq!(r.model_id, "small");
    assert!(r.skipped[0].contains("insufficient memory"));
    let e = m
        .ask(&ask(TaskKind::ComplexReasoning, Some("big")))
        .await
        .unwrap_err();
    assert!(matches!(e, Error::InsufficientMemory { .. }));
}

#[tokio::test]
async fn crashed_runtime_is_reloaded_once() {
    let (m, c) = setup(8000);
    c.crash_next.store(1, SeqCst);
    assert!(m.ask(&ask(TaskKind::SimpleQuestion, None)).await.is_ok());
    assert_eq!(c.loads.load(SeqCst), 2);
}

#[test]
fn local_only_blocks_cloud_even_with_approval() {
    let all = Consent {
        approved_this_request: true,
        provider_permitted: true,
    };
    assert!(policy::authorise(PrivacyMode::LocalOnly, RuntimeKind::Cloud, all).is_err());
    assert!(policy::authorise(
        PrivacyMode::LocalFirst,
        RuntimeKind::Cloud,
        Consent::default()
    )
    .is_err());
    assert!(policy::is_ollama_cloud_tag("gpt-oss:120b-cloud"));
    assert!(!policy::is_loopback_url("http://127.0.0.1.example.com"));
}

#[test]
fn shipped_config_parses_and_defaults_to_local_only() {
    let reg = Registry::parse(include_str!("../../../configs/models.toml")).unwrap();
    assert_eq!(reg.settings.privacy_mode, PrivacyMode::LocalOnly);
}
