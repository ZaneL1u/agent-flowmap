//! 把流程图或一次运行画出来：单文件网页（离线可开）、mermaid、终端、验收单。

use crate::brief::who;
use crate::engine::{ctx_of, graph_name, leftover};
use crate::error::Result;
use crate::progress::{at, lasted, sign};
use crate::spec::{Edge, Graph, Node};
use crate::store::{Run, State, Status};
use crate::tpl::known;
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

/// 由 `packages/viewer` 构建。
const PAGE: &str = include_str!("viewer.html");

fn label(e: &Edge) -> String {
    match (&e.label, &e.when) {
        (Some(l), _) => l.clone(),
        (_, Some(w)) => match &w.route {
            Some(r) => r.join("/"),
            None => format!(
                "{}{} = {}",
                w.artifact.as_deref().unwrap_or(""),
                w.pointer.as_deref().unwrap_or(""),
                w.equals
            ),
        },
        _ if e.default => "其余情况".into(),
        _ => String::new(),
    }
}

fn conf(n: &Node) -> Value {
    let Ok(Value::Object(mut o)) = serde_json::to_value(n) else {
        return Value::Null;
    };
    for k in ["id", "type", "name", "level", "rejectTo", "with"] {
        o.remove(k);
    }
    o.retain(|_, v| {
        !(v.is_null() || *v == json!(false) || *v == json!(0) || *v == json!([]) || *v == json!({}))
    });
    Value::Object(o)
}

pub fn from_map(g: &Graph) -> Value {
    let nodes: Vec<Value> = g
        .nodes
        .iter()
        .map(|(k, n)| {
            json!({"key": k, "type": n.kind, "name": n.name, "level": n.level, "rejectTo": n.reject_to, "cap": g.cap(k), "auto": n.auto, "conf": conf(n)})
        })
        .collect();
    let edges: Vec<Value> = g
        .edges
        .iter()
        .map(|e| json!({"id": e.id, "from": e.from, "to": e.to, "label": label(e)}))
        .collect();
    json!({"id": g.top.id, "name": graph_name(g), "desc": g.top.description, "stages": g.stages, "nodes": nodes, "edges": edges})
}

pub fn from_run(run: &Run) -> Result<Value> {
    let mut d = from_map(run.g());
    let st = run.state()?;
    let mut nodes = json!(st.nodes);
    for (k, _) in st.nodes.iter().filter(|(_, n)| n.held.is_some()) {
        nodes[k]["status"] = json!(Status::Failed);
    }
    let mut ev = run.events();
    ev.retain(|e| e["event"] != "task.issued");
    d["id"] = json!(run.id());
    d["run"] = json!({
        "status": st.status, "nodes": nodes, "edges": st.edges, "waits": st.waits, "artifacts": st.artifacts, "accept": st.accept,
        "workspace": run.work(), "events": ev[ev.len().saturating_sub(400)..],
    });
    Ok(d)
}

pub fn mermaid(g: &Graph) -> String {
    let id = |k: &str| {
        format!(
            "n_{}",
            k.chars()
                .map(|c| if c.is_alphanumeric() { c } else { '_' })
                .collect::<String>()
        )
    };
    let q = |s: &str| s.replace('"', "'");
    let mut l = vec!["flowchart TD".to_string()];
    for (k, n) in &g.nodes {
        let t = q(&n.name);
        let shape = match n.kind.as_str() {
            "script" | "check" => format!("[\"{t}\"]"),
            "http" => format!("[/\"{t}\"/]"),
            "agent" => format!("(\"{t}\")"),
            "human" => format!("{{{{\"{t}\"}}}}"),
            _ => format!("((\"{t}\"))"),
        };
        l.push(format!("  {}{shape}", id(k)));
    }
    for e in &g.edges {
        let t = label(e);
        let t = if t.is_empty() {
            t
        } else {
            format!("|\"{}\"|", q(&t))
        };
        l.push(format!("  {} -->{t} {}", id(&e.from), id(&e.to)));
    }
    for (k, n) in &g.nodes {
        l.extend(
            n.reject_to
                .iter()
                .map(|t| format!("  {} -. 打回 ≤{} .-> {}", id(k), g.cap(t), id(t))),
        );
    }
    l.join("\n") + "\n"
}

pub fn html(d: &Value, live: bool) -> String {
    let data = d
        .to_string()
        .replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028");
    PAGE.replace("/*LIVE*/false", if live { "true" } else { "false" })
        .replace("/*DATA*/null", &data)
}

pub fn one_line(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n {
        s.chars().take(n).collect::<String>() + "…"
    } else {
        s
    }
}

