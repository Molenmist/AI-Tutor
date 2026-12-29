use std::{collections::HashMap, sync::Mutex, time::Duration};

#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub runs: u64,
    total_ms: u64,
    pub last_tokens_per_second: Option<f64>,
}

impl Stats {
    pub fn mean_latency_ms(&self) -> Option<u64> {
        (self.runs > 0).then(|| self.total_ms / self.runs)
    }
}

/// Live per-model figures, held in memory. Controlled benchmarking is phase 3.
#[derive(Default)]
pub struct Recorder(Mutex<HashMap<String, Stats>>);

impl Recorder {
    pub fn record(&self, id: &str, latency: Duration, tps: Option<f64>) {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let s = map.entry(id.into()).or_default();
        s.runs += 1;
        s.total_ms += latency.as_millis() as u64;
        s.last_tokens_per_second = tps;
    }
    pub fn get(&self, id: &str) -> Stats {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .copied()
            .unwrap_or_default()
    }
}
