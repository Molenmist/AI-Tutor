//! One optional owner password, in-memory sessions and a simple rate limiter.
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use rand_core::{OsRng, RngCore};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

const SESSION: Duration = Duration::from_secs(12 * 3600);

pub struct Auth {
    file: PathBuf,
    hash: Mutex<Option<String>>,
    sessions: Mutex<HashMap<String, Instant>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Auth {
    /// A missing file means no password is set. Any other read error is fatal.
    pub fn open(file: PathBuf) -> std::io::Result<Self> {
        let hash = match std::fs::read_to_string(&file) {
            Ok(h) => Some(h),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self {
            file,
            hash: Mutex::new(hash),
            sessions: Mutex::default(),
        })
    }

    pub fn required(&self) -> bool {
        lock(&self.hash).is_some()
    }

    pub fn verify(&self, password: &str) -> bool {
        lock(&self.hash)
            .as_deref()
            .and_then(|h| PasswordHash::new(h).ok())
            .is_some_and(|h| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &h)
                    .is_ok()
            })
    }

    /// Ends every existing session.
    pub fn set_password(&self, password: &str) -> Result<(), String> {
        if password.len() < 8 || password.len() > 200 {
            return Err("password must be 8 to 200 characters".into());
        }
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map_err(|e| e.to_string())?
            .to_string();
        let mut current = lock(&self.hash);
        std::fs::write(&self.file, &hash).map_err(|e| e.to_string())?;
        *current = Some(hash);
        lock(&self.sessions).clear();
        Ok(())
    }

    pub fn start_session(&self) -> String {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut s = lock(&self.sessions);
        s.retain(|_, t| t.elapsed() < SESSION);
        s.insert(token.clone(), Instant::now());
        token
    }

    pub fn valid(&self, token: &str) -> bool {
        lock(&self.sessions)
            .get(token)
            .is_some_and(|t| t.elapsed() < SESSION)
    }
}

/// At most `max` events per window, across all callers.
pub struct RateLimit {
    max: u32,
    window: Duration,
    state: Mutex<(Instant, u32)>,
}

impl RateLimit {
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            state: Mutex::new((Instant::now(), 0)),
        }
    }
    pub fn allow(&self) -> bool {
        let mut s = lock(&self.state);
        if s.0.elapsed() >= self.window {
            *s = (Instant::now(), 0);
        }
        s.1 += 1;
        s.1 <= self.max
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_sessions_and_limits() {
        let file = std::env::temp_dir().join(format!("avt-auth-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let a = Auth::open(file.clone()).expect("open");
        assert!(!a.required() && a.set_password("short").is_err());
        a.set_password("correct horse").expect("set");
        let t = a.start_session();
        assert!(
            a.required()
                && a.verify("correct horse")
                && !a.verify("wrong")
                && a.valid(&t)
                && !a.valid("x")
        );
        assert!(Auth::open(file.clone())
            .expect("reopen")
            .verify("correct horse"));
        let r = RateLimit::new(2, Duration::from_secs(60));
        assert!(r.allow() && r.allow() && !r.allow());
        let _ = std::fs::remove_file(file);
    }
}
