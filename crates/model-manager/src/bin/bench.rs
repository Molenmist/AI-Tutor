//! Usage: cargo run --release -p model-manager --bin bench -- <model-id>...
use ai_core::{AskRequest, TaskKind};
use model_manager::{registry::Registry, ModelManager};
use serde::Deserialize;
use std::{
    fmt::Write,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
struct Set {
    prompt: Vec<Case>,
}
#[derive(Deserialize)]
struct Case {
    text: String,
    expect: Option<String>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ids: Vec<String> = std::env::args().skip(1).collect();
    if ids.is_empty() {
        return Err("give at least one model id, for example: qwen3-4b bitnet-2b".into());
    }
    let config = std::env::var("AVT_CONFIG").unwrap_or_else(|_| "configs/models.toml".into());
    let manager = ModelManager::new(Registry::load(config.as_ref())?);
    let set: Set = toml::from_str(&std::fs::read_to_string("configs/bench-prompts.toml")?)?;

    let mut summary = String::from("| Model | Load s | Mean answer s | Mean tokens/s | Peak RSS MB | Checks passed |\n|---|---|---|---|---|---|\n");
    let mut detail = String::new();
    let mut failures = 0;

    for id in &ids {
        manager.unload().await?;
        let start = Instant::now();
        if let Err(e) = manager.load(id).await {
            writeln!(detail, "## {id}\n\nDid not load: {e}\n")?;
            writeln!(summary, "| {id} | failed | | | | |")?;
            failures += 1;
            continue;
        }
        let load = start.elapsed().as_secs_f64();
        writeln!(detail, "## {id}\n")?;
        let (mut secs, mut tps, mut peak) = (Vec::new(), Vec::new(), 0u64);
        let (mut passed, mut checks) = (0, 0);
        for case in &set.prompt {
            let req = AskRequest {
                prompt: case.text.clone(),
                task: TaskKind::SimpleQuestion,
                model_id: Some(id.clone()),
                max_tokens: None,
                use_documents: false,
            };
            let answer = manager.ask(&req);
            tokio::pin!(answer);
            // Sample process memory while the model is generating.
            let result = loop {
                peak = peak.max(manager.status().active_rss_mb.unwrap_or(0));
                tokio::select! {
                    r = &mut answer => break r,
                    () = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
            };
            checks += usize::from(case.expect.is_some());
            match result {
                Ok(a) => {
                    secs.push(a.latency_ms as f64 / 1000.0);
                    tps.extend(a.tokens_per_second);
                    if case
                        .expect
                        .as_ref()
                        .is_some_and(|x| a.text.to_lowercase().contains(x))
                    {
                        passed += 1;
                    }
                    writeln!(detail, "**{}**\n\n{}\n", case.text, a.text)?;
                }
                Err(e) => {
                    failures += 1;
                    writeln!(detail, "**{}**\n\nFailed: {e}\n", case.text)?;
                }
            }
        }
        let mean = |v: &[f64]| {
            if v.is_empty() {
                "n/a".into()
            } else {
                format!("{:.1}", v.iter().sum::<f64>() / v.len() as f64)
            }
        };
        let rss = if peak == 0 {
            "n/a".into()
        } else {
            peak.to_string()
        };
        writeln!(
            summary,
            "| {id} | {load:.1} | {} | {} | {rss} | {passed}/{checks} |",
            mean(&secs),
            mean(&tps)
        )?;
    }
    manager.unload().await?;

    let status = manager.status();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let path = format!("docs/benchmarks/run-{stamp}.md");
    std::fs::create_dir_all("docs/benchmarks")?;
    std::fs::write(&path, format!(
        "# Benchmark\n\nOS {}, RAM {} MB. Thinking mode off. One run per prompt.\n\n{summary}\n{detail}",
        std::env::consts::OS, status.total_ram_mb))?;
    println!("{summary}\nReport: {path}");
    if failures > 0 {
        return Err(format!("{failures} failure(s), see the report").into());
    }
    Ok(())
}
