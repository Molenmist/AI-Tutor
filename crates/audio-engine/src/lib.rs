//! Downloadable narration through a replaceable provider. Playback happens in the browser.
use async_trait::async_trait;
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command};

#[derive(Debug, thiserror::Error)]
#[error("speech synthesis: {0}")]
pub struct Error(pub String);

#[async_trait]
pub trait TtsProvider: Send + Sync {
    /// Returns a WAV file.
    async fn synthesise(&self, text: &str, words_per_minute: u32) -> Result<Vec<u8>, Error>;
}

/// Runs the `espeak-ng` program. Offline, small, robotic-sounding.
pub struct Espeak {
    pub binary: PathBuf,
}

#[async_trait]
impl TtsProvider for Espeak {
    async fn synthesise(&self, text: &str, wpm: u32) -> Result<Vec<u8>, Error> {
        let fail = |e: std::io::Error| {
            Error(format!(
                "{}: {e}. Is espeak-ng installed?",
                self.binary.display()
            ))
        };
        if text.trim().is_empty() || text.len() > 4000 {
            return Err(Error("text must be 1 to 4000 bytes".into()));
        }
        // Text goes through stdin, so it can never be read as an option.
        let mut child = Command::new(&self.binary)
            .args(["--stdin", "--stdout", "-s", &wpm.clamp(80, 300).to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(fail)?;
        let mut stdin = child.stdin.take().ok_or_else(|| Error("no stdin".into()))?;
        stdin.write_all(text.as_bytes()).await.map_err(fail)?;
        drop(stdin);
        let out = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
            .await
            .map_err(|_| Error("timed out".into()))?
            .map_err(fail)?;
        if !out.status.success() || !out.stdout.starts_with(b"RIFF") {
            return Err(Error(format!("no audio produced ({})", out.status)));
        }
        Ok(out.stdout)
    }
}
