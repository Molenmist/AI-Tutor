use super::{http, Backend, Generation, Instance, Prompt, SYSTEM};
use crate::{policy, registry::ModelSpec, Error, Result};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct Ollama {
    pub url: String,
    pub threads: usize,
}

struct Loaded {
    client: reqwest::Client,
    url: String,
    tag: String,
    options: Value,
}

async fn post(client: &reqwest::Client, url: String, body: Value) -> Result<Value> {
    let err = |e: reqwest::Error| Error::Runtime(format!("ollama: {e}"));
    client
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(err)?
        .json()
        .await
        .map_err(err)
}

#[async_trait]
impl Backend for Ollama {
    async fn load(&self, spec: &ModelSpec) -> Result<Box<dyn Instance>> {
        let tag = spec
            .tag
            .clone()
            .ok_or_else(|| Error::Config(format!("{} has no tag", spec.id)))?;
        if !policy::is_loopback_url(&self.url) {
            return Err(Error::Privacy(
                "ollama_url must be a loopback http address".into(),
            ));
        }
        if policy::is_ollama_cloud_tag(&tag) {
            return Err(Error::Privacy(format!(
                "{tag} is a cloud-hosted Ollama model"
            )));
        }
        let client = http()?;
        // Aliases can hide a remote model, so ask Ollama before sending any content.
        let info = post(
            &client,
            format!("{}/api/show", self.url),
            json!({"model": tag}),
        )
        .await?;
        if info.get("remote_host").is_some() || info.get("remote_model").is_some() {
            return Err(Error::Privacy(format!("{tag} is served by a remote host")));
        }
        let options = json!({"num_ctx": spec.context, "num_thread": self.threads});
        let loaded = Loaded {
            client,
            url: self.url.clone(),
            tag,
            options,
        };
        post(&loaded.client, format!("{}/api/generate", loaded.url),
            json!({"model": loaded.tag, "options": loaded.options, "keep_alive": "10m", "stream": false})).await?;
        Ok(Box::new(loaded))
    }
}

#[async_trait]
impl Instance for Loaded {
    async fn healthy(&mut self) -> bool {
        self.client
            .get(format!("{}/api/version", self.url))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }

    async fn generate(&mut self, p: Prompt<'_>) -> Result<Generation> {
        let mut options = self.options.clone();
        options["num_predict"] = json!(p.max_tokens);
        let mut request = json!({
            "model": self.tag, "system": SYSTEM, "think": false, "prompt": p.text,
            "options": options, "keep_alive": "10m", "stream": false
        });
        if let Some(schema) = p.schema {
            request["format"] = schema.clone();
        }
        let body = post(&self.client, format!("{}/api/generate", self.url), request).await?;
        let text = body["response"].as_str().unwrap_or("").trim().to_string();
        if text.is_empty() {
            return Err(Error::Runtime("ollama returned no answer text".into()));
        }
        let tps = match (body["eval_count"].as_f64(), body["eval_duration"].as_f64()) {
            (Some(n), Some(ns)) if ns > 0.0 => Some(n / ns * 1e9),
            _ => None,
        };
        Ok(Generation {
            text,
            tokens_per_second: tps,
        })
    }

    async fn unload(self: Box<Self>) -> Result<()> {
        post(
            &self.client,
            format!("{}/api/generate", self.url),
            json!({"model": self.tag, "keep_alive": 0, "stream": false}),
        )
        .await
        .map(|_| ())
    }
}
