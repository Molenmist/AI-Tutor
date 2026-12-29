mod documents;
mod lessons;
mod narrator;
mod quiz;
mod settings;

use ai_core::{AskRequest, AskResponse, ModelStatus, SystemStatus, TaskKind};
use documents::Documents;
use gloo_net::http::{Request, Response};
use lessons::Lessons;
use quiz::Progress;
use settings::{Gate, Settings};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;

/// Turn a failed response into the server's message.
async fn checked(res: Result<Response, gloo_net::Error>) -> Result<Response, String> {
    let res = res.map_err(|_| "Cannot reach the API. Is it running?".to_string())?;
    if res.ok() {
        return Ok(res);
    }
    let code = res.status();
    let body: Option<serde_json::Value> = res.json().await.ok();
    Err(body
        .and_then(|b| b["error"].as_str().map(String::from))
        .unwrap_or(format!("Request failed ({code})")))
}

async fn fetch_status() -> Result<SystemStatus, String> {
    checked(Request::get("/api/status").send().await)
        .await?
        .json()
        .await
        .map_err(|e| e.to_string())
}

async fn send_ask(req: AskRequest) -> Result<AskResponse, String> {
    let request = Request::post("/api/ask")
        .header("x-avt-client", "web")
        .json(&req)
        .map_err(|e| e.to_string())?;
    checked(request.send().await)
        .await?
        .json()
        .await
        .map_err(|e| e.to_string())
}

#[derive(Properties, PartialEq)]
struct AskProps {
    hidden: bool,
}

#[function_component]
fn Ask(props: &AskProps) -> Html {
    let prompt = use_state(String::new);
    let task = use_state(|| TaskKind::EverydayExplanation);
    let busy = use_state(|| false);
    let grounded = use_state(|| false);
    let ontoggle = {
        let grounded = grounded.clone();
        Callback::from(move |e: Event| {
            grounded.set(e.target_unchecked_into::<HtmlInputElement>().checked())
        })
    };
    let answer = use_state(|| None::<Result<AskResponse, String>>);

    let oninput = {
        let prompt = prompt.clone();
        Callback::from(move |e: InputEvent| {
            prompt.set(e.target_unchecked_into::<HtmlTextAreaElement>().value())
        })
    };
    let onchange = {
        let task = task.clone();
        Callback::from(move |e: Event| {
            task.set(
                match e
                    .target_unchecked_into::<HtmlSelectElement>()
                    .value()
                    .as_str()
                {
                    "simple" => TaskKind::SimpleQuestion,
                    "complex" => TaskKind::ComplexReasoning,
                    "coding" => TaskKind::Coding,
                    _ => TaskKind::EverydayExplanation,
                },
            )
        })
    };
    let onclick = {
        let (prompt, task, busy, answer) =
            (prompt.clone(), task.clone(), busy.clone(), answer.clone());
        let grounded = grounded.clone();
        Callback::from(move |_| {
            let req = AskRequest {
                prompt: (*prompt).clone(),
                task: *task,
                model_id: None,
                max_tokens: None,
                use_documents: *grounded,
            };
            let (busy, answer) = (busy.clone(), answer.clone());
            busy.set(true);
            answer.set(None);
            spawn_local(async move {
                answer.set(Some(send_ask(req).await));
                busy.set(false);
            });
        })
    };

    html! {
        <section hidden={props.hidden}>
            <h2>{"Ask your teacher"}</h2>
            <textarea {oninput} aria-label="Your question" placeholder="Why does the moon have phases?" />
            <div class="row">
                <select {onchange} aria-label="Kind of help">
                    <option value="everyday" selected={true}>{"Explain it"}</option>
                    <option value="simple">{"Quick answer"}</option>
                    <option value="complex">{"Reason it through"}</option>
                    <option value="coding">{"Help with code"}</option>
                </select>
                <label><input type="checkbox" onchange={ontoggle} />{" Answer from my documents"}</label>
                <button {onclick} disabled={*busy || prompt.trim().is_empty()}>{ if *busy { "Thinking…" } else { "Ask" } }</button>
            </div>
            { match &*answer {
                None => html! {},
                Some(Err(e)) => html! { <p class="error" role="alert">{e}</p> },
                Some(Ok(a)) => html! {
                    <>
                        <div class="answer">{&a.text}</div>
                        if !a.sources.is_empty() {
                            <h2>{"Passages given to the model"}</h2>
                            <p class="dim">{"Check the answer against these. The model can misread or miscite them."}</p>
                            { for a.sources.iter().map(|s| html! {
                                <details>
                                    <summary>{format!("[{}] {}, {}", s.number, s.document, s.location)}</summary>
                                    <p>{&s.text}</p>
                                </details>
                            }) }
                        }
                        <p class="dim">{format!("Answered by {} in {:.1} s{}. Check important facts.", a.model_id, a.latency_ms as f64 / 1000.0, if a.cached { ", reused from cache" } else { "" })}</p>
                        { for a.skipped.iter().map(|s| html! { <p class="dim">{format!("Skipped {s}")}</p> }) }
                    </>
                },
            }}
        </section>
    }
}

