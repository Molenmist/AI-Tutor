use crate::{checked, lessons::get};
use ai_core::{QuizResult, QuizView, TopicProgress};
use gloo_net::http::Request;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct Props {
    pub lesson_id: AttrValue,
}

#[function_component]
pub fn Quiz(props: &Props) -> Html {
    let quiz = use_state(|| None::<QuizView>);
    let answers = use_state(Vec::<String>::new);
    let result = use_state(|| None::<QuizResult>);
    let busy = use_state(|| false);
    let error = use_state(|| None::<String>);

    let start = {
        let (quiz, answers, result, busy, error, id) = (
            quiz.clone(),
            answers.clone(),
            result.clone(),
            busy.clone(),
            error.clone(),
            props.lesson_id.clone(),
        );
        Callback::from(move |_| {
            let (quiz, answers, result, busy, error) = (
                quiz.clone(),
                answers.clone(),
                result.clone(),
                busy.clone(),
                error.clone(),
            );
            let url = format!("/api/lessons/{id}/quiz");
            busy.set(true);
            error.set(None);
            spawn_local(async move {
                let made: Result<QuizView, String> = async {
                    let r = checked(
                        Request::post(&url)
                            .header("x-avt-client", "web")
                            .send()
                            .await,
                    )
                    .await?;
                    r.json().await.map_err(|e| e.to_string())
                }
                .await;
                match made {
                    Ok(q) => {
                        answers.set(vec![String::new(); q.questions.len()]);
                        result.set(None);
                        quiz.set(Some(q));
                    }
                    Err(e) => error.set(Some(e)),
                }
                busy.set(false);
            });
        })
    };
    let set = |i: usize| {
        let answers = answers.clone();
        Callback::from(move |value: String| {
            let mut a = (*answers).clone();
            a[i] = value;
            answers.set(a);
        })
    };
    let submit = {
        let (quiz, answers, result, error) =
            (quiz.clone(), answers.clone(), result.clone(), error.clone());
        Callback::from(move |_| {
            let Some(q) = &*quiz else { return };
            let (url, body) = (format!("/api/quizzes/{}", q.id), (*answers).clone());
            let (result, error) = (result.clone(), error.clone());
            spawn_local(async move {
                let graded: Result<QuizResult, String> = async {
                    let request = Request::post(&url)
                        .header("x-avt-client", "web")
                        .json(&body)
                        .map_err(|e| e.to_string())?;
                    checked(request.send().await)
                        .await?
                        .json()
                        .await
                        .map_err(|e| e.to_string())
                }
                .await;
                match graded {
                    Ok(g) => result.set(Some(g)),
                    Err(e) => error.set(Some(e)),
                }
            });
        })
    };

    html! {
        <section>
            <div class="row"><button onclick={start} disabled={*busy}>{ if *busy { "Writing questions…" } else { "Quiz me on this lesson" } }</button></div>
            if let Some(e) = &*error { <p class="error" role="alert">{e}</p> }
            if let Some(q) = &*quiz {
                <p class="dim">{format!("Level: {}. The model wrote the answer key, so question anything that looks wrong.", q.level)}</p>
                { for q.questions.iter().enumerate().map(|(i, question)| {
                    let on = set(i);
                    html! {
                        <fieldset key={format!("{}-{i}", q.id)}>
                            <legend>{&question.prompt}</legend>
                            if question.options.is_empty() {
                                <input type="text" aria-label="Your answer"
                                    oninput={Callback::from(move |e: InputEvent| on.emit(e.target_unchecked_into::<HtmlInputElement>().value()))} />
                            } else {
                                { for question.options.iter().map(|o| {
                                    let (on, value) = (on.clone(), o.clone());
                                    html! { <label class="choice"><input type="radio" name={format!("q{}-{i}", q.id)}
                                        onchange={Callback::from(move |_: Event| on.emit(value.clone()))} />{" "}{o}</label> }
                                }) }
                            }
                            if let Some(f) = result.as_ref().and_then(|r| r.feedback.get(i)) {
                                <p class={if f.correct { "ok" } else { "error" }}>
                                    { if f.correct { "Correct. ".to_string() } else { format!("Expected: {}. ", f.expected) } }{&f.explanation}
                                </p>
                            }
                        </fieldset>
                    }
                }) }
                if let Some(r) = &*result { <p role="status">{format!("Score: {:.0}%", r.score * 100.0)}</p> }
                else { <button onclick={submit}>{"Check answers"}</button> }
            }
        </section>
    }
}

#[function_component]
pub fn Progress() -> Html {
    let topics = use_state(|| None::<Result<Vec<TopicProgress>, String>>);
    {
        let topics = topics.clone();
        use_effect_with((), move |_| {
            spawn_local(async move { topics.set(Some(get("/api/progress").await)) })
        });
    }
    html! {
        <section>
            <h2>{"Learning Progress"}</h2>
            { match &*topics {
                None => html! { <p>{"Loading…"}</p> },
                Some(Err(e)) => html! { <p class="error" role="alert">{e}</p> },
                Some(Ok(t)) if t.is_empty() => html! { <p>{"No quiz results yet. Open a lesson and take its quiz."}</p> },
                Some(Ok(t)) => t.iter().map(|p| html! {
                    <div class="model" key={p.lesson_id.clone()}>
                        <strong>{&p.title}</strong>
                        <div><progress max="1" value={p.mastery.to_string()} />{format!(" {:.0}% over {} attempt(s)", p.mastery * 100.0, p.attempts)}</div>
                        if p.revise { <div class="error">{"Due for revision"}</div> }
                    </div>
                }).collect::<Html>(),
            }}
        </section>
    }
}
