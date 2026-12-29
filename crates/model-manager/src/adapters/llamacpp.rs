//! Runs `llama-server` as a child process bound to loopback.
use super::{http, Backend, Generation, Instance, Prompt, SYSTEM};
use crate::{registry::ModelSpec, Error, Result};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::process::{Child, Command};

pub struct LlamaServer {
    pub binary: PathBuf,
    pub threads: usize,
    /// Flags only this build understands.
    pub extra_args: &'static [&'static str],
}

struct Server {
    child: Child,
    base: String,
    client: reqwest::Client,
}

#[async_trait]
impl Backend for LlamaServer {
    async fn load(&self, spec: &ModelSpec) -> Result<Box<dyn Instance>> {
        let model = spec
            .path
            .as_ref()
            .ok_or_else(|| Error::Config(format!("{} has no path", spec.id)))?;
        if !self.binary.is_file() {
            return Err(Error::Runtime(format!(
                "server binary not found: {}",
                self.binary.display()
            )));
        }
        // Ask the OS for a free port, then hand it to the server.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map_err(|e| Error::Runtime(e.to_string()))?
            .port();
        let child = Command::new(&self.binary)
            .arg("-m")
            .arg(model)
            .args(["-c", &spec.context.to_string()])
            .args(["-t", &self.threads.to_string()])
            .args([
                "-np",
                "1",
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
            ])
            .args(self.extra_args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| Error::Runtime(format!("cannot start server: {e}")))?;
        let mut server = Server {
            child,
            base: format!("http://127.0.0.1:{port}"),
            client: http()?,
        };
        // The caller's timeout bounds this loop.
        loop {
            if let Ok(Some(status)) = server.child.try_wait() {
                return Err(Error::Runtime(format!(
                    "server exited while loading ({status})"
                )));
            }
            if server.healthy().await {
                return Ok(Box::new(server));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

#[async_trait]
impl Instance for Server {
    async fn healthy(&mut self) -> bool {
        if !matches!(self.child.try_wait(), Ok(None)) {
            return false;
        }
        let req = self
            .client
            .get(format!("{}/health", self.base))
            .timeout(Duration::from_secs(5));
        req.send().await.is_ok_and(|r| r.status().is_success())
    }

    async fn generate(&mut self, p: Prompt<'_>) -> Result<Generation> {
        let err = |e: reqwest::Error| Error::Runtime(e.to_string());
        let mut request = json!({
            "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": p.text}],
            "max_tokens": p.max_tokens, "temperature": 0.4, "stream": false,
            "chat_template_kwargs": {"enable_thinking": false}
        });
        if let Some(schema) = p.schema {
            request["response_format"] =
                json!({"type": "json_schema", "json_schema": {"schema": schema}});
        }
        let response = self
            .client
            .post(format!("{}/v1/chat/completions", self.base))
            .json(&request)
            .send()
            .await
            .map_err(err)?;
        let status = response.status();
        let body: Value = response.json().await.map_err(err)?;
        if !status.is_success() {
            let detail = body["error"]["message"].as_str().unwrap_or("no detail");
            return Err(Error::Runtime(format!(
                "llama-server {status}: {detail}. Structured output that is cut off at the token limit fails this way."
            )));
        }
        let text = body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        if text.is_empty() {
            return Err(Error::Runtime(
                "model returned no answer text (try a higher max_tokens)".into(),
            ));
        }
        Ok(Generation {
            text,
            tokens_per_second: body["timings"]["predicted_per_second"].as_f64(),
        })
    }

    async fn embed(&mut self, text: &str) -> Result<Vec<f32>> {
        let err = |e: reqwest::Error| Error::Runtime(format!("embedding: {e}"));
        let body: Value = self
            .client
            .post(format!("{}/v1/embeddings", self.base))
            .json(&json!({ "input": text }))
            .send()
            .await
            .map_err(err)?
            .error_for_status()
            .map_err(err)?
            .json()
            .await
            .map_err(err)?;
        serde_json::from_value(body["data"][0]["embedding"].clone())
            .map_err(|e| Error::Runtime(format!("embedding: {e}")))
    }

    async fn unload(mut self: Box<Self>) -> Result<()> {
        // kill() also waits, so memory is released before the next load.
        self.child
            .kill()
            .await
            .map_err(|e| Error::Runtime(e.to_string()))
    }

    fn pid(&self) -> Option<u32> {
        self.child.id()
    }
}