fn model_row(m: &ModelStatus, act: &Callback<String>) -> Html {
    let state = if m.loaded {
        "Loaded"
    } else if !m.installed {
        "Not installed"
    } else if m.fits_now {
        "Ready"
    } else {
        "Cannot load now"
    };
    let size = m.weights_mb.map_or("unknown".into(), |v| format!("{v} MB"));
    let ram = m
        .estimated_ram_mb
        .map_or("unknown".into(), |v| format!("about {v} MB"));
    let speed = m
        .last_tokens_per_second
        .map_or("not measured".into(), |v| format!("{v:.1} tokens/s"));
    let tasks = m
        .tasks
        .iter()
        .map(|t| format!("{t:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let onclick = {
        let (act, id) = (act.clone(), m.id.clone());
        Callback::from(move |_| act.emit(format!("/api/models/{id}/load")))
    };
    html! {
        <div class="model" key={m.id.clone()}>
            <strong>{&m.name}</strong>{format!(" · {state}")}
            <div class="dim">{format!("Runtime {:?}, licence {}. File {size}, RAM {ram}, speed {speed}.", m.runtime, m.licence)}</div>
            <div class="dim">{format!("Tasks: {tasks}")}</div>
            <button {onclick} disabled={m.loaded || !m.fits_now}>{"Load"}</button>
        </div>
    }
}

#[function_component]
fn App() -> Html {
    let page = use_state(|| "ask");
    let status = use_state(|| None::<SystemStatus>);
    let error = use_state(|| None::<String>);

    {
        let status = status.clone();
        use_effect_with((), move |_| {
            let poll = move || {
                let status = status.clone();
                spawn_local(async move { status.set(fetch_status().await.ok()) });
            };
            poll();
            let timer = gloo_timers::callback::Interval::new(3000, poll);
            move || drop(timer)
        });
    }
    let act = {
        let error = error.clone();
        Callback::from(move |url: String| {
            let error = error.clone();
            error.set(None);
            spawn_local(async move {
                let res = Request::post(&url)
                    .header("x-avt-client", "web")
                    .send()
                    .await;
                error.set(checked(res).await.err());
            });
        })
    };
    let tab = |id: &'static str, label: &str| {
        let onclick = {
            let page = page.clone();
            Callback::from(move |_| page.set(id))
        };
        html! { <button {onclick} aria-current={(*page == id).then_some("page")}>{label}</button> }
    };
    let mode = status.as_ref().map_or("API offline".to_string(), |s| {
        serde_json::to_value(s.privacy_mode)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default()
    });

    let models = status.as_ref().map(|s| {
        let pct = |v: u64| format!("width:{}%", v * 100 / s.total_ram_mb.max(1));
        let used = s.total_ram_mb.saturating_sub(s.available_ram_mb);
        let model = s.active_rss_mb.unwrap_or(0).min(used);
        let unload = { let act = act.clone(); Callback::from(move |_| act.emit("/api/models/unload".into())) };
        html! {
            <>
                <div class="meter" role="img" aria-label="Memory use">
                    <i style={format!("{};background:#6c83b5", pct(used - model))} />
                    <i style={format!("{};background:var(--mark)", pct(model))} />
                </div>
                <p>{format!("{} of {} MB free. {} MB is held in reserve.", s.available_ram_mb, s.total_ram_mb, s.reserve_ram_mb)}</p>
                <p class="dim">{format!("Active: {}. {}. {} waiting.", s.active_model.as_deref().unwrap_or("none"), if s.busy { "Busy" } else { "Idle" }, s.waiting)}</p>
                <button onclick={unload} disabled={s.active_model.is_none()}>{"Unload model"}</button>
                { for s.models.iter().map(|m| model_row(m, &act)) }
            </>
        }
    });

    html! {
        <>
            <header><h1>{"AI Visual Teacher"}</h1><span class="mode">{mode}</span></header>
            <div class="layout">
                <nav>
                    { tab("ask", "Ask AI Teacher") }
                    { tab("lessons", "Create a Lesson") }
                    { tab("documents", "My Documents") }
                    { tab("progress", "Learning Progress") }
                    { tab("models", "Model Manager") }
                    { tab("settings", "Settings") }
                    <span>{"Not built yet:"}</span>
                    { for ["Dashboard",  "Visual Learning", ]
                        .iter().map(|n| html! { <span>{*n}</span> }) }
                </nav>
                <main>
                    <Ask hidden={*page != "ask"} />
                    <Lessons hidden={*page != "lessons"} />
                    if *page == "settings" {
                        <Settings />
                    }
                    if *page == "progress" {
                        <Progress />
                    }
                    if *page == "documents" {
                        <Documents />
                    }
                    if *page == "models" {
                        <h2>{"Model Manager"}</h2>
                        if let Some(e) = &*error { <p class="error" role="alert">{e}</p> }
                        { models.unwrap_or_else(|| html! { <p>{"Start the API to see your models."}</p> }) }
                    }
                </main>
            </div>
        </>
    }
}

#[function_component]
fn Root() -> Html {
    html! { <Gate><App /></Gate> }
}

fn main() {
    yew::Renderer::<Root>::new().render();
}
