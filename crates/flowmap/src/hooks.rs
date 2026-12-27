//! 宿主 hook：让"按图走"不只靠模型自觉。
//!
//! - `stop`：手里还有没交卷的任务就想结束这一轮时，拦下来并告诉它下一条命令；
//! - `prompt`：用户在聊天里回复「批准 k7qm」，由宿主把原话交给引擎，不经过模型转述；
//! - `pretool`：不让 Agent 自己替用户做决定，也不让它改运行记录；
//! - `session`：压缩或恢复会话之后，提醒还有一条流程没走完。
//!
//! 它们防的是走偏和偷懒，不是安全边界：同一台机器、同一个用户下，铁了心绕过总有办法。

use crate::engine::{cmd, decide, graph_name, Decision, WORDS};
use crate::error::Result;
use crate::sched;
use crate::store::{all_runs, write, Run, Status, DIR};
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

const MORE: &[(&str, &str)] =
    &[("approve", "通过"), ("approve", "同意"), ("approve", "接受"), ("reject", "驳回"), ("answer", "回答"), ("stop", "停止")];
const MAX_BLOCKS: u64 = 3;

pub fn verb(w: &str) -> Option<&'static str> {
    let w = w.to_lowercase();
    WORDS.iter().chain(MORE).find(|(k, zh)| *k == w || *zh == w).map(|(k, _)| *k)
}

static SAY: LazyLock<Regex> = LazyLock::new(|| {
    let v: Vec<&str> = WORDS.iter().chain(MORE).flat_map(|(k, zh)| [*k, *zh]).collect();
    Regex::new(&format!(r"(?si)^\s*({})\s*[「\[]?([a-z2-9]{{4}})($|[^a-z0-9].*$)", v.join("|"))).unwrap()
});
static BANNED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\bflowmap['"]?\s+(decide|hook|_drive)\b"#).unwrap());

/// 这次会话名下还没结束的运行。
fn mine(d: &Value) -> Vec<Run> {
    let cwd = d["cwd"].as_str().unwrap_or(".");
    all_runs(Some(Path::new(cwd)))
        .iter()
        .filter_map(|p| Run::open(p).ok())
        .filter(|r| r.state().is_ok_and(|s| s.status == Status::Running))
        .filter(|r| r.meta.session.is_none() || r.meta.session.as_deref() == d["session_id"].as_str())
        .collect()
}

fn bound(d: &Value) -> impl Iterator<Item = Run> + '_ {
    // 没绑定到这个会话的运行，不拦别人的对话
    mine(d).into_iter().filter(|r| r.meta.session.is_some())
}

fn stop(d: &Value) -> Result<Value> {
    for r in bound(d) {
        let st = r.state()?;
        let todo = st.tasks.values().any(|t| t.open && t.kind == "agent");
        if r.meta.agent_cmd.is_some() || (!st.waits.is_empty() && !todo) {
            continue;
        }
        // 同一处进度最多拦几次：真做不下去时要放它停下来，不能死循环
        let mark = r.dir.join("stop-hook.json");
        let old: Value = std::fs::read_to_string(&mark).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let n = if old["seq"] == json!(st.seq) { old["n"].as_u64().unwrap_or(0) + 1 } else { 1 };
        write(&mark, &json!({"seq": st.seq, "n": n}).to_string())?;
        if n > MAX_BLOCKS {
            continue;
        }
        return Ok(json!({"decision": "block", "reason": format!(
            "流程「{}」还没走完，不能在这里结束。运行：{}（确实做不下去：把原因告诉用户，再运行 {}）",
            graph_name(r.g()), cmd(&["next", &r.path()]), cmd(&["stop", &r.path()])
        )}));
    }
    Ok(Value::Null)
}

fn say(event: &str, text: String) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}})
}

fn prompt(d: &Value) -> Result<Value> {
    let Some(c) = SAY.captures(d["prompt"].as_str().unwrap_or("")) else { return Ok(Value::Null) };
    let (Some(act), code) = (verb(&c[1]), c[2].to_lowercase()) else { return Ok(Value::Null) };
    let mut text = c[3].trim_start_matches(|x: char| x.is_whitespace() || "」]:：,，".contains(x)).trim_end();
    for r in mine(d) {
        let st = r.state()?;
        let Some(w) = st.waits.get(&code) else { continue };
        let mut route = None;
        let (first, rest) = text.split_once(' ').unwrap_or((text, ""));
        if act == "approve" && sched::labels(r.g(), &w.node).iter().any(|l| l == first) {
            route = Some(first.to_string());
            text = rest;
        }
        let msg = match decide(&r, &code, Decision { action: act, text, via: "chat", route, target: None }) {
            Ok(m) => format!("{m}。接着运行 {}", cmd(&["next", &r.path()])),
            Err(e) => format!("没记上：{e}。请把这句话告诉用户"),
        };
        return Ok(say("UserPromptSubmit", format!("[flowmap] {msg}")));
    }
    Ok(Value::Null)
}

fn pretool(d: &Value) -> Result<Value> {
    let (tool, inp) = (d["tool_name"].as_str().unwrap_or(""), &d["tool_input"]);
    let file = inp["file_path"].as_str().unwrap_or("");
    let record = file
        .split_once(&format!("/{DIR}/runs/"))
        .and_then(|(_, r)| r.split_once('/'))
        .is_some_and(|(_, r)| !r.starts_with("work/"));
    let why = if tool == "Bash" && BANNED.is_match(inp["command"].as_str().unwrap_or("")) {
        "这个决定只能由用户做。把要决定的内容告诉用户，让用户在聊天里回复，然后结束这一轮"
    } else if matches!(tool, "Edit" | "Write" | "NotebookEdit") && record {
        "运行记录由引擎维护，不能手改。产物写到任务书里说的工作目录"
    } else {
        return Ok(Value::Null);
    };
    Ok(
        json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": why}}),
    )
}

fn session(d: &Value) -> Result<Value> {
    let l: Vec<String> = bound(d)
        .map(|r| format!("流程「{}」还在进行，进度在磁盘上，不用回忆。运行：{}", graph_name(r.g()), cmd(&["next", &r.path()])))
        .collect();
    Ok(if l.is_empty() { Value::Null } else { say("SessionStart", l.join("\n")) })
}

/// hook 自己出错时必须放行，不能因为它把用户的会话卡住。
pub fn main(kind: &str) {
    let r = std::io::read_to_string(std::io::stdin()).map_err(Into::into).and_then(|s| {
        let d: Value = serde_json::from_str(&s)?;
        match kind {
            "stop" => stop(&d),
            "prompt" => prompt(&d),
            "pretool" => pretool(&d),
            "session" => session(&d),
            _ => Ok(Value::Null),
        }
    });
    match r {
        Ok(Value::Null) => {}
        Ok(v) => println!("{v}"),
        Err(e) => eprintln!("flowmap hook {kind}: {e}"),
    }
}

pub fn settings() -> Value {
    let one = |kind: &str| json!({"hooks": [{"type": "command", "command": cmd(&["hook", kind]), "timeout": 20}]});
    let on = |kind: &str, m: &str| {
        let mut v = one(kind);
        v["matcher"] = json!(m);
        json!([v])
    };
    json!({"hooks": {
        "Stop": [one("stop")],
        "UserPromptSubmit": [one("prompt")],
        "PreToolUse": on("pretool", "Bash|Edit|Write|NotebookEdit"),
        "SessionStart": on("session", "compact|resume"),
    }})
}
