use crate::checked;
use ai_core::DocumentInfo;
use gloo_net::http::Request;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;

async fn list() -> Result<Vec<DocumentInfo>, String> {
    checked(Request::get("/api/documents").send().await)
        .await?
        .json()
        .await
        .map_err(|e| e.to_string())
}

#[function_component]
pub fn Documents() -> Html {
    let docs = use_state(Vec::<DocumentInfo>::new);
    let message = use_state(|| None::<String>);
    let busy = use_state(|| false);
    let version = use_state(|| 0u32);
    {
        let (docs, message) = (docs.clone(), message.clone());
        use_effect_with(*version, move |_| {
            spawn_local(async move {
                match list().await {
                    Ok(d) => docs.set(d),
                    Err(e) => message.set(Some(e)),
                }
            });
        });
    }
    let onchange = {
        let (version, message, busy) = (version.clone(), message.clone(), busy.clone());
        Callback::from(move |e: Event| {
            let input = e.target_unchecked_into::<HtmlInputElement>();
            let Some(file) = input.files().and_then(|f| f.get(0)) else {
                return;
            };
            input.set_value("");
            let (version, message, busy) = (version.clone(), message.clone(), busy.clone());
            busy.set(true);
            message.set(None);
            spawn_local(async move {
                let name = String::from(js_sys::encode_uri_component(&file.name()));
                let request = Request::post(&format!("/api/documents?name={name}"))
                    .header("x-avt-client", "web");
                let result = match request.body(file) {
                    Ok(r) => checked(r.send().await).await.err(),
                    Err(e) => Some(e.to_string()),
                };
                message.set(result);
                busy.set(false);
                version.set(*version + 1);
            });
        })
    };
    let remove = |id: String| {
        let (version, message) = (version.clone(), message.clone());
        Callback::from(move |_| {
            let (version, message, url) = (
                version.clone(),
                message.clone(),
                format!("/api/documents/{id}"),
            );
            spawn_local(async move {
                message.set(
                    checked(
                        Request::delete(&url)
                            .header("x-avt-client", "web")
                            .send()
                            .await,
                    )
                    .await
                    .err(),
                );
                version.set(*version + 1);
            });
        })
    };

    html! {
        <section>
            <h2>{"My Documents"}</h2>
            <p class="dim">{"PDF, Word, PowerPoint, text or Markdown, up to 20 MB. Text is indexed on this computer."}</p>
            <input type="file" accept=".pdf,.docx,.pptx,.txt,.md" disabled={*busy} {onchange} aria-label="Add a document" />
            if *busy { <p>{"Reading…"}</p> }
            if let Some(m) = &*message { <p class="error" role="alert">{m}</p> }
            if docs.is_empty() { <p>{"No documents yet. Choose a file to add one."}</p> }
            { for docs.iter().map(|d| html! {
                <div class="model" key={d.id.clone()}>
                    <strong>{&d.name}</strong><div class="dim">{format!("{} passages", d.chunks)}</div>
                    <button onclick={remove(d.id.clone())}>{"Remove"}</button>
                </div>
            }) }
        </section>
    }
}