pub fn terminal(run: &Run) -> Result<String> {
    let (st, g) = (run.state()?, run.g());
    let mut l = vec![
        format!("{} · {} · {}", graph_name(g), run.id(), st.status.word()),
        format!("工作目录 {}", run.work().display()),
    ];
    for (k, n) in g.nodes.iter().filter(|(_, n)| n.kind != "leave") {
        let s = &st.nodes[k];
        // 环节以出口为准：里面都走完、验收过了才算完成
        let end = st.nodes.get(&format!("{k}/$end")).map(|e| e.status);
        let status = match end {
            Some(Status::Pending) if s.status == Status::Ok => Status::Running,
            Some(e) if s.status == Status::Ok => e,
            _ => s.status,
        };
        let mark = sign(&st, k, status);
        let mut x = format!(
            "{}{mark} {} [{}]",
            "  ".repeat(k.matches('/').count()),
            n.name,
            if n.kind == "enter" { "环节" } else { &n.kind }
        );
        if s.reworks > 0 {
            x += &format!(" 返工{}", s.reworks);
        }
        if let Some(i) = &s.items {
            x += &format!(
                " {}/{}项",
                i.values().filter(|x| x.status == Status::Ok).count(),
                i.len()
            );
        }
        if let Some(p) = st.accept.get(k) {
            x += &format!(" 验收{}/{}", p.values().filter(|p| p.ok).count(), p.len());
        }
        if let Some(t) = s
            .error
            .as_ref()
            .or(s.summary.as_ref())
            .filter(|t| !t.is_empty())
        {
            x += &format!("  {}", one_line(t, 90));
        }
        l.push(x);
    }
    l.extend(st.waits.iter().map(|(c, w)| {
        format!(
            "等人 [{c}] {}：{}",
            g.nodes[&w.node].name,
            one_line(&w.reason, 160)
        )
    }));
    Ok(l.join("\n"))
}

/// 几段时间合起来有多长，重叠的只算一次。
fn total(mut v: Vec<(i64, i64)>) -> i64 {
    v.sort_unstable();
    let (mut sum, mut end) = (0, i64::MIN);
    for (a, b) in v {
        sum += (b - a.max(end)).max(0);
        end = end.max(b);
    }
    sum
}

/// 时间花在哪了：等用户、Agent、脚本各多久，哪几步最慢。
fn times(run: &Run, st: &State) -> Vec<String> {
    let ev = run.events();
    let when = |e: &Value| e["at"].as_str().and_then(at);
    let (Some(from), Some(to)) = (at(&run.meta.created), ev.last().and_then(when)) else {
        return vec![];
    };
    let mut wait: Vec<(i64, i64)> = vec![];
    let mut open: Vec<(&Value, &Value, i64)> = vec![];
    for e in &ev {
        let Some(t) = when(e) else { continue };
        if e["event"] == "human.waiting" {
            open.push((&e["node"], &e["item"], t));
        } else if e["event"] == "human.decided" {
            let at = open
                .iter()
                .position(|(n, i, _)| (*n, *i) == (&e["node"], &e["item"]));
            wait.extend(at.map(|i| (open.remove(i).2, t)));
        }
    }
    let (mut agent, mut other) = (vec![], vec![]);
    let mut each: IndexMap<&str, i64> = IndexMap::new();
    for t in st.tasks.values() {
        let Some(end) = t.ended else { continue };
        #[expect(clippy::cast_possible_truncation, reason = "秒数远小于 i64 上限")]
        let s = (t.issued.round() as i64, end.round() as i64);
        *each.entry(&t.node).or_default() += s.1 - s.0;
        if t.kind == "agent" {
            agent.push(s);
        } else {
            other.push(s);
        }
    }
    let part = |name: &str, v| match total(v) {
        0 => None,
        s => Some(format!("{name} {}", lasted(s))),
    };
    let mut all = vec![format!("从开始到最后一步 {}", lasted(to - from))];
    all.extend(part("等用户", wait));
    all.extend(part("Agent 做事", agent));
    all.extend(part("脚本和请求", other));
    let mut l = vec![
        String::new(),
        "## 时间".into(),
        String::new(),
        format!("{}。同时进行的会重叠。", all.join("，")),
    ];
    let mut slow: Vec<_> = each.into_iter().filter(|(_, s)| *s >= 10).collect();
    slow.sort_by_key(|(_, s)| -s);
    if slow.len() > 1 {
        let v: Vec<String> = slow
            .iter()
            .take(5)
            .map(|(k, s)| format!("{} {}", run.g().nodes[*k].name, lasted(*s)))
            .collect();
        l.extend([String::new(), format!("最慢的几步：{}。", v.join("、"))]);
    }
    l
}

