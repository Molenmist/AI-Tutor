//! UTCP manual (HTTP call templates) and safe local tools.
//! Follows the published manual shape; not certified or tested against a UTCP client.
use serde_json::{json, Value};

/// `base` is this server's origin.
pub fn manual(base: &str) -> Value {
    let http = |method: &str, path: &str| {
        json!({
            "call_template_type": "http", "http_method": method, "url": format!("{base}{path}"),
            "headers": {"x-avt-client": "utcp"}, "body_field": "body"
        })
    };
    let tool =
        |name: &str, description: &str, properties: Value, required: Value, template: Value| {
            json!({
                "name": name, "description": description, "tags": ["education"],
                "inputs": {"type": "object", "properties": properties, "required": required},
                "outputs": {"type": "object"}, "tool_call_template": template
            })
        };
    let body = |props: Value, required: Value| json!({"body": {"type": "object", "properties": props, "required": required}});
    let id = json!({"id": {"type": "string"}});
    json!({
        "manual_version": "1.0.0", "utcp_version": "1.0.1",
        "info": {"title": "AI Visual Teacher", "version": "0.1.0", "description": "Local teaching tools"},
        "tools": [
            tool("calculator", "Evaluate arithmetic with + - * / ^ and brackets.",
                body(json!({"expression": {"type": "string"}}), json!(["expression"])), json!(["body"]),
                http("POST", "/api/tools/calculator")),
            tool("knowledge_search", "Keyword search of uploaded documents.",
                body(json!({"query": {"type": "string"}}), json!(["query"])), json!(["body"]),
                http("POST", "/api/tools/knowledge_search")),
            tool("diagram_generator", "Draw an SVG flow, cycle or concept map from labels.",
                body(json!({"kind": {"enum": ["flow", "cycle", "concept_map"]}, "nodes": {"type": "array", "items": {"type": "string"}}}),
                    json!(["kind", "nodes"])), json!(["body"]), http("POST", "/api/tools/diagram_generator")),
            tool("lesson_planner", "Write and save a lesson with the local model.",
                body(json!({"topic": {"type": "string"}, "use_documents": {"type": "boolean"}}), json!(["topic"])),
                json!(["body"]), http("POST", "/api/lessons")),
            tool("quiz_generator", "Write a quiz for a saved lesson.", id.clone(), json!(["id"]),
                http("POST", "/api/lessons/{id}/quiz")),
            tool("presentation_generator", "Download a saved lesson as PPTX.", id, json!(["id"]),
                http("GET", "/api/lessons/{id}/pptx")),
        ]
    })
}

/// Recursive-descent arithmetic. No variables, functions or code execution.
pub fn calculate(expr: &str) -> Result<f64, String> {
    if expr.len() > 200 {
        return Err("expression is too long".into());
    }
    let chars: Vec<char> = expr.chars().filter(|c| !c.is_whitespace()).collect();
    let mut p = Parser {
        chars,
        at: 0,
        depth: 0,
    };
    let v = p.sum()?;
    if p.at != p.chars.len() {
        return Err(format!("unexpected '{}'", p.chars[p.at]));
    }
    v.is_finite()
        .then_some(v)
        .ok_or_else(|| "result is not a finite number".into())
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    depth: u8,
}

impl Parser {
    fn eat(&mut self, c: char) -> bool {
        let hit = self.chars.get(self.at) == Some(&c);
        self.at += usize::from(hit);
        hit
    }
    fn sum(&mut self) -> Result<f64, String> {
        let mut v = self.product()?;
        loop {
            if self.eat('+') {
                v += self.product()?;
            } else if self.eat('-') {
                v -= self.product()?;
            } else {
                return Ok(v);
            }
        }
    }
    fn product(&mut self) -> Result<f64, String> {
        let mut v = self.signed()?;
        loop {
            if self.eat('*') {
                v *= self.signed()?;
            } else if self.eat('/') {
                v /= self.signed()?;
            } else {
                return Ok(v);
            }
        }
    }
    /// Unary minus binds more loosely than power: -2^2 is -4.
    fn signed(&mut self) -> Result<f64, String> {
        self.depth += 1;
        if self.depth > 40 {
            return Err("expression is nested too deeply".into());
        }
        let v = if self.eat('-') {
            -self.signed()?
        } else {
            let base = self.atom()?;
            if self.eat('^') {
                base.powf(self.signed()?)
            } else {
                base
            }
        };
        self.depth -= 1;
        Ok(v)
    }
    fn atom(&mut self) -> Result<f64, String> {
        if self.eat('(') {
            let v = self.sum()?;
            return if self.eat(')') {
                Ok(v)
            } else {
                Err("missing ')'".into())
            };
        }
        let start = self.at;
        while self
            .chars
            .get(self.at)
            .is_some_and(|c| c.is_ascii_digit() || *c == '.')
        {
            self.at += 1;
        }
        self.chars[start..self.at]
            .iter()
            .collect::<String>()
            .parse()
            .map_err(|_| "expected a number".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_and_limits() {
        assert_eq!(calculate("2 + 3 * (4 - 1)"), Ok(11.0));
        assert_eq!(calculate("-2^2"), Ok(-4.0));
        assert_eq!(calculate("2^-1"), Ok(0.5));
        for bad in ["1/0", "2+", "system(1)", &"(".repeat(100), &"-".repeat(150)] {
            assert!(calculate(bad).is_err(), "{bad}");
        }
    }
}
