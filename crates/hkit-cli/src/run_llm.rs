//! Pure aggregation of `llm.call` spans for `hkit run end` verdict metrics.

use hkit_core::otel::attr_i64;
use serde_json::Value;

/// (count, input tokens, output tokens) aggregated from `llm.call` spans.
pub(crate) fn aggregate_llm_spans(input: impl LlmTraceInput) -> (i64, i64, i64) {
    let mut count = 0i64;
    let mut tin = 0i64;
    let mut tout = 0i64;
    for span in input.llm_spans() {
        if span.get("name").and_then(Value::as_str) != Some("llm.call") {
            continue;
        }
        count += 1;
        tin += span_attr_i64(&span, LLM_INPUT_KEYS).unwrap_or(0);
        tout += span_attr_i64(&span, LLM_OUTPUT_KEYS).unwrap_or(0);
    }
    (count, tin, tout)
}

/// Derive a cost in cents from an `llm.call` span when a cost attribute exists.
pub(crate) fn llm_span_cost_cents(span: &Value) -> i64 {
    for key in [
        "hkit.cost_cents",
        "gen_ai.usage.cost_cents",
        "llm.usage.cost_cents",
        "cost_cents",
    ] {
        if span
            .get("attributes")
            .and_then(Value::as_array)
            .map(|attrs| {
                attrs
                    .iter()
                    .any(|kv| kv.get("key").and_then(Value::as_str) == Some(key))
            })
            .unwrap_or(false)
        {
            return attr_i64(span, key);
        }
    }
    0
}

pub(crate) trait LlmTraceInput {
    fn llm_spans(&self) -> Vec<Value>;
}

impl LlmTraceInput for &Value {
    fn llm_spans(&self) -> Vec<Value> {
        let mut out = Vec::new();
        collect_spans(self, &mut out);
        out.into_iter().cloned().collect()
    }
}
impl LlmTraceInput for Value {
    fn llm_spans(&self) -> Vec<Value> {
        let mut out = Vec::new();
        collect_spans(self, &mut out);
        out.into_iter().cloned().collect()
    }
}
impl LlmTraceInput for &[Value] {
    fn llm_spans(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for span in *self {
            collect_spans(span, &mut out);
        }
        out.into_iter().cloned().collect()
    }
}
impl LlmTraceInput for Vec<Value> {
    fn llm_spans(&self) -> Vec<Value> {
        let slice: &[Value] = self.as_slice();
        LlmTraceInput::llm_spans(&slice)
    }
}
impl LlmTraceInput for &Vec<Value> {
    fn llm_spans(&self) -> Vec<Value> {
        let slice: &[Value] = self.as_slice();
        LlmTraceInput::llm_spans(&slice)
    }
}
impl LlmTraceInput for &str {
    fn llm_spans(&self) -> Vec<Value> {
        parse_trace_str(self)
    }
}
impl LlmTraceInput for String {
    fn llm_spans(&self) -> Vec<Value> {
        parse_trace_str(self)
    }
}

fn parse_trace_str(raw: &str) -> Vec<Value> {
    let mut out = Vec::new();
    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        let mut refs = Vec::new();
        collect_spans(&v, &mut refs);
        out.extend(refs.into_iter().cloned());
        return out;
    }
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(line) {
            let mut refs = Vec::new();
            collect_spans(&v, &mut refs);
            out.extend(refs.into_iter().cloned());
        }
    }
    out
}

fn collect_spans<'a>(value: &'a Value, out: &mut Vec<&'a Value>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_spans(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(rs) = map.get("resourceSpans").and_then(Value::as_array) {
                for r in rs {
                    collect_spans(r, out);
                }
                return;
            }
            if let Some(ss) = map.get("scopeSpans").and_then(Value::as_array) {
                for s in ss {
                    collect_spans(s, out);
                }
                return;
            }
            if let Some(sp) = map.get("spans").and_then(Value::as_array) {
                for s in sp {
                    collect_spans(s, out);
                }
                return;
            }
            if map.get("name").and_then(Value::as_str).is_some() {
                out.push(value);
            } else {
                for v in map.values() {
                    collect_spans(v, out);
                }
            }
        }
        _ => {}
    }
}

const LLM_INPUT_KEYS: &[&str] = &[
    "gen_ai.usage.input_tokens",
    "llm.usage.input_tokens",
    "gen_ai.usage.input",
    "llm.usage.input",
    "input_tokens",
    "prompt_tokens",
];
const LLM_OUTPUT_KEYS: &[&str] = &[
    "gen_ai.usage.output_tokens",
    "llm.usage.output_tokens",
    "gen_ai.usage.output",
    "llm.usage.output",
    "output_tokens",
    "completion_tokens",
];

fn span_attr_i64(span: &Value, keys: &[&str]) -> Option<i64> {
    let attrs = span.get("attributes").and_then(Value::as_array)?;
    for key in keys {
        if let Some(kv) = attrs
            .iter()
            .find(|kv| kv.get("key").and_then(Value::as_str) == Some(*key))
        {
            let v = kv.get("value")?;
            let n = v.get("intValue").or_else(|| v.get("doubleValue"));
            let parsed = match n {
                Some(Value::String(s)) => s.parse().ok(),
                Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
                _ => None,
            };
            if parsed.is_some() {
                return parsed;
            }
            if attrs
                .iter()
                .any(|kv| kv.get("key").and_then(Value::as_str) == Some(*key))
            {
                return Some(0);
            }
        }
    }
    None
}
