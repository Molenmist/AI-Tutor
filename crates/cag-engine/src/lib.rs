//! Application-level answer cache: LRU with a time limit and a byte limit, in memory only.
//! This is not model KV-cache reuse.
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

struct Entry {
    value: String,
    stored: Instant,
    used: u64,
}

#[derive(Default)]
struct Inner {
    map: HashMap<String, Entry>,
    bytes: usize,
    clock: u64,
}

pub struct Cache {
    inner: Mutex<Inner>,
    ttl: Duration,
    max_bytes: usize,
}

impl Cache {
    pub fn new(max_bytes: usize, ttl: Duration) -> Self {
        Self {
            inner: Mutex::default(),
            ttl,
            max_bytes,
        }
    }

    /// The key is stored whole, so different inputs can never collide.
    pub fn get(&self, key: &str) -> Option<String> {
        let mut c = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        c.clock += 1;
        let clock = c.clock;
        if c.map.get(key)?.stored.elapsed() >= self.ttl {
            Self::drop_key(&mut c, key);
            return None;
        }
        let e = c.map.get_mut(key)?;
        e.used = clock;
        Some(e.value.clone())
    }

    fn drop_key(c: &mut Inner, key: &str) {
        if let Some(e) = c.map.remove(key) {
            c.bytes -= key.len() + e.value.len();
        }
    }

    pub fn put(&self, key: String, value: String) {
        let size = key.len() + value.len();
        if size > self.max_bytes {
            return;
        }
        let mut c = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::drop_key(&mut c, &key);
        while c.bytes + size > self.max_bytes {
            let Some(oldest) = c
                .map
                .iter()
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            Self::drop_key(&mut c, &oldest);
        }
        c.clock += 1;
        let used = c.clock;
        c.bytes += size;
        c.map.insert(
            key,
            Entry {
                value,
                stored: Instant::now(),
                used,
            },
        );
    }

    pub fn clear(&self) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = Inner::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_least_recent_and_expires() {
        let c = Cache::new(12, Duration::from_secs(60));
        c.put("a".into(), "12345".into());
        c.put("b".into(), "12345".into());
        assert!(c.get("a").is_some());
        c.put("c".into(), "12345".into());
        assert!(c.get("b").is_none() && c.get("a").is_some() && c.get("c").is_some());
        let gone = Cache::new(100, Duration::ZERO);
        gone.put("a".into(), "x".into());
        assert!(gone.get("a").is_none());
    }
}
