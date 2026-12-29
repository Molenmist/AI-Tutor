use crate::{registry::Registry, Error, Result};
use ai_core::TaskKind;

/// Ordered candidates. A loaded model that can do the task goes first, to avoid a swap.
/// A pinned model is the only candidate.
pub fn candidates(
    reg: &Registry,
    task: TaskKind,
    pinned: Option<&str>,
    loaded: Option<&str>,
) -> Result<Vec<String>> {
    if matches!(
        task,
        TaskKind::ImageUnderstanding | TaskKind::DocumentRetrieval | TaskKind::Narration
    ) {
        return Err(Error::Unsupported(format!(
            "{task:?} has no inference path yet"
        )));
    }
    if let Some(id) = pinned {
        return Ok(vec![reg.get(id)?.id.clone()]);
    }
    let mut list = reg.routing.get(&task).cloned().unwrap_or_default();
    if let Some(i) = loaded.and_then(|l| list.iter().position(|id| id == l)) {
        let id = list.remove(i);
        list.insert(0, id);
    }
    if list.is_empty() {
        return Err(Error::NoUsableModel(format!(
            "no model is routed for {task:?}"
        )));
    }
    Ok(list)
}
