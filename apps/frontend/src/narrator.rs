//! Browser speech playback. Only voices that run on this device are offered,
//! because some browser voices send the text to an online service.
use wasm_bindgen::JsCast;
use web_sys::{HtmlSelectElement, SpeechSynthesis, SpeechSynthesisUtterance, SpeechSynthesisVoice};
use yew::prelude::*;

fn synth() -> Option<SpeechSynthesis> {
    web_sys::window()?.speech_synthesis().ok()
}

fn local_voices() -> Vec<SpeechSynthesisVoice> {
    synth()
        .map(|s| {
            s.get_voices()
                .iter()
                .filter_map(|v| v.dyn_into::<SpeechSynthesisVoice>().ok())
                .filter(SpeechSynthesisVoice::local_service)
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Properties, PartialEq)]
pub struct Props {
    pub text: String,
}

#[function_component]
pub fn Narrator(props: &Props) -> Html {
    let voice = use_state(|| 0usize);
    let rate = use_state(|| 1.0f32);
    let error = use_state(|| false);
    // Stop when the slide changes or the viewer closes.
    use_effect_with(props.text.clone(), |_| {
        || {
            if let Some(s) = synth() {
                s.cancel();
            }
        }
    });
    let voices = local_voices();
    let play = {
        let (text, voice, rate, error) = (
            props.text.clone(),
            voice.clone(),
            rate.clone(),
            error.clone(),
        );
        Callback::from(move |_| {
            let voices = local_voices();
            let (Some(s), Ok(u), Some(v)) = (
                synth(),
                SpeechSynthesisUtterance::new_with_text(&text),
                voices.get(*voice),
            ) else {
                error.set(true);
                return;
            };
            s.cancel();
            s.resume();
            u.set_voice(Some(v));
            u.set_rate(*rate);
            s.speak(&u);
        })
    };
    let act = |f: fn(&SpeechSynthesis)| {
        Callback::from(move |_: MouseEvent| {
            if let Some(s) = synth() {
                f(&s);
            }
        })
    };
    let pick = |state: &UseStateHandle<usize>| {
        let state = state.clone();
        Callback::from(move |e: Event| {
            state.set(
                e.target_unchecked_into::<HtmlSelectElement>()
                    .selected_index()
                    .max(0) as usize,
            )
        })
    };
    let speed = {
        let rate = rate.clone();
        Callback::from(move |e: Event| {
            rate.set(
                e.target_unchecked_into::<HtmlSelectElement>()
                    .value()
                    .parse()
                    .unwrap_or(1.0),
            )
        })
    };
    html! {
        <div class="row">
            <button onclick={play}>{"Play narration"}</button>
            <button onclick={act(SpeechSynthesis::pause)}>{"Pause"}</button>
            <button onclick={act(SpeechSynthesis::resume)}>{"Resume"}</button>
            <button onclick={act(SpeechSynthesis::cancel)}>{"Stop"}</button>
            <select onchange={speed} aria-label="Speed">
                { for [("1", "Normal speed"), ("0.75", "Slower"), ("1.25", "Faster"), ("1.5", "Fastest")].iter()
                    .map(|(v, l)| html! { <option value={*v} selected={*v == "1"}>{*l}</option> }) }
            </select>
            <select onchange={pick(&voice)} aria-label="Voice">
                { for voices.iter().enumerate().map(|(i, v)| html! { <option selected={i == *voice}>{v.name()}</option> }) }
            </select>
            if *error { <span class="error">{"No on-device voice is available in this browser. Use the audio download."}</span> }
        </div>
    }
}
