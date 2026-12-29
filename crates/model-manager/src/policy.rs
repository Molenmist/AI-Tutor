use crate::{Error, Result};
use ai_core::{PrivacyMode, RuntimeKind};

/// Consent gathered for one request. The default grants nothing.
#[derive(Default, Clone, Copy)]
pub struct Consent {
    pub approved_this_request: bool,
    pub provider_permitted: bool,
}

pub fn authorise(mode: PrivacyMode, runtime: RuntimeKind, consent: Consent) -> Result<()> {
    if runtime != RuntimeKind::Cloud {
        return Ok(());
    }
    match mode {
        PrivacyMode::LocalOnly => Err(Error::Privacy(
            "LOCAL_ONLY never sends data off this machine".into(),
        )),
        PrivacyMode::LocalFirst if !consent.approved_this_request => Err(Error::Privacy(
            "cloud escalation needs your approval".into(),
        )),
        PrivacyMode::CloudAllowed if !consent.provider_permitted => Err(Error::Privacy(
            "this cloud provider is not permitted".into(),
        )),
        _ => Ok(()),
    }
}

/// Ollama can proxy to hosted models; those are not local inference.
pub fn is_ollama_cloud_tag(tag: &str) -> bool {
    tag.ends_with("-cloud") || tag.ends_with(":cloud")
}

pub fn is_loopback_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "http" && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
    })
}