/// 验收单：每个环节、每一步的标准，谁验的，凭什么。
pub fn report(run: &Run) -> Result<String> {
    let (st, g) = (run.state()?, run.g());
    let mut l = vec![
        format!("# {} 验收单", graph_name(g)),
        String::new(),
        format!("运行 `{}`，状态 {}。", run.id(), st.status.word()),
    ];
    let cell = |s: &str| one_line(s, 300).replace('|', "\\|");
    for (level, s) in &g.stages {
        let mut rows = vec![];
        let mut ctx = json!({"inputs": run.meta.inputs});
        for (k, n) in g.nodes.iter().filter(|(_, n)| &n.level == level) {
            ctx = ctx_of(run, n, None).unwrap_or(ctx);
            for c in &n.accept {
                let keys: Vec<&String> = st
                    .accept
                    .keys()
                    .filter(|x| *x == k || x.starts_with(&format!("{k}[")))
                    .collect();
                let hits: Vec<_> = keys
                    .iter()
                    .filter_map(|x| Some((*x, st.accept[*x].get(&c.id)?)))
                    .collect();
                if hits.is_empty() {
                    let skip = st.nodes[k].status == Status::Skipped;
                    rows.push(format!(
                        "| {} | {} | {} | {} | |",
                        if skip { "–" } else { "·" },
                        cell(&n.name),
                        cell(&known(&c.text, &ctx)),
                        who(c.by)
                    ));
                }
                for (x, p) in hits {
                    let item = x.strip_prefix(k.as_str()).unwrap_or("");
                    let (m, e) = (if p.ok { "✓" } else { "✗" }, cell(&p.evidence));
                    rows.push(format!(
                        "| {m} | {}{} | {} | {} | {e} |",
                        cell(&n.name),
                        cell(item),
                        cell(&known(&c.text, &ctx)),
                        who(p.by)
                    ));
                }
            }
        }
        if rows.is_empty() {
            continue;
        }
        l.extend([
            String::new(),
            format!(
                "## {}",
                if level.is_empty() {
                    "整条流程"
                } else {
                    &s.name
                }
            ),
            String::new(),
        ]);
        l.extend(s.goal.iter().map(|x| format!("目标：{}\n", known(x, &ctx))));
        l.extend([
            "| | 步骤 | 标准 | 谁验的 | 证据 |".into(),
            "|---|---|---|---|---|".into(),
        ]);
        l.extend(rows);
    }
    let re: Vec<String> = st
        .nodes
        .iter()
        .filter(|(_, n)| n.reworks > 0)
        .map(|(k, n)| format!("{} {} 次", g.nodes[k].name, n.reworks))
        .collect();
    if !re.is_empty() {
        l.extend([String::new(), format!("返工：{}。", re.join("、"))]);
    }
    let left = leftover(g, &st, None);
    if !left.is_empty() {
        l.extend([String::new(), "## 还没解决的".into(), String::new()]);
        l.extend(
            left.iter()
                .map(|(n, t)| format!("- {n}：{}", one_line(t, 600))),
        );
    }
    l.extend(times(run, &st));
    let own = st
        .accept
        .values()
        .flat_map(|m| m.values())
        .filter(|p| p.by == crate::spec::By::Own)
        .count();
    if own > 0 {
        l.extend([
            String::new(),
            format!("其中 {own} 条是执行者自己给的证据，没有别人复核。"),
        ]);
    }
    Ok(l.join("\n") + "\n")
}

fn answer(run: &Run, mut s: TcpStream) -> Result<()> {
    let (mut first, mut host) = (String::new(), String::new());
    let mut r = BufReader::new(s.try_clone()?);
    r.read_line(&mut first)?;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("host") {
                host = v.trim().split(':').next().unwrap_or("").into();
            }
        }
    }
    let local = host == "127.0.0.1" || host == "localhost"; // 防止别的网站借 DNS 重绑定读本机运行记录
    let (code, kind, body) = match first.split(' ').nth(1) {
        _ if !local => ("403 Forbidden", "text/plain", String::new()),
        Some("/") => ("200 OK", "text/html", html(&from_run(run)?, true)),
        Some("/data.json") => ("200 OK", "application/json", from_run(run)?.to_string()),
        _ => ("404 Not Found", "text/plain", String::new()),
    };
    write!(
        s,
        "HTTP/1.1 {code}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    Ok(())
}

pub fn serve(run: &Run, port: u16) -> Result<()> {
    let l = TcpListener::bind(("127.0.0.1", port))?;
    println!(
        "http://127.0.0.1:{}/  （Ctrl+C 退出）",
        l.local_addr()?.port()
    );
    for s in l.incoming().flatten() {
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        if let Err(e) = answer(run, s) {
            eprintln!("{e}");
        }
    }
    Ok(())
}

pub fn slim(run: &Run) -> Result<Map<String, Value>> {
    let st = run.state()?;
    Ok(match crate::engine::result(run, &st) {
        Value::Object(o) => o,
        _ => Map::new(),
    })
}
