use crate::{checked, lessons::get};
use gloo_net::http::Request;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;

async fn post(url: &str, body: serde_json::Value) -> Result<(), String> {
    let request = Request::post(url)
        .header("x-avt-client", "web")
        .json(&body)
        .map_err(|e| e.to_string())?;
    checked(request.send().await).await.map(|_| ())
}

fn input(state: &UseStateHandle<String>) -> Callback<InputEvent> {
    let state = state.clone();
    Callback::from(move |e: InputEvent| {
        state.set(e.target_unchecked_into::<HtmlInputElement>().value())
    })
}

fn reload() {
    if let Some(w) = web_sys::window() {
        let _ = w.location().reload();
    }
}

#[derive(Properties, PartialEq)]
pub struct GateProps {
    pub children: Html,
}

/// Shows the sign-in form when a password is set and there is no session.
#[function_component]
pub fn Gate(props: &GateProps) -> Html {
    let locked = use_state(|| None::<bool>);
    let password = use_state(String::new);
    let error = use_state(|| None::<String>);
    {
        let locked = locked.clone();
        use_effect_with((), move |_| {
            spawn_local(async move {
                let status: Result<serde_json::Value, String> = get("/api/auth/status").await;
                locked.set(Some(status.is_ok_and(|s| s["signed_in"] == false)));
            })
        });
    }
    let onclick = {
        let (password, error) = (password.clone(), error.clone());
        Callback::from(move |_| {
            let (body, error) = (serde_json::json!({"password": *password}), error.clone());
            spawn_local(async move {
                match post("/api/auth/login", body).await {
                    Ok(()) => reload(),
                    Err(e) => error.set(Some(e)),
                }
            });
        })
    };
    match *locked {
        None => html! {},
        Some(false) => props.children.clone(),
        Some(true) => html! {
            <main>
                <h2>{"Sign in to AI Visual Teacher"}</h2>
                <input type="password" aria-label="Password" oninput={input(&password)} />{" "}
                <button {onclick}>{"Sign in"}</button>
                if let Some(e) = &*error { <p class="error" role="alert">{e}</p> }
            </main>
        },
    }
}

#[function_component]
pub fn Settings() -> Html {
    let current = use_state(String::new);
    let new = use_state(String::new);
    let message = use_state(|| None::<String>);
    let onclick = {
        let (current, new, message) = (current.clone(), new.clone(), message.clone());
        Callback::from(move |_| {
            let (body, message) = (
                serde_json::json!({"current": *current, "new": *new}),
                message.clone(),
            );
            spawn_local(async move {
                let done = post("/api/auth/password", body).await;
                message.set(Some(done.map_or_else(|e| e, |()| "Password saved.".into())));
            });
        })
    };
    html! {
        <section>
            <h2>{"Settings"}</h2>
            <p>{"Set a password to stop other people on this computer from opening your lessons and documents."}</p>
            <div class="row">
                <label>{"Current password "}<input type="password" oninput={input(&current)} /></label>
                <label>{"New password "}<input type="password" oninput={input(&new)} /></label>
                <button {onclick}>{"Save password"}</button>
            </div>
            if let Some(m) = &*message { <p role="status">{m}</p> }
            <p class="dim">{"Leave Current password empty the first time. The password does not encrypt files on disk."}</p>
            <p class="dim">{"Privacy mode, models and memory limits are set in configs/models.toml."}</p>
        </section>
    }
}
