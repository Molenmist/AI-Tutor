//! Draws diagrams from structured data. All markup is generated here and all
//! labels are escaped, so the result is safe to insert into the page.
use ai_core::{Diagram, DiagramKind};
use std::f64::consts::{FRAC_PI_2, TAU};

const W: f64 = 170.0;
const H: f64 = 56.0;

fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            c => c.to_string(),
        })
        .collect()
}

/// At most two lines of about 20 characters.
fn wrap(label: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in label.split_whitespace() {
        let last = lines.len() - 1;
        if !lines[last].is_empty() && lines[last].chars().count() + word.chars().count() >= 20 {
            lines.push(String::new());
        }
        let line = lines.last_mut().expect("never empty");
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    let cut = lines.len() > 2;
    lines.truncate(2);
    for (i, l) in lines.iter_mut().enumerate() {
        if l.chars().count() > 20 || (cut && i == 1) {
            *l = l.chars().take(19).chain(['…']).collect();
        }
    }
    lines
}

/// Node centres and connections, shared by the SVG and PowerPoint renderers.
pub struct Layout {
    pub width: f64,
    pub height: f64,
    pub at: Vec<(f64, f64)>,
    pub links: Vec<(usize, usize)>,
    pub arrows: bool,
}

pub const BOX_W: f64 = W;
pub const BOX_H: f64 = H;

pub fn layout(d: &Diagram) -> Option<Layout> {
    let n = d.nodes.len().min(6);
    if n < 2 || d.kind == DiagramKind::None {
        return None;
    }
    let (width, height) = match d.kind {
        DiagramKind::Flow => (320.0, n as f64 * 90.0),
        _ => (600.0, 400.0),
    };
    let around = |i: usize, count: usize| {
        let a = TAU * i as f64 / count as f64 - FRAC_PI_2;
        (
            width / 2.0 + 205.0 * a.cos(),
            height / 2.0 + 155.0 * a.sin(),
        )
    };
    let at: Vec<(f64, f64)> = (0..n)
        .map(|i| match d.kind {
            DiagramKind::Flow => (width / 2.0, 45.0 + 90.0 * i as f64),
            DiagramKind::Cycle => around(i, n),
            _ if i == 0 => (width / 2.0, height / 2.0),
            _ => around(i - 1, n - 1),
        })
        .collect();
    let links: Vec<(usize, usize)> = match d.kind {
        DiagramKind::Flow => (1..n).map(|i| (i - 1, i)).collect(),
        DiagramKind::Cycle => (0..n).map(|i| (i, (i + 1) % n)).collect(),
        _ => (1..n).map(|i| (0, i)).collect(),
    };
    Some(Layout {
        width,
        height,
        at,
        links,
        arrows: d.kind != DiagramKind::ConceptMap,
    })
}

/// Ends of a connecting line, stopped at the edge of each box.
pub fn edge((x1, y1): (f64, f64), (x2, y2): (f64, f64)) -> ((f64, f64), (f64, f64)) {
    let (dx, dy) = (x2 - x1, y2 - y1);
    let t = (W / 2.0 / dx.abs()).min(H / 2.0 / dy.abs()).min(0.45);
    ((x1 + dx * t, y1 + dy * t), (x2 - dx * t, y2 - dy * t))
}

/// `step` highlights one node and dims the ones after it. `None` shows all.
pub fn render(d: &Diagram, step: Option<usize>) -> Option<String> {
    let Layout {
        width,
        height,
        at,
        links,
        arrows,
    } = layout(d)?;
    let n = at.len();
    let labels = d
        .nodes
        .iter()
        .take(n)
        .map(|s| escape(s))
        .collect::<Vec<_>>()
        .join(", ");
    let mut svg = format!(
        r#"<svg viewBox="0 0 {width} {height}" role="img" aria-label="Diagram: {labels}" style="max-width:100%;width:{width}px"><defs><marker id="tip" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto"><path d="M0 0L10 5L0 10z" fill="currentColor"/></marker></defs>"#
    );
    for (a, b) in links {
        let ((x1, y1), (x2, y2)) = edge(at[a], at[b]);
        let arrow = if arrows {
            r#" marker-end="url(#tip)""#
        } else {
            ""
        };
        svg.push_str(&format!(
            r#"<line x1="{:.0}" y1="{:.0}" x2="{:.0}" y2="{:.0}" stroke="currentColor" stroke-width="1.5"{arrow}/>"#,
            x1, y1, x2, y2
        ));
    }
    for (i, ((x, y), label)) in at.iter().zip(&d.nodes).enumerate() {
        let opacity = if step.is_some_and(|s| i > s) {
            0.25
        } else {
            1.0
        };
        let (fill, ink) = if step == Some(i) {
            ("#ffd166", "#14213a")
        } else {
            ("#1d2d4d", "#eef3fb")
        };
        svg.push_str(&format!(
            r#"<g opacity="{opacity}"><rect x="{:.0}" y="{:.0}" width="{W}" height="{H}" rx="8" fill="{fill}" stroke="currentColor"/>"#,
            x - W / 2.0, y - H / 2.0
        ));
        let lines = wrap(label);
        for (j, line) in lines.iter().enumerate() {
            let ly = y + 5.0 + (j as f64 - (lines.len() - 1) as f64 / 2.0) * 18.0;
            svg.push_str(&format!(
                r#"<text x="{x:.0}" y="{ly:.0}" text-anchor="middle" font-size="14" fill="{ink}">{}</text>"#,
                escape(line)
            ));
        }
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    Some(svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_labels_and_draws_each_kind() {
        let nodes: Vec<String> = ["<script>x</script>", "a\" onload=\"y", "b & c"]
            .map(String::from)
            .into();
        for (kind, lines) in [
            (DiagramKind::Flow, 2),
            (DiagramKind::Cycle, 3),
            (DiagramKind::ConceptMap, 2),
        ] {
            let svg = render(
                &Diagram {
                    kind,
                    nodes: nodes.clone(),
                },
                Some(1),
            )
            .expect("svg");
            assert!(
                !svg.contains("<script") && !svg.contains("onload=\"y") && !svg.contains("NaN")
            );
            assert_eq!(svg.matches("<line").count(), lines);
        }
        assert!(render(&Diagram::default(), None).is_none());
    }
}
