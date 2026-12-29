use crate::{registry::ModelSpec, Error, Result};
use sysinfo::{Pid, ProcessesToUpdate, System};

pub trait MemoryProbe: Send + Sync {
    fn total_mb(&self) -> u64;
    fn available_mb(&self) -> u64;
    fn process_rss_mb(&self, _pid: u32) -> Option<u64> {
        None
    }
}

pub struct SystemProbe;

impl MemoryProbe for SystemProbe {
    fn total_mb(&self) -> u64 {
        let mut s = System::new();
        s.refresh_memory();
        s.total_memory() / 1_048_576
    }
    fn available_mb(&self) -> u64 {
        let mut s = System::new();
        s.refresh_memory();
        s.available_memory() / 1_048_576
    }
    fn process_rss_mb(&self, pid: u32) -> Option<u64> {
        let mut s = System::new();
        let pid = Pid::from_u32(pid);
        s.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
        s.process(pid).map(|p| p.memory() / 1_048_576)
    }
}

/// Size of the weights, or None when the model is not installed.
pub fn weights_mb(spec: &ModelSpec) -> Option<u64> {
    match &spec.path {
        Some(p) => std::fs::metadata(p)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len().div_ceil(1_048_576)),
        None => spec.weights_mb,
    }
}

/// Weights (+10% for runtime buffers) + KV cache + fixed overhead.
/// An estimate, not a guarantee.
pub fn estimate_mb(spec: &ModelSpec) -> Option<u64> {
    let w = weights_mb(spec)?;
    Some(
        w + w / 10
            + u64::from(spec.context) * u64::from(spec.kv_kib_per_token) / 1024
            + spec.overhead_mb,
    )
}

/// `freed` is memory that will be released by unloading the current model.
pub fn admit(need: u64, reserve: u64, available: u64, freed: u64) -> Result<()> {
    if need.saturating_add(reserve) <= available.saturating_add(freed) {
        Ok(())
    } else {
        Err(Error::InsufficientMemory {
            need,
            reserve,
            available,
        })
    }
}
