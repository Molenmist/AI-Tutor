use crate::{checked, narrator::Narrator, quiz::Quiz};
use ai_core::{Lesson, LessonRequest, LessonSummary};
use gloo_net::http::Request;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;

pub async fn get<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    checked(Request::get(url).send().await)
        .await?
        .json()
        .await
        .map_err(|e| e.to_string())
}

async fn create(req: LessonRequest) -> Result<Lesson, String> {
    let request = Request::post("/api/lessons")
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
pub struct Props {
    pub hidden: bool,
}

#[function_component]
pub fn Lessons(props: &Props) -> Html {
    let topic = use_state(String::new);
    let grounded = use_state(|| false);
    let busy = use_state(|| false);
    let error = use_state(|| None::<String>);
    let saved = use_state(Vec::<LessonSummary>::new);
    let lesson = use_state(|| None::<Lesson>);
    let slide = use_state(|| 0usize);
    let step = use_state(|| None::<usize>);
    {
        // Refresh after a lesson is opened or made.
        let saved = saved.clone();
        use_effect_with(
            (lesson.as_ref().map(|l| l.id.clone()), props.hidden),
            move |_| {
                spawn_local(async move {
                    if let Ok(list) = get("/api/lessons").await {
                        saved.set(list);
                    }
                });
            },
        );
    }
    let show = {
        let (lesson, slide, step, error) =
            (lesson.clone(), slide.clone(), step.clone(), error.clone());
        Callback::from(move |result: Result<Lesson, String>| match result {
            Ok(l) => {
                slide.set(0);
                step.set(None);
                error.set(None);
                lesson.set(Some(l));
            }
            Err(e) => error.set(Some(e)),
        })
    };
    let generate = {
        let (topic, grounded, busy, error, show) = (
            topic.clone(),
            grounded.clone(),
            busy.clone(),
            error.clone(),
            show.clone(),
        );
        Callback::from(move |_| {
            let req = LessonRequest {
                topic: (*topic).clone(),
                use_documents: *grounded,
            };
            let (busy, show) = (busy.clone(), show.clone());
            busy.set(true);
            error.set(None);
            spawn_local(async move {
                show.emit(create(req).await);
                busy.set(false);
            });
        })
    };
    let oninput = {
        let topic = topic.clone();
        Callback::from(move |e: InputEvent| {
            topic.set(e.target_unchecked_into::<HtmlInputElement>().value())
        })
    };
    let ontoggle = {
        let grounded = grounded.clone();
        Callback::from(move |e: Event| {
            grounded.set(e.target_unchecked_into::<HtmlInputElement>().checked())
        })
    };
    let go = |to: usize| {
        let (slide, step) = (slide.clone(), step.clone());
        Callback::from(move |_| {
            slide.set(to);
            step.set(None);
        })
    };

    let viewer = lesson.as_ref().and_then(|l| {
        let i = (*slide).min(l.slides.len().checked_sub(1)?);
        let s = &l.slides[i];
        let nodes = s.diagram.nodes.len();
        let next_step = {
            let step = step.clone();
            Callback::from(move |_| {
                step.set(match *step {
                    None => Some(0),
                    Some(n) if n + 1 < nodes => Some(n + 1),
                    Some(_) => None,
                })
            })
        };
        Some(html! {
            <article>
                <h2>{&l.title}</h2>
                <p><a href={format!("/api/lessons/{}/pptx", l.id)} download="lesson.pptx">{"Download as PowerPoint"}</a></p>
                <p class="dim">{format!("Slide {} of {}. Written by {}. Check facts before relying on them.", i + 1, l.slides.len(), l.model_id)}</p>
                <h3>{&s.heading}</h3>
                <ul>{ for s.points.iter().map(|p| html! { <li>{p}</li> }) }</ul>
                if let Some(svg) = visual_engine::render(&s.diagram, *step) {
                    { Html::from_html_unchecked(svg.into()) }
                    <div><button onclick={next_step}>{ if step.is_none() { "Walk through the diagram" } else { "Next step" } }</button></div>
                }
                <details><summary>{"Narration script"}</summary><p>{&s.narration}</p></details>
                <Narrator text={s.narration.clone()} />
                <p><a href={format!("/api/lessons/{}/audio/{}", l.id, i + 1)} download="slide.wav">{"Download this slide's audio"}</a></p>
                <div class="row">
                    <button onclick={go(i.saturating_sub(1))} disabled={i == 0}>{"Previous slide"}</button>
                    <button onclick={go(i + 1)} disabled={i + 1 == l.slides.len()}>{"Next slide"}</button>
                </div>
                <Quiz key={l.id.clone()} lesson_id={l.id.clone()} />
                if !l.sources.is_empty() {
                    <h3>{"Passages used"}</h3>
                    { for l.sources.iter().map(|x| html! {
                        <details><summary>{format!("[{}] {}, {}", x.number, x.document, x.location)}</summary><p>{&x.text}</p></details>
                    }) }
                }
            </article>
        })
    });

    html! {
        <section hidden={props.hidden}>
            <h2>{"Create a Lesson"}</h2>
            <input type="text" {oninput} maxlength="200" aria-label="Lesson topic" placeholder="The water cycle" />
            <div class="row">
                <label><input type="checkbox" onchange={ontoggle} />{" Base it on my documents"}</label>
                <button onclick={generate} disabled={*busy || topic.trim().is_empty()}>{"Create lesson"}</button>
            </div>
            if *busy { <p role="status">{"Writing the lesson. On a CPU this can take several minutes."}</p> }
            if let Some(e) = &*error { <p class="error" role="alert">{e}</p> }
            if !saved.is_empty() {
                <div class="row">
                    <span class="dim">{"Saved lessons"}</span>
                    { for saved.iter().take(8).map(|x| {
                        let (show, url) = (show.clone(), format!("/api/lessons/{}", x.id));
                        let onclick = Callback::from(move |_| {
                            let (show, url) = (show.clone(), url.clone());
                            spawn_local(async move { show.emit(get(&url).await) });
                        });
                        html! { <button {onclick} key={x.id.clone()}>{&x.title}</button> }
                    }) }
                </div>
            }
            { viewer.unwrap_or_default() }
        </section>
    }
}
