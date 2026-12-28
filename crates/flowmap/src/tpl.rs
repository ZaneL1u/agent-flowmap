//! 模板：`{{inputs.x}}`、`{{item.y}}`、`{{artifacts.名字}}`、`{{secret.Z}}`、`{{run.id}}`。取不到就报错，不会留下半截模板。

use crate::error::{Error, Result};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static VAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{\s*((?:inputs|item|artifacts|secret|run)(?:\.[\w\-]+)*)\s*\}\}").unwrap()
});

fn lookup<'a>(ctx: &'a Value, expr: &str) -> Result<&'a Value> {
    expr.split('.')
        .try_fold(ctx, |cur, p| match cur {
            Value::Array(a) => p.parse::<usize>().ok().and_then(|i| a.get(i)),
            v => v.get(p),
        })
        .ok_or_else(|| Error::Refused(format!("模板变量取不到值：{{{{{expr}}}}}")))
}

/// 文字里引用了哪些产物。
pub fn artifacts(s: &str) -> Vec<String> {
    VAR.captures_iter(s)
        .filter_map(|c| {
            Some(
                c[1].strip_prefix("artifacts.")?
                    .split('.')
                    .next()?
                    .to_string(),
            )
        })
        .collect()
}

pub fn text(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

pub fn render(s: &str, ctx: &Value) -> Result<String> {
    let (mut out, mut at) = (String::new(), 0);
    for c in VAR.captures_iter(s) {
        let m = c.get(0).unwrap();
        out.push_str(&s[at..m.start()]);
        out.push_str(&text(lookup(ctx, &c[1])?));
        at = m.end();
    }
    out.push_str(&s[at..]);
    Ok(out)
}

/// 给人看的文字：能换的换掉，取不到的原样留着；密钥不往外写。
pub fn known(s: &str, ctx: &Value) -> String {
    VAR.replace_all(s, |c: &regex::Captures| match lookup(ctx, &c[1]) {
        Ok(v) if !c[1].starts_with("secret") => text(v),
        _ => c[0].to_string(),
    })
    .into_owned()
}

/// 整棵 JSON 都替换；整个值就是一个变量时保留原类型。
pub fn deep(v: &Value, ctx: &Value) -> Result<Value> {
    Ok(match v {
        Value::String(s) => match VAR.captures(s) {
            Some(c) if c[0].len() == s.len() && !c[1].starts_with("secret") => {
                lookup(ctx, &c[1])?.clone()
            }
            _ => Value::String(render(s, ctx)?),
        },
        Value::Array(a) => Value::Array(a.iter().map(|x| deep(x, ctx)).collect::<Result<_>>()?),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| Ok((k.clone(), deep(x, ctx)?)))
                .collect::<Result<_>>()?,
        ),
        _ => v.clone(),
    })
}
