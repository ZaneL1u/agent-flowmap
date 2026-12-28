//! JSON Schema 的一个小子集。不认识的关键字在检查流程时就报错，不会被悄悄忽略。

use regex::Regex;
use serde_json::Value;

const KEYWORDS: &[&str] = &[
    "type",
    "required",
    "properties",
    "items",
    "enum",
    "const",
    "minItems",
    "maxItems",
    "minLength",
    "maxLength",
    "pattern",
    "minimum",
    "maximum",
    "additionalProperties",
    "description",
    "title",
    "default",
    "examples",
];
const TYPES: &[&str] = &[
    "object", "array", "string", "boolean", "integer", "number", "null",
];

fn names(schema: &Value) -> Vec<&str> {
    match schema.get("type") {
        Some(Value::String(s)) => vec![s],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    }
}

/// schema 自身的问题。
pub fn check(schema: &Value, at: &str) -> Vec<String> {
    let Some(o) = schema.as_object() else {
        return vec![format!("{at} 必须是对象")];
    };
    let mut out: Vec<String> = o
        .keys()
        .filter(|k| !KEYWORDS.contains(&k.as_str()))
        .map(|k| format!("{at} 用了不支持的关键字 {k}"))
        .collect();
    out.extend(
        names(schema)
            .iter()
            .filter(|t| !TYPES.contains(t))
            .map(|t| format!("{at}.type 不认识 {t}")),
    );
    if let Some(Err(e)) = o.get("pattern").and_then(Value::as_str).map(Regex::new) {
        out.push(format!("{at}.pattern 不是合法的正则：{e}"));
    }
    for (k, v) in o
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        out.extend(check(v, &format!("{at}.properties.{k}")));
    }
    if let Some(v) = o.get("items") {
        out.extend(check(v, &format!("{at}.items")));
    }
    if let Some(v @ Value::Object(_)) = o.get("additionalProperties") {
        out.extend(check(v, &format!("{at}.additionalProperties")));
    }
    out
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn is(v: &Value, t: &str) -> bool {
    match t {
        "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
        _ => kind(v) == t,
    }
}

/// 数字按值比（1 和 1.0 相等），其余按 JSON 相等。
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// `value` 不符合 `schema` 的地方，写成人和模型都能直接照着改的句子。
pub fn errors(value: &Value, schema: &Value, at: &str) -> Vec<String> {
    let here = if at.is_empty() { "(根)" } else { at };
    let ts = names(schema);
    if !ts.is_empty() && !ts.iter().any(|t| is(value, t)) {
        return vec![format!(
            "{here} 应为 {}，实际是 {}",
            ts.join("/"),
            kind(value)
        )];
    }
    let mut out = vec![];
    let num = |k: &str| schema.get(k).and_then(Value::as_f64);
    if let Some(Value::Array(a)) = schema.get("enum") {
        if !a.iter().any(|x| same(x, value)) {
            out.push(format!(
                "{here} 只能是 {}，实际是 {value}",
                Value::Array(a.clone())
            ));
        }
    }
    if let Some(c) = schema.get("const") {
        if !same(c, value) {
            out.push(format!("{here} 必须是 {c}"));
        }
    }
    match value {
        Value::String(s) => {
            #[expect(clippy::cast_precision_loss, reason = "字数和项数远小于 2^52")]
            let n = s.chars().count() as f64;
            if let Some(m) = num("minLength").filter(|m| n < *m) {
                out.push(format!("{here} 至少 {m} 个字"));
            }
            if let Some(m) = num("maxLength").filter(|m| n > *m) {
                out.push(format!("{here} 最多 {m} 个字"));
            }
            if let Some(p) = schema.get("pattern").and_then(Value::as_str) {
                if !Regex::new(p).is_ok_and(|r| r.is_match(s)) {
                    out.push(format!("{here} 不匹配 {p}"));
                }
            }
        }
        Value::Number(n) => {
            let n = n.as_f64().unwrap_or(0.0);
            if let Some(m) = num("minimum").filter(|m| n < *m) {
                out.push(format!("{here} 不能小于 {m}"));
            }
            if let Some(m) = num("maximum").filter(|m| n > *m) {
                out.push(format!("{here} 不能大于 {m}"));
            }
        }
        Value::Array(a) => {
            #[expect(clippy::cast_precision_loss, reason = "字数和项数远小于 2^52")]
            let n = a.len() as f64;
            if let Some(m) = num("minItems").filter(|m| n < *m) {
                out.push(format!("{here} 至少 {m} 项，实际 {n} 项"));
            }
            if let Some(m) = num("maxItems").filter(|m| n > *m) {
                out.push(format!("{here} 最多 {m} 项"));
            }
            if let Some(s) = schema.get("items") {
                for (i, v) in a.iter().enumerate() {
                    out.extend(errors(v, s, &format!("{at}/{i}")));
                }
            }
        }
        Value::Object(o) => {
            for k in schema
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if !o.contains_key(k) {
                    out.push(format!("{here} 缺少字段 {k}"));
                }
            }
            let props = schema.get("properties");
            for (k, v) in o {
                let sub = format!("{at}/{k}");
                if let Some(p) = props.and_then(|p| p.get(k)) {
                    out.extend(errors(v, p, &sub));
                } else {
                    match schema.get("additionalProperties") {
                        Some(Value::Bool(false)) => {
                            out.push(format!("{here} 多了未声明的字段 {k}"));
                        }
                        Some(s @ Value::Object(_)) => out.extend(errors(v, s, &sub)),
                        _ => {}
                    }
                }
            }
        }
        _ => {}
    }
    out
}
