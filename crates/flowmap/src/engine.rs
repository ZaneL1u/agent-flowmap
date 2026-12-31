//! 引擎：建任务、收卷核对、把结果落到状态上、停下等人。
//!
//! 分工只有一条：**下一步走哪由引擎算，Agent 只做手里这一个节点。**

use crate::brief;
use crate::driver;
use crate::error::{Error, Result, refuse};
use crate::host;
use crate::sched::{self, ASIDE};
use crate::schema;
use crate::spec::{By, Criterion, Graph, Node, load};
use crate::store::{
    Feedback, Held, Issue, Meta, Proof, Run, Settled, Slot, State, Status, Task, Wait, all_runs,
    dump, epoch, home, now, slug, task_slug, write,
};
use crate::tpl::{artifacts, deep, render, text};
use crate::turn;
use crate::work::{self, tail};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_SUBMITS: u32 = 6;
pub const BLANK: &str = "<写证据：看了什么、跑了什么、结果是什么>";

/// 打印给 Agent 看的命令名。PATH 里找得到自己就只写名字：短，不容易抄错，也对得上宿主的放行规则。
pub fn bin() -> String {
    let set = std::env::var("FLOWMAP_BIN").ok().filter(|s| !s.is_empty());
    set.unwrap_or_else(|| match std::env::current_exe() {
        Ok(p) if !on_path(&p) => p.display().to_string(),
        _ => "flowmap".into(),
    })
}

/// 直接敲 `flowmap`，跑起来的是不是这一个。
pub fn on_path(me: &Path) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    let first = std::env::split_paths(&path)
        .map(|d| d.join("flowmap"))
        .find(|f| f.is_file());
    first
        .and_then(|f| f.canonicalize().ok())
        .is_some_and(|f| me.canonicalize().is_ok_and(|m| m == f))
}

pub fn quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c))
    {
        s.into()
    } else {
        format!("'{}'", s.replace('\'', "'\"'\"'"))
    }
}

pub fn cmd(args: &[&str]) -> String {
    std::iter::once(bin().as_str())
        .chain(args.iter().copied())
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// 开始
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct Start<'a> {
    pub inputs: Map<String, Value>,
    pub workspace: Option<&'a str>,
    pub name: Option<&'a str>,
    pub agent_cmd: Option<String>,
    /// 就算有一模一样的在跑，也另开一次
    pub anew: bool,
}

/// 同一张图、同样的输入、同一个工作目录，而且还没结束的运行。
/// Agent 忘了自己开始过、又运行一遍 `start` 时，接着原来那次，不会两条流程同时改一份代码。
fn twin(g: &Graph, inputs: &Value, work: Option<&Path>, agent: Option<&str>) -> Option<Run> {
    let sha = g.sha();
    all_runs(None)
        .iter()
        .rev()
        .filter_map(|d| Run::open(d).ok())
        .find(|r| {
            r.meta.sha == sha
                && r.meta.inputs == *inputs
                && r.meta.agent_cmd.as_deref() == agent
                && work.map_or(r.work().starts_with(&r.dir), |w| w == r.work())
                && r.state().is_ok_and(|s| s.status == Status::Running)
        })
}

/// 返回 (运行, 是不是接着原来那次)。
pub fn start(path: &Path, a: Start) -> Result<(Run, bool)> {
    let g = load(path)?;
    let mut inputs = a.inputs;
    let mut bad = vec![];
    if let Some(want) = &g.top.inputs {
        for (k, p) in want
            .get("properties")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            if let Some(d) = p.get("default") {
                inputs.entry(k.clone()).or_insert_with(|| d.clone());
            }
        }
        bad.extend(
            schema::errors(&Value::Object(inputs.clone()), want, "")
                .into_iter()
                .map(|x| format!("输入不合格：{x}")),
        );
    }
    bad.extend(
        g.unbound()
            .iter()
            .map(|(k, v)| format!("{k} 依赖还没接上的能力 {v}")),
    );
    bad.extend(
        g.secrets()
            .iter()
            .filter(|s| secret(s).is_none())
            .map(|s| format!("缺少环境变量 {s}")),
    );
    if !bad.is_empty() {
        return Err(Error::Map(bad));
    }
    let work = match a.workspace {
        Some(w) => {
            fs::create_dir_all(w)?;
            Some(Path::new(w).canonicalize()?)
        }
        None => None,
    };
    let inputs = Value::Object(inputs);
    if a.name.is_none() && !a.anew {
        if let Some(r) = twin(&g, &inputs, work.as_deref(), a.agent_cmd.as_deref()) {
            return Ok((r, true));
        }
    }
    let base = home(None);
    if !base.join(".gitignore").exists() {
        write(&base.join(".gitignore"), "*\n")?;
    }
    let runs = base.canonicalize()?.join("runs");
    let id = match a.name {
        Some(n) if slug(n) != n || n.is_empty() => {
            return refuse(format!(
                "运行名不合法：{n}。只能用文字、数字和 . _ -，比如 --name {}",
                if slug(n).is_empty() {
                    "try-1".into()
                } else {
                    slug(n)
                }
            ));
        }
        Some(n) if runs.join(n).exists() => {
            return refuse(format!(
                "运行 {n} 已存在，换个名字，或用 {} 继续",
                cmd(&["next", n])
            ));
        }
        Some(n) => n.to_string(),
        None => {
            let b = format!(
                "{}-{}",
                slug(&g.top.id),
                jiff::ZonedDateTime::now().strftime("%m%d-%H%M%S")
            );
            let mut id = b.clone();
            let mut i = 2;
            while runs.join(&id).exists() {
                id = format!("{b}-{i}");
                i += 1;
            }
            id
        }
    };
    let d = runs.join(&id);
    let meta = Meta {
        sha: g.sha(),
        map: path.canonicalize()?.display().to_string(),
        workspace: work.unwrap_or_else(|| d.join("work")),
        inputs,
        created: now(),
        agent_cmd: a.agent_cmd,
        session: host::session(),
        graph: g,
    };
    let run = Run::create(&d, &meta, &sched::init(&meta.graph))?;
    fs::create_dir_all(run.work())?;
    if let Some(t) = host::thread() {
        run.lead(&t)?;
    }
    run.tx(|st| {
        st.event(
            "run.started",
            json!({"map": meta.graph.top.id, "sha": meta.sha[..12]}),
        );
        Ok(())
    })?;
    driver::spawn(&run)?;
    Ok((run, false))
}

pub fn secret(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn ctx_of(run: &Run, node: &Node, item: Option<Value>) -> Result<Value> {
    let mut inputs = run.meta.inputs.clone();
    for w in &node.with {
        if let (Value::Object(new), Value::Object(o)) =
            (deep(w, &json!({"inputs": inputs}))?, &mut inputs)
        {
            o.extend(new);
        }
    }
    let mut c = json!({"inputs": inputs, "run": {"id": run.id(), "dir": run.path(), "workspace": run.work()}});
    if let Some(i) = item {
        c["item"] = i;
    }
    let used = artifacts(&serde_json::to_string(node)?);
    if !used.is_empty() {
        let st = run.state()?;
        let read = |n: String| {
            let t = work::read_artifact(run, &st, &n)?;
            Some((
                n,
                serde_json::from_str(&t)
                    .ok()
                    .filter(|v: &Value| v.is_object() || v.is_array())
                    .unwrap_or(Value::String(t)),
            ))
        };
        c["artifacts"] = Value::Object(used.into_iter().filter_map(read).collect());
    }
    Ok(c)
}

fn items_file(run: &Run, key: &str) -> PathBuf {
    run.dir.join("items").join(format!("{}.json", slug(key)))
}

/// 逐项展开时这一项的内容；总是带 `key`。
pub fn item_value(run: &Run, key: &str, item: Option<&str>) -> Result<Option<Value>> {
    let Some(i) = item else { return Ok(None) };
    let all: Value = serde_json::from_str(&fs::read_to_string(items_file(run, key))?)?;
    Ok(Some(match all.get(i).cloned().unwrap_or(Value::Null) {
        Value::Object(mut o) => {
            o.entry("key").or_insert_with(|| json!(i));
            Value::Object(o)
        }
        v => json!({"key": i, "value": v}),
    }))
}

/// 这一项已经不在单子上了（`item_value` 只剩下 `key` 和空的 `value`）。
fn gone(v: &Value) -> bool {
    v.get("value").is_some_and(Value::is_null)
}

/// 这个节点能改哪些路径；`None` 表示没限制。
pub fn allowed(node: &Node, ctx: &Value) -> Result<Option<Vec<String>>> {
    if !node.read_only && node.writes.is_none() {
        return Ok(None);
    }
    let w = node
        .writes
        .iter()
        .flatten()
        .chain(node.outputs.iter().map(|o| &o.path));
    // 产物路径多半也写在 writes 里，同一条只留一遍
    w.map(|x| render(x, ctx))
        .collect::<Result<indexmap::IndexSet<_>>>()
        .map(|v| Some(v.into_iter().collect()))
}

// ---------------------------------------------------------------------------
// 派任务
// ---------------------------------------------------------------------------

fn items_of(run: &Run, st: &State, node: &Node, at: &str) -> Result<IndexMap<String, Value>> {
    let (name, ptr) = at.split_once('#').unwrap_or((at, ""));
    let doc = if name == "inputs" {
        ctx_of(run, node, None)?["inputs"].clone()
    } else {
        serde_json::from_str(&work::read_artifact(run, st, name).unwrap_or_default())?
    };
    let Some(Value::Array(list)) = sched::pointer(&doc, ptr) else {
        return refuse(format!("forEach 的位置 {at} 不是列表"));
    };
    let mut out = IndexMap::new();
    for (i, x) in list.iter().enumerate() {
        let k = if x.is_object() {
            ["key", "id", "name"].iter().find_map(|f| x.get(f))
        } else {
            Some(x)
        };
        let k = match k {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => i.to_string(),
        };
        if out.insert(k.clone(), x.clone()).is_some() {
            return refuse(format!("forEach 列表里有重复的键：{k}"));
        }
    }
    Ok(out)
}

fn new_task(st: &mut State, key: &str, kind: &str, item: Option<&str>) -> String {
    let base = item.map_or(key.to_string(), |i| format!("{key}[{i}]"));
    let n = st.count.entry(base.clone()).or_default();
    *n += 1;
    let tid = format!("{base}#{n}");
    let t = Task {
        node: key.into(),
        item: item.map(String::from),
        kind: kind.into(),
        open: true,
        issued: epoch(),
        ..Task::default()
    };
    st.tasks.insert(tid.clone(), t);
    st.event("task.issued", json!({"task": tid, "type": kind}));
    tid
}

/// 打回和补做都是接着上一轮改，上一轮做好、这次用不着动的文件仍然算数。
fn fresh(st: &State, t: &Task) -> work::Fresh {
    let ns = &st.nodes[&t.node];
    let slot = t.item.as_ref().and_then(|i| ns.items.as_ref()?.get(i));
    let back = slot
        .and_then(|s| s.feedback.as_ref())
        .or(ns.feedback.as_ref());
    let same = |x: &&Task| x.node == t.node && x.item == t.item;
    work::Fresh {
        first: if back.is_some() {
            let all = st.tasks.values().filter(same);
            all.map(|x| x.issued).fold(t.issued, f64::min)
        } else {
            t.issued
        },
        now: t.issued,
        // 补做的反馈不是哪个节点打回来的
        touch: back.is_none_or(|f| !f.from.is_empty()),
    }
}

/// 往上找离得最近的产物。人工步骤没写给用户看什么时用它：光问“可以吗”，用户不知道要看哪个文件。
fn made_before(g: &Graph, st: &State, key: &str) -> Vec<String> {
    let mut level: Vec<&String> = g.into(key).map(|e| &e.from).collect();
    let mut seen: HashSet<&String> = level.iter().copied().collect();
    while !level.is_empty() {
        let found: Vec<String> = st
            .artifacts
            .iter()
            .filter(|(_, a)| level.contains(&&a.node))
            .map(|(n, _)| n.clone())
            .take(5)
            .collect();
        if !found.is_empty() {
            return found;
        }
        let up = level.iter().flat_map(|k| g.into(k)).map(|e| &e.from);
        level = up.filter(|k| seen.insert(k)).collect();
    }
    vec![]
}

/// 节点就绪 → 建任务。返回新任务。
pub fn begin(run: &Run, st: &mut State, key: &str) -> Result<Vec<String>> {
    let (g, node) = (run.g(), &run.g().nodes[key]);
    if matches!(node.kind.as_str(), "enter" | "leave") {
        let d = sched::route(g, key, &[], &|n| work::read_artifact(run, st, n))?;
        sched::succeed(g, st, key, d);
        return Ok(vec![]);
    }
    let ns = &mut st.nodes[key];
    (ns.status, ns.started, ns.ended, ns.error) = (Status::Running, Some(now()), None, None);
    if node.kind == "human" {
        let ask = render(
            node.ask.as_deref().unwrap_or(&node.name),
            &ctx_of(run, node, None)?,
        )?;
        if node.notify {
            st.event("human.notified", json!({"node": key, "text": ask}));
            st.notices.push(ask.clone());
            finish_ok(run, st, key, vec![], ask);
        } else {
            let ask = format!("{ask}{}", brief::for_human(run, st, node));
            hold(
                run,
                st,
                key,
                None,
                "approval",
                ask,
                Wait {
                    show: if node.show.is_empty() {
                        made_before(g, st, key)
                    } else {
                        node.show.clone()
                    },
                    ..Wait::default()
                },
            );
        }
        return Ok(vec![]);
    }
    let Some(f) = &node.for_each else {
        return Ok(vec![new_task(st, key, &node.kind, None)]);
    };
    let items = items_of(run, st, node, &f.items)?;
    write(&items_file(run, key), &dump(&items))?;
    let ns = &mut st.nodes[key];
    let (keep, mut old) = (
        std::mem::take(&mut ns.keep),
        ns.items.take().unwrap_or_default(),
    );
    let slot = |k: &String| {
        let x = old.swap_remove(k).unwrap_or_default();
        if keep.contains(k) {
            x
        } else {
            // 用户答复过的不能丢，否则返工时会把同一个问题再问一遍
            Slot {
                answer: x.answer,
                ..Slot::default()
            }
        }
    };
    let mut slot = slot;
    let mut slots: IndexMap<String, Slot> = items.keys().map(|k| (k.clone(), slot(k))).collect();
    // 自己提过问、单子上已经没有的项，不用再问
    st.waits.retain(|_, w| {
        w.kind != ASIDE || w.node != key || w.item.as_ref().is_some_and(|i| items.contains_key(i))
    });
    st.settled
        .retain(|s| s.node != key || items.contains_key(&s.item));
    let up = g.ancestors(key);
    let (own, above): (Vec<_>, Vec<_>) = sched::aside(st)
        .into_iter()
        .filter(|(n, _)| *n == key || up.contains(*n))
        .partition(|(n, _)| *n == key);
    // 前面放着的项在这张单子上对不上号，就分不清哪几项能先做，整步都等
    let all = above.iter().any(|(_, i)| !items.contains_key(*i));
    for (k, x) in &mut slots {
        let mine = own.iter().any(|(_, i)| i == k);
        let parked = !mine && (all || above.iter().any(|(_, i)| i == k));
        if x.status == Status::Pending && (mine || parked) {
            (x.status, x.parked) = (Status::Waiting, parked);
        }
    }
    let none = !slots.values().any(|x| x.status == Status::Pending);
    st.nodes[key].items = Some(slots);
    if none {
        settle_items(run, st, key);
    }
    Ok(vec![])
}

/// 给逐项展开的节点补任务，同时在做的不超过 `parallel` 个。
pub fn top_up(run: &Run, st: &mut State) -> Vec<String> {
    let mut todo = vec![];
    for (key, ns) in &mut st.nodes {
        let (Status::Running, Some(items), Some(f)) =
            (ns.status, &mut ns.items, &run.g().nodes[key].for_each)
        else {
            continue;
        };
        let busy = items
            .values()
            .filter(|x| x.status == Status::Running)
            .count();
        for (k, x) in items
            .iter_mut()
            .filter(|(_, x)| x.status == Status::Pending)
            .take(f.parallel.max(1).saturating_sub(busy))
        {
            x.status = Status::Running;
            todo.push((key.clone(), k.clone()));
        }
    }
    todo.into_iter()
        .map(|(key, k)| new_task(st, &key, &run.g().nodes[&key].kind, Some(&k)))
        .collect()
}

// ---------------------------------------------------------------------------
// 结果落到状态上
// ---------------------------------------------------------------------------

fn code() -> String {
    const ABC: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut b = [0u8; 4];
    if fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .is_err()
    {
        // 没有 /dev/urandom 时用时间的低位代替
        let [b0, b1, b2, b3, ..] = epoch().to_bits().to_le_bytes();
        b = [b0, b1, b2, b3];
    }
    b.iter()
        .map(|x| ABC[*x as usize % ABC.len()] as char)
        .collect()
}

/// 停下来等人。每次停都有一个新的短码，人的答复必须带上它，所以不会批错对象。
pub fn hold(
    run: &Run,
    st: &mut State,
    key: &str,
    item: Option<&str>,
    kind: &str,
    reason: String,
    extra: Wait,
) {
    let acts: &[&str] = match kind {
        "approval" => &["approve", "reject", "stop"],
        "rework_limit" => &["continue", "approve", "stop"],
        "question" => &["answer", "stop"],
        "script_question" => &["answer", "approve", "reject", "stop"],
        ASIDE => &["answer", "approve", "stop"],
        _ => &["approve", "retry", "reject", "stop"],
    };
    let can = !run.g().nodes[key].reject_to.is_empty();
    let actions = acts
        .iter()
        .filter(|a| **a != "reject" || can)
        .map(std::string::ToString::to_string)
        .collect();
    let c = loop {
        let c = code();
        if !st.waits.contains_key(&c) {
            break c;
        }
    };
    st.event(
        "human.waiting",
        json!({"node": key, "item": item, "kind": kind, "code": c, "reason": reason}),
    );
    st.waits.insert(
        c,
        Wait {
            node: key.into(),
            item: item.map(String::from),
            kind: kind.into(),
            reason,
            actions,
            since: now(),
            ..extra
        },
    );
    if kind == ASIDE {
        return;
    }
    st.slot(key, item).status = Status::Waiting;
    if item.is_some() {
        settle_items(run, st, key);
    }
}

fn void(st: &mut State, keys: &HashSet<String>) {
    let mut gone = vec![];
    for (tid, t) in st
        .tasks
        .iter_mut()
        .filter(|(_, t)| t.open && keys.contains(&t.node))
    {
        (t.open, t.void) = (false, true);
        gone.push(tid.clone());
    }
    for t in gone {
        st.event("task.void", json!({"task": t}));
    }
    // 先放着的问题不因为返工就不问了；真不用问的，由那一步自己去掉
    st.waits
        .retain(|_, w| w.kind == ASIDE || !keys.contains(&w.node));
    st.artifacts.retain(|_, a| !keys.contains(&a.node));
    st.accept
        .retain(|k, _| !keys.contains(k.split('[').next().unwrap_or(k)));
}

/// 检查没通过。写了 `gather` 的先记着，等后面连着的检查也查完，由 [`flush`] 一起打回；其余的马上打回。
fn turn_back(
    run: &Run,
    st: &mut State,
    key: &str,
    target: &str,
    issues: Vec<Issue>,
    routes: Vec<String>,
) -> Result<()> {
    let g = run.g();
    // 没通过时选不出后面走哪条的，没法接着查
    let on = sched::route(g, key, &routes, &|n| work::read_artifact(run, st, n));
    let (true, Ok(d)) = (g.nodes[key].gather, on) else {
        return rework(run, st, &[key], target, issues, false, None);
    };
    st.event(
        "node.held",
        json!({"node": key, "target": target, "issues": issues}),
    );
    let n = &mut st.nodes[key];
    let said = format!(
        "没通过，{} 条问题先记着，等其他检查查完一起打回",
        issues.len()
    );
    (n.ended, n.summary, n.routes) = (Some(now()), Some(said), routes);
    n.held = Some(Held {
        target: target.into(),
        issues,
    });
    sched::succeed(g, st, key, d);
    Ok(())
}

/// 这一步就是在替记着的问题等人：人定了不再返工，就都不用记了。
fn drop_held(st: &mut State, key: &str) {
    if st.nodes[key].held.is_some() {
        st.nodes.values_mut().for_each(|n| n.held = None);
    }
}

/// 把记着的问题合成一次打回，返工的人一次看全。
pub fn flush(run: &Run, st: &mut State) -> Result<()> {
    let (by, target, issues) = gathered(run.g(), st);
    let by: Vec<&str> = by.iter().map(String::as_str).collect();
    rework(run, st, &by, &target, issues, false, None)
}

/// 记着的问题：(哪几项检查，退回哪一步，全部问题)。
fn gathered(g: &Graph, st: &State) -> (Vec<String>, String, Vec<Issue>) {
    let mut held: Vec<(&String, &Held)> = st
        .nodes
        .iter()
        .filter_map(|(k, n)| Some((k, n.held.as_ref()?)))
        .collect();
    held.sort_by_key(|(k, _)| g.ancestors(k).len());
    let target = g
        .earliest(held.iter().map(|(_, h)| &h.target))
        .cloned()
        .unwrap_or_default();
    let issues = held
        .iter()
        .flat_map(|(k, h)| {
            let target = &target;
            h.issues.iter().map(move |i| Issue {
                title: format!("【{}】{}", g.nodes[*k].name, i.title),
                fix: i
                    .fix
                    .clone()
                    .or_else(|| (h.target != *target).then(|| h.target.clone())),
                ..i.clone()
            })
        })
        .collect();
    let by = held.iter().map(|(k, _)| (*k).clone()).collect();
    (by, target, issues)
}

/// 这些步骤重来。`keep` 里写了的步骤，点到的项不重做，产物和验收结果继续有效。
fn redo(g: &Graph, st: &mut State, keys: &HashSet<String>, mut keep: HashMap<String, Vec<String>>) {
    let kept = |n: &str, i: &str| keep.get(n).is_some_and(|v| v.iter().any(|x| x == i));
    let art: Vec<_> = st
        .artifacts
        .iter()
        .filter(|(_, a)| {
            let item = st.tasks.get(&a.task).and_then(|t| t.item.as_ref());
            item.is_some_and(|i| kept(&a.node, i))
        })
        .map(|(k, a)| (k.clone(), a.clone()))
        .collect();
    let acc: Vec<_> = keep
        .iter()
        .flat_map(|(n, v)| v.iter().map(move |i| format!("{n}[{i}]")))
        .filter_map(|at| st.accept.get_key_value(&at))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    void(st, keys);
    st.artifacts.extend(art);
    st.accept.extend(acc);
    sched::reset(g, st, keys);
    for k in keys {
        let n = &mut st.nodes[k];
        let keep = keep.remove(k);
        *n = Slot {
            reworks: n.reworks,
            started: n.started.take(),
            items: n.items.take().filter(|_| keep.is_some()),
            answer: n.answer.take(),
            past: std::mem::take(&mut n.past),
            keep: keep.unwrap_or_default(),
            ..Slot::default()
        };
    }
}

/// 先放着的几项都有答复了：只补做它们，做完的项不动。还有没做完的就先等着，返回 `false`。
pub fn pick_up(run: &Run, st: &mut State) -> bool {
    let g = run.g();
    if st.settled.is_empty() || st.waits.values().any(|w| w.kind == ASIDE) {
        return false;
    }
    let mut keys = HashSet::new();
    for s in &st.settled {
        keys.extend(g.descendants(&s.node));
        if s.answer.is_some() {
            keys.insert(s.node.clone());
        }
    }
    let busy = |s: Status| matches!(s, Status::Running | Status::Waiting | Status::Failed);
    if keys.iter().any(|k| busy(st.nodes[k].status))
        || st
            .settled
            .iter()
            .any(|s| st.nodes[&s.node].status != Status::Ok)
    {
        return false;
    }
    let done = |x: &IndexMap<String, Slot>| {
        let ok = x.iter().filter(|(_, x)| x.status == Status::Ok);
        ok.map(|(i, _)| i.clone()).collect()
    };
    let keep = keys
        .iter()
        .filter_map(|k| Some((k.clone(), done(st.nodes[k].items.as_ref()?))))
        .collect();
    redo(g, st, &keys, keep);
    let mut back: IndexMap<String, Vec<Issue>> = IndexMap::new();
    for s in std::mem::take(&mut st.settled) {
        let Some(said) = &s.answer else { continue };
        let add = |a: &mut Option<String>, t: String| {
            *a = Some(a.take().map_or(t.clone(), |a| format!("{a}\n\n{t}")));
        };
        if g.nodes[&s.node].for_each.is_some() {
            add(&mut st.slot(&s.node, Some(&s.item)).answer, said.clone());
            continue;
        }
        add(&mut st.nodes[&s.node].answer, format!("{}：{said}", s.item));
        back.entry(s.node).or_default().push(Issue::new(
            format!("{}（{}）", s.item, s.ask),
            format!("用户答复：{said}"),
        ));
    }
    for (k, issues) in back {
        let f = Feedback {
            by: "先放着的几项用户答复了，只改它们，别的项不要动".into(),
            from: String::new(),
            issues,
        };
        let n = &mut st.nodes[&k];
        n.past.push(f.clone());
        n.feedback = Some(f);
    }
    st.event("aside.resumed", json!({"reset": keys}));
    true
}

/// 打回：目标和受影响的下游重来，问题写进返工者的任务书。`by` 有几个，就是几项检查合在一起打回。
pub fn rework(
    run: &Run,
    st: &mut State,
    by: &[&str],
    target: &str,
    issues: Vec<Issue>,
    force: bool,
    who: Option<&str>,
) -> Result<()> {
    let g = run.g();
    let mut keys = HashSet::new();
    for b in by {
        let own = st.nodes[*b].held.as_ref().map(|h| h.target.clone());
        keys.extend(sched::plan_rework(g, b, own.as_deref().unwrap_or(target))?);
    }
    let names: String = by
        .iter()
        .map(|b| format!("「{}」", g.nodes[*b].name))
        .collect();
    let last = by.last().copied().unwrap_or_default();
    if !force && sched::exhausted(g, st, target) {
        let lines: String = issues
            .iter()
            .take(5)
            .map(|i| format!("\n{}", tail(&i.line(), 400)))
            .collect();
        let why = format!(
            "{} 已返工 {} 次，仍没通过{names}：{lines}",
            g.nodes[target].name,
            g.cap(target),
        );
        // 记着问题的检查已经算走过了，等人决定时要把它后面的路重新关上
        g.out(last).for_each(|e| st.edges[&e.id] = None);
        hold(
            run,
            st,
            last,
            None,
            "rework_limit",
            why,
            Wait {
                target: Some(target.into()),
                issues,
                ..Wait::default()
            },
        );
        return Ok(());
    }
    // 每个问题都点了名：没被点名又已通过的项不用重做，产物和验收结果继续有效
    let each = g.nodes[target].for_each.is_some();
    let named: Vec<&String> = issues.iter().filter_map(|i| i.item.as_ref()).collect();
    let mut keep = vec![];
    if each && !named.is_empty() && named.len() == issues.len() {
        let all = st.nodes[target].items.iter().flatten();
        keep = all
            .filter(|(k, x)| x.status == Status::Ok && !named.contains(k))
            .map(|(k, _)| k.clone())
            .collect();
    }
    redo(g, st, &keys, HashMap::from([(target.to_string(), keep)]));
    // 不同问题可能归不同的步骤改：各自写进各自的任务书
    let mut split: IndexMap<String, Vec<Issue>> = IndexMap::from([(target.to_string(), vec![])]);
    for i in &issues {
        let k = i
            .fix
            .as_ref()
            .filter(|f| keys.contains(*f))
            .cloned()
            .unwrap_or_else(|| target.into());
        split.entry(k).or_default().push(i.clone());
    }
    for (k, v) in split {
        let n = &mut st.nodes[&k];
        n.reworks += 1;
        let f = Feedback {
            by: who.map_or_else(
                || format!("{names}没通过，第 {} 次", n.reworks),
                String::from,
            ),
            from: by.join(" "),
            issues: v,
        };
        if !f.issues.is_empty() {
            n.past.push(f.clone());
        }
        n.feedback = Some(f);
    }
    let reset: Vec<&String> = g.real().filter(|k| keys.contains(*k)).collect();
    st.event(
        "node.rework",
        json!({"node": target, "by": by, "count": st.nodes[target].reworks, "issues": issues, "reset": reset}),
    );
    Ok(())
}

fn fail(st: &mut State, key: &str, why: String) {
    st.event("node.failed", json!({"node": key, "error": why}));
    let n = &mut st.nodes[key];
    (n.status, n.error, n.ended) = (Status::Failed, Some(why), Some(now()));
}

pub fn fail_node(st: &mut State, key: &str, e: &Error) {
    fail(st, key, e.to_string());
}

/// 逐项都有结论后，合成这个节点的结论。
fn settle_items(run: &Run, st: &mut State, key: &str) {
    let ns = &mut st.nodes[key];
    let items = ns.items.get_or_insert_default();
    let has = |s: Status| items.values().any(|x| x.status == s);
    if has(Status::Running) || has(Status::Pending) {
        return;
    }
    let bad = has(Status::Failed);
    let own: Vec<String> = items
        .iter()
        .filter(|(_, x)| x.status == Status::Waiting && !x.parked)
        .map(|(k, _)| k.clone())
        .collect();
    if !own.is_empty() {
        // 只是几项要问用户，后面又有逐项做的步骤：问题先放着，其余的项接着往下走
        let g = run.g();
        let clean = !bad && items.values().all(|x| x.back.is_empty());
        let on = g
            .descendants(key)
            .iter()
            .any(|k| g.nodes[k].for_each.is_some());
        let asked = |w: &Wait| w.node == key && w.item.as_ref().is_some_and(|i| own.contains(i));
        let soft = |w: &Wait| w.kind == "question" || w.kind == ASIDE;
        let easy = st.waits.values().filter(|w| asked(w)).all(soft);
        if !(clean && on && easy && sched::labels(g, key).is_empty()) {
            ns.status = Status::Waiting;
            return;
        }
        for w in st.waits.values_mut().filter(|w| asked(w)) {
            w.kind = ASIDE.into();
        }
    }
    let back: Vec<Issue> = items
        .values_mut()
        .flat_map(|x| std::mem::take(&mut x.back))
        .collect();
    if !back.is_empty() {
        let t = run.g().nodes[key].reject_to[0].clone();
        if let Err(e) = turn_back(run, st, key, &t, back, vec![]) {
            fail_node(st, key, &e);
        }
    } else if bad {
        let why = items
            .iter()
            .filter(|(_, x)| x.status == Status::Failed)
            .map(|(k, x)| format!("{k}：{}", x.error.as_deref().unwrap_or("")));
        let why = why.collect::<Vec<_>>().join("；");
        fail(st, key, why);
    } else {
        let mut routes: Vec<String> = items.values().flat_map(|x| x.routes.clone()).collect();
        routes.sort();
        routes.dedup();
        let ok = items.values().filter(|x| x.status == Status::Ok).count();
        let s = match items.len() - ok {
            0 => format!("{ok} 项全部完成"),
            n => format!("{ok} 项完成，{n} 项先放着，等用户答复"),
        };
        finish_ok(run, st, key, routes, s);
    }
}

fn finish_ok(run: &Run, st: &mut State, key: &str, routes: Vec<String>, summary: String) {
    let d = match sched::route(run.g(), key, &routes, &|n| work::read_artifact(run, st, n)) {
        Ok(d) => d,
        Err(e) => return fail_node(st, key, &e),
    };
    st.event(
        "node.ok",
        json!({"node": key, "summary": summary, "routes": routes}),
    );
    let n = &mut st.nodes[key];
    (n.ended, n.summary, n.routes) = (Some(now()), Some(summary), routes);
    (n.feedback, n.trouble) = (None, None);
    sched::succeed(run.g(), st, key, d);
}

/// 通过了但还没解决的事：(步骤名, 说明)。给了 `before` 就只看它的上游。
pub fn leftover<'a>(g: &'a Graph, st: &'a State, before: Option<&str>) -> Vec<(&'a str, &'a str)> {
    let up = before.map(|k| g.ancestors(k));
    g.nodes
        .iter()
        .filter(|(k, _)| up.as_ref().is_none_or(|u| u.contains(*k)))
        .flat_map(|(k, n)| {
            let s = &st.nodes[k];
            let each = s.items.iter().flatten().flat_map(|(_, x)| &x.left);
            s.left
                .iter()
                .chain(each)
                .map(|t| (n.name.as_str(), t.as_str()))
        })
        .collect()
}

/// 有疑问、先放在一边的一项。
#[derive(Clone, Debug, Deserialize)]
pub struct Aside {
    pub item: String,
    pub question: String,
}

/// 一个任务的结果。
#[derive(Default)]
pub struct Done {
    pub outcome: String,
    pub summary: String,
    pub routes: Vec<String>,
    pub issues: Vec<Issue>,
    pub target: Option<String>,
    /// 通过了，但还没解决、要让用户知道的事
    pub left: Vec<String>,
    /// 做完了，但这几项有疑问：先放着，其余的往下走
    pub aside: Vec<Aside>,
    /// 重试也没用
    pub fatal: bool,
    pub proofs: Vec<(String, bool, By, String)>,
}

impl Done {
    pub fn new(outcome: &str, summary: impl Into<String>) -> Self {
        Done {
            outcome: outcome.into(),
            summary: summary.into(),
            ..Self::default()
        }
    }

    pub fn fatal(summary: impl Into<String>) -> Self {
        Done {
            fatal: true,
            ..Self::new("fail", summary)
        }
    }
}

fn prove(st: &mut State, at: String, task: &str, proofs: Vec<(String, bool, By, String)>) {
    if proofs.is_empty() {
        return;
    }
    let list: Vec<Value> = proofs
        .iter()
        .map(|(id, ok, by, e)| json!({"id": id, "ok": ok, "by": by, "evidence": e}))
        .collect();
    st.event(
        "accept.judged",
        json!({"at_node": at, "task": task, "results": list}),
    );
    let m = st.accept.entry(at).or_default();
    for (id, ok, by, evidence) in proofs {
        m.insert(
            id,
            Proof {
                ok,
                by,
                evidence,
                task: task.into(),
                at: now(),
            },
        );
    }
}

/// 作废任务的结果直接丢掉。
pub fn apply(run: &Run, st: &mut State, tid: &str, mut r: Done, ctx: &Value) -> Result<()> {
    if !st.tasks[tid].open {
        st.event("task.late", json!({"task": tid}));
        return Ok(());
    }
    let brief = tail(&r.summary, 400);
    let t = &mut st.tasks[tid];
    (t.open, t.ended, t.outcome, t.summary) = (
        false,
        Some(epoch()),
        Some(r.outcome.clone()),
        Some(brief.clone()),
    );
    let (key, item, kind) = (t.node.clone(), t.item.clone(), t.kind.clone());
    let (item, node) = (item.as_deref(), &run.g().nodes[&key]);
    st.event(
        "task.done",
        json!({"task": tid, "outcome": r.outcome, "summary": r.summary}),
    );
    let at = item.map_or(key.clone(), |i| format!("{key}[{i}]"));
    prove(st, at, tid, std::mem::take(&mut r.proofs));
    if r.outcome != "fail" {
        // 打回和提问时也先留底：人可能决定"接受现状"，那时下游要用这些产物
        work::keep(run, st, tid, node, &key, ctx)?;
    }
    if r.outcome == "human" {
        let kind = if kind == "agent" {
            "question"
        } else {
            "script_question"
        };
        let why = if r.summary.is_empty() {
            "需要人处理".into()
        } else {
            r.summary
        };
        hold(
            run,
            st,
            &key,
            item,
            kind,
            why,
            Wait {
                routes: r.routes,
                ..Wait::default()
            },
        );
        return Ok(());
    }
    if r.outcome == "fail" {
        let slot = st.slot(&key, item);
        slot.tries += 1;
        let n = slot.tries;
        if n <= node.retries && !r.fatal {
            st.event(
                "task.retry",
                json!({"task": tid, "tries": n, "error": r.summary}),
            );
            st.slot(&key, item).trouble = Some(tail(&r.summary, 1500));
            match item {
                None => sched::reset(run.g(), st, &HashSet::from([key])),
                Some(_) => st.slot(&key, item).status = Status::Pending,
            }
            return Ok(());
        }
        if node.on_fail.as_deref() == Some("rework") {
            r.outcome = "rework".into();
            if r.issues.is_empty() {
                r.issues.push(Issue::new(
                    format!("{}没通过", node.name),
                    r.summary.clone(),
                ));
            }
        }
    }
    if r.outcome == "rework" {
        if node.reject_to.is_empty() {
            r = Done::fatal(format!(
                "要求返工，但 {key} 没有配置 rejectTo：{}",
                r.summary
            ));
        } else {
            if r.issues.is_empty() {
                r.issues.push(Issue::new(
                    if brief.is_empty() {
                        "没有写原因".into()
                    } else {
                        brief
                    },
                    "",
                ));
            }
            if let Some(i) = item {
                let slot = st.slot(&key, item);
                slot.status = Status::Ok;
                slot.back = r
                    .issues
                    .into_iter()
                    .map(|x| Issue {
                        item: x.item.or(Some(i.into())),
                        ..x
                    })
                    .collect();
                settle_items(run, st, &key);
                return Ok(());
            }
            let to = &node.reject_to;
            let short = |x: &&String| {
                r.target
                    .as_ref()
                    .is_some_and(|t| *x == t || x.rsplit('/').next() == Some(t))
            };
            let by_issue = run.g().earliest(
                r.issues
                    .iter()
                    .filter_map(|i| i.fix.as_ref())
                    .filter(|f| to.contains(f)),
            );
            let target = to.iter().find(short).or(by_issue).unwrap_or(&to[0]).clone();
            return turn_back(run, st, &key, &target, r.issues, r.routes);
        }
    }
    if r.outcome == "fail" {
        let why = tail(&r.summary, 1500);
        if item.is_none() {
            fail(st, &key, why);
        } else {
            let s = st.slot(&key, item);
            (s.status, s.error, s.ended) = (Status::Failed, Some(why), Some(now()));
            settle_items(run, st, &key);
        }
        return Ok(());
    }
    st.slot(&key, item).left = r.left;
    if item.is_some() {
        let s = st.slot(&key, item);
        (s.status, s.summary, s.routes) = (Status::Ok, Some(brief), r.routes);
        s.trouble = None;
        settle_items(run, st, &key);
    } else {
        for a in r.aside {
            // 返工时又提了同一项，以新的问法为准
            let same = |n: &str, i: Option<&str>| n == key && i == Some(a.item.as_str());
            st.waits
                .retain(|_, w| w.kind != ASIDE || !same(&w.node, w.item.as_deref()));
            st.settled.retain(|s| !same(&s.node, Some(&s.item)));
            let q = a.question.trim().into();
            hold(run, st, &key, Some(&a.item), ASIDE, q, Wait::default());
        }
        finish_ok(run, st, &key, r.routes, brief);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 收卷
// ---------------------------------------------------------------------------

/// 对一条标准的回答：达到没有，凭什么。
#[derive(Deserialize)]
struct Answer {
    ok: bool,
    #[serde(default)]
    evidence: String,
    #[serde(default)]
    items: Vec<String>,
}

/// 逐条核对：一条都不能漏，每条都要有像样的证据。
fn answers(
    want: &[&Criterion],
    given: Option<Value>,
    judge: bool,
    bad: &mut Vec<String>,
) -> Vec<(Criterion, Answer)> {
    let mut given = match given {
        Some(Value::Object(o)) => o,
        None if want.is_empty() => return vec![],
        None => {
            bad.push("要用 --accept 逐条交代验收标准，格式见任务书".into());
            return vec![];
        }
        Some(_) => {
            bad.push(
                "--accept 要是一个对象：{\"标准 id\": {\"ok\": true, \"evidence\": \"…\"}}".into(),
            );
            return vec![];
        }
    };
    let mut out = vec![];
    for c in want {
        let Some(v) = given.remove(&c.id) else {
            bad.push(format!("标准 {}「{}」没有给结论", c.id, c.text));
            continue;
        };
        match serde_json::from_value::<Answer>(v) {
            Err(e) => bad.push(format!("标准 {} 的结论写法不对：{e}", c.id)),
            Ok(a) if a.evidence.trim().chars().count() < 6 || a.evidence.contains("<写证据") => {
                bad.push(format!("标准 {}「{}」没有写证据：说清看了什么、跑了什么、结果是什么", c.id, c.text));
            }
            Ok(a) if !a.ok && !judge => bad.push(format!(
                "你自己判断「{}」还没达到：继续做到达到再交；做不到或标准本身有问题，用 --outcome human 问用户",
                c.text
            )),
            Ok(a) => out.push(((*c).clone(), a)),
        }
    }
    bad.extend(given.keys().map(|k| format!("没有 id 为 {k} 的标准")));
    out
}

#[derive(Default)]
pub struct Submit {
    pub outcome: String,
    pub summary: String,
    pub routes: Vec<String>,
    pub accept: Option<Value>,
    pub issues: Vec<Issue>,
    pub target: Option<String>,
    pub aside: Vec<Aside>,
}

/// 先放着的项写得对不对：能不能放，点到的项在不在后面要用的单子上。
fn check_aside(run: &Run, st: &State, key: &str, item: Option<&str>, s: &Submit) -> Vec<String> {
    let (g, node) = (run.g(), &run.g().nodes[key]);
    if s.aside.is_empty() {
        return vec![];
    }
    if s.outcome != "pass" || node.verdict {
        return vec!["--aside 只能和正常交卷（--outcome pass）一起用，评审步骤不能用".into()];
    }
    if item.is_some() {
        return vec!["这个任务只有一项，有疑问就用 --outcome human 问，别的项不受影响".into()];
    }
    let mut bad = vec![];
    let lists: Vec<IndexMap<String, Value>> = g
        .descendants(key)
        .iter()
        .filter_map(|k| Some((&g.nodes[k], g.nodes[k].for_each.as_ref()?)))
        .filter_map(|(n, f)| items_of(run, st, n, &f.items).ok())
        .collect();
    for a in &s.aside {
        if a.item.trim().is_empty() || a.question.trim().chars().count() < 6 {
            bad.push("--aside 每条都要写 item（哪一项）和 question（要用户定什么）".into());
        } else if !lists.is_empty() && !lists.iter().any(|l| l.contains_key(&a.item)) {
            let some: Vec<&str> = lists[0].keys().take(8).map(String::as_str).collect();
            bad.push(format!(
                "--aside 里没有叫 {} 的项，照单子上的写，例如：{}",
                a.item,
                some.join("、")
            ));
        }
    }
    bad
}

pub fn submit(run: &Run, tid: &str, mut s: Submit) -> Result<String> {
    let st = run.state()?;
    // 任务书的路径里是目录名（plan-1），编号是 plan#1：照着路径抄过来的也认
    let known = st.tasks.keys().find(|k| *k == tid || task_slug(k) == tid);
    let tid = known.map_or(tid, |k| k.as_str());
    let Some(t) = st.tasks.get(tid).filter(|t| t.kind == "agent") else {
        return refuse(format!(
            "没有任务 {tid}。用 {} 看现在该做什么",
            cmd(&["next", &run.path()])
        ));
    };
    if st.status == Status::Stopped {
        return refuse("这次运行已被停止，不收卷");
    }
    if t.void {
        return refuse(format!(
            "任务 {tid} 已作废（上游被打回重做），这份结果不要了。停下即可"
        ));
    }
    if !t.open {
        return Ok(format!("ACCEPTED（{tid} 之前已经交过，不用再交）"));
    }
    let g = run.g();
    let (key, node, item) = (&t.node, &g.nodes[&t.node], t.item.as_deref());
    let ctx = ctx_of(run, node, item_value(run, key, item)?)?;
    let mut bad: Vec<String> = vec![];
    let mut proofs = vec![];
    if s.summary.trim().is_empty() {
        bad.push("--summary 不能为空".into());
    }
    bad.extend(check_aside(run, &st, key, item, &s));
    match s.outcome.as_str() {
        "human" => {}
        "pass" | "rework" => {
            // 不把关的步骤只有一种理由往回退：上游给的东西不成立。写了 rejectTo 才行
            let refute = !node.verdict && s.outcome == "rework" && !node.reject_to.is_empty();
            if !node.verdict && !refute && (s.outcome == "rework" || !s.issues.is_empty()) {
                bad.push(
                    "这个节点不负责把关，不能要求返工；做不下去请用 --outcome human 问用户".into(),
                );
            }
            if refute && s.issues.iter().all(|i| i.detail.trim().chars().count() < 6) {
                bad.push(
                    "往回退要用 --issues 写清哪里不成立、证据是什么：[{\"title\": \"…\", \"detail\": \"…\"}]"
                        .into(),
                );
            }
            let labs = sched::labels(g, key);
            if s.routes.iter().any(|r| !labs.contains(r)) {
                bad.push(format!("路由标签只能是 {labs:?}"));
            }
            let want: Vec<&Criterion> = node
                .accept
                .iter()
                .filter(|c| c.by != By::Check && !refute)
                .collect();
            if refute {
                s.accept = None;
            }
            let got = answers(&want, s.accept.take(), node.verdict, &mut bad);
            for (c, a) in &got {
                proofs.push((c.id.clone(), a.ok, c.by, a.evidence.clone()));
                let one = |item| Issue {
                    title: format!("没达到：{}", c.text),
                    detail: a.evidence.clone(),
                    item,
                    criterion: Some(c.id.clone()),
                    fix: c.fix.clone(),
                };
                if !a.ok && a.items.is_empty() {
                    s.issues.push(one(None));
                } else if !a.ok {
                    s.issues
                        .extend(a.items.iter().map(|i| one(Some(i.clone()))));
                }
            }
            if s.outcome == "rework" && s.issues.is_empty() && !refute {
                bad.push("要求返工，但每条标准都写了达到，也没有用 --issues 列出别的问题".into());
            }
            bad.extend(check_writes(run, &st, tid, node, &ctx)?);
            if s.issues.is_empty() {
                bad.extend(work::check_outputs(run, node, &ctx, Some(fresh(&st, t)))?);
            }
            if bad.is_empty() && s.issues.is_empty() && item.is_none() {
                let fresh: HashMap<&str, PathBuf> = work::paths(run, node, &ctx)?
                    .into_iter()
                    .filter_map(|(o, _, mut f)| {
                        if f.len() == 1 && f[0].is_file() {
                            Some((o.name.as_str(), f.remove(0)))
                        } else {
                            None
                        }
                    })
                    .collect();
                let read = |n: &str| match fresh.get(n) {
                    Some(p) => fs::read_to_string(p).ok(),
                    None => work::read_artifact(run, &st, n),
                };
                if let Err(e) = sched::route(g, key, &s.routes, &read) {
                    bad.push(e.to_string());
                }
            }
            if bad.is_empty() && !refute {
                // 前面都合格了才花时间跑命令
                let names: Vec<&str> = s.aside.iter().map(|a| a.item.as_str()).collect();
                let env = HashMap::from([("FLOWMAP_ASIDE".to_string(), names.join("\n"))]);
                let (ran, failed) = run_checks(run, tid, node, &ctx, env)?;
                proofs.extend(ran);
                if node.verdict {
                    s.issues.extend(failed);
                } else {
                    bad.extend(failed.iter().map(|i| format!("{}\n{}", i.title, i.detail)));
                }
            }
            s.outcome = if s.issues.is_empty() {
                "pass"
            } else {
                "rework"
            }
            .into();
        }
        _ => bad.push("--outcome 只能是 pass / rework / human".into()),
    }
    let r = run.tx(|st| {
        let t = &mut st.tasks[tid];
        if !t.open {
            return Ok(Err(if t.void {
                "任务已作废，停下即可"
            } else {
                "ACCEPTED（已处理）"
            }
            .to_string()));
        }
        if bad.is_empty() {
            let d = Done {
                outcome: s.outcome,
                summary: s.summary,
                routes: s.routes,
                issues: s.issues,
                target: s.target,
                left: vec![],
                aside: s.aside,
                fatal: false,
                proofs,
            };
            return apply(run, st, tid, d, &ctx).map(|()| Ok(true));
        }
        t.rejects += 1;
        t.taken = true;
        t.problems.clone_from(&bad);
        let n = t.rejects;
        st.event(
            "submit.rejected",
            json!({"task": tid, "times": n, "problems": bad}),
        );
        if n < node.max_submits.unwrap_or(MAX_SUBMITS) {
            // 交卷的人要是中途没了，接手的读到的任务书里有这些原因
            write(
                &run.task_dir(tid).join("brief.md"),
                &brief::write_brief(run, st, tid)?,
            )?;
            return Ok(Ok(false));
        }
        st.slot(key, item).trouble = Some(tail(&bad.join("\n"), 1500));
        let t = &mut st.tasks[tid];
        (t.open, t.ended, t.outcome) = (false, Some(epoch()), Some("stuck".into()));
        hold(
            run,
            st,
            key,
            item,
            "question",
            format!(
                "{} 连续 {n} 次交卷没通过：{}",
                node.name,
                tail(&bad.join("；"), 600)
            ),
            Wait::default(),
        );
        Ok(Err(
            "STOPPED：交卷次数用完，已转给用户处理。停下，不要再改".into()
        ))
    })?;
    match r {
        Err(msg) => Ok(msg),
        Ok(false) => refuse(format!(
            "REJECTED，流程没有前进。改好下面的问题后重新交卷：\n{}",
            bad.iter()
                .map(|b| format!("- {b}"))
                .collect::<Vec<_>>()
                .join("\n")
        )),
        Ok(true) => {
            driver::spawn(run)?;
            Ok(accepted(run, node))
        }
    }
}

/// 看见有子 Agent 带着这些任务起来了：`said` 是派活时说的话。
pub fn taken(run: &Run, said: &str) -> Result<()> {
    let st = run.state()?;
    let mine: Vec<&String> = st
        .tasks
        .iter()
        .filter(|(k, t)| t.open && !t.taken && said.contains(&turn::order(run, k)))
        .map(|(k, _)| k)
        .collect();
    if mine.is_empty() {
        return Ok(());
    }
    run.tx(|s| {
        for k in &mine {
            s.tasks[*k].taken = true;
            s.event("task.taken", json!({"task": k}));
        }
        Ok(())
    })
}

const MAX_DROPS: u32 = 3;

/// 领了任务的子 Agent 没交卷就结束了：重新派一次；接连几个都这样，就不是换一个能解决的，请用户看。
pub fn dropped(run: &Run, tid: &str) -> Result<()> {
    run.tx(|st| {
        let t = &mut st.tasks[tid];
        if !t.open || t.handed.is_none() {
            return Ok(());
        }
        (t.handed, t.taken) = (None, false);
        t.dropped += 1;
        let (n, key, item) = (t.dropped, t.node.clone(), t.item.clone());
        st.event("task.dropped", json!({"task": tid, "times": n}));
        if n < MAX_DROPS {
            return write(
                &run.task_dir(tid).join("brief.md"),
                &brief::write_brief(run, st, tid)?,
            );
        }
        let t = &mut st.tasks[tid];
        (t.open, t.ended, t.outcome) = (false, Some(epoch()), Some("dropped".into()));
        let why = format!(
            "{} 连续派了 {n} 次，每次都没交卷就结束了。看看任务是不是太大，或者缺了什么",
            run.g().nodes[&key].name
        );
        hold(
            run,
            st,
            &key,
            item.as_deref(),
            "question",
            why,
            Wait::default(),
        );
        Ok(())
    })
}

/// 交卷通过之后怎么办，取决于交卷的是谁。认得出来就只说一种，免得它挑错。
fn accepted(run: &Run, node: &Node) -> String {
    let done = "ACCEPTED。这个任务结束了，不用再交。";
    let stop = "停下，最后只回复一行结论，不要再运行 flowmap";
    let go = format!("马上运行 {}", cmd(&["next", &run.path()]));
    let worker = host::worker().map(|w| w && run.leader() != host::thread());
    match worker {
        _ if run.meta.agent_cmd.is_some() => format!("{done}\n{stop}。"),
        Some(true) => format!("{done}\n{stop}。"),
        Some(false) => format!("{done}\n{go}"),
        None if node.inline => format!("{done}\n{go}"),
        // 能起子 Agent 的宿主里，交这种卷的几乎都是子 Agent。推进的命令主会话手里已经有了，这里不再印
        None if host::delegates() => format!(
            "{done}\n{stop}。\n（如果你是带着流程走的主会话：照上一次 next 输出里的「然后」继续）"
        ),
        None => format!(
            "{done}\n你收到的第一句话是「读 …/brief.md，照它做完并交卷」：{stop}。\n否则你是带着流程走的主会话：{go}"
        ),
    }
}

fn check_writes(run: &Run, st: &State, tid: &str, node: &Node, ctx: &Value) -> Result<Vec<String>> {
    let f = run.task_dir(tid).join("before.json");
    let Some(mut ok) = allowed(node, ctx)?.filter(|_| f.is_file()) else {
        return Ok(vec![]);
    };
    let (own, since) = (ok.clone(), st.tasks[tid].issued);
    for (other, t) in &st.tasks {
        // 同一时间段里别的任务也可能在写，它们允许写的不算在我头上。
        // 同一组里做完的那几项也一样：交完卷又回头改一下自己的，后派的会看成是自己多出来的，又还原不了
        let sibling = t.node == st.tasks[tid].node && t.item != st.tasks[tid].item;
        if other == tid || !sibling && t.ended.unwrap_or(f64::MAX) < since {
            continue;
        }
        let n = &run.g().nodes[&t.node];
        // 打回以后重新列的单子可能变短。已经不在单子上的，这一轮开始前就做完了，它的路径也填不出来
        let item = item_value(run, &t.node, t.item.as_deref())?;
        if t.item.is_some() && item.as_ref().is_some_and(gone) {
            continue;
        }
        match n.kind.as_str() {
            "script" => return Ok(vec![]), // 有脚本同时在跑，分不清是谁改的，不冤枉人
            "agent" => match allowed(n, &ctx_of(run, n, item)?)? {
                None => return Ok(vec![]),
                Some(a) => ok.extend(a),
            },
            _ => {}
        }
    }
    let old: work::Snap = serde_json::from_str(&fs::read_to_string(f)?)?;
    let over: Vec<String> = work::changed(run.work(), &old)
        .into_iter()
        .filter(|x| !work::hit(x, &ok))
        .take(10)
        .collect();
    if over.is_empty() {
        return Ok(vec![]);
    }
    let can = if own.is_empty() {
        "这一步不能改任何文件".into()
    } else {
        format!("只能改 {}", own.join("、"))
    };
    Ok(vec![format!(
        "改了不该改的文件：{}（{can}）。请还原",
        over.join("、")
    )])
}

type Proofs = Vec<(String, bool, By, String)>;

/// 引擎亲自跑写了 `run` 的标准。返回 (每条的结果, 没通过的)。
pub fn run_checks(
    run: &Run,
    tid: &str,
    node: &Node,
    ctx: &Value,
    env: HashMap<String, String>,
) -> Result<(Proofs, Vec<Issue>)> {
    let (mut proofs, mut failed) = (vec![], vec![]);
    let mut env = env;
    env.extend([
        ("FLOWMAP_TASK".into(), tid.into()),
        ("FLOWMAP_RUN".into(), run.path()),
        ("FLOWMAP_WORKSPACE".into(), run.work().display().to_string()),
        ("FLOWMAP_FLOW_DIR".into(), run.flow_dir()),
    ]);
    for (k, v) in ctx["inputs"].as_object().into_iter().flatten() {
        env.insert(input_var(k), text(v));
    }
    if let Some(i) = ctx.get("item") {
        env.extend([
            ("FLOWMAP_ITEM_KEY".into(), text(&i["key"])),
            ("FLOWMAP_ITEM".into(), i.to_string()),
        ]);
    }
    for c in node.by(By::Check) {
        let log = run
            .dir
            .join("logs")
            .join(format!("{}.{}.log", task_slug(tid), slug(&c.id)));
        let argv = [
            "bash".into(),
            "-c".into(),
            c.run.clone().unwrap_or_default(),
        ];
        let (rc, out) = work::exec(
            &argv,
            run.work(),
            &env,
            None,
            c.timeout.unwrap_or(300.0),
            &log,
            |_| Ok(()),
        )?;
        let how = match rc {
            Some(n) => format!("退出码 {n}"),
            None => "超时".into(),
        };
        proofs.push((
            c.id.clone(),
            rc == Some(0),
            By::Check,
            format!("`{}` {how}", tail(c.run.as_deref().unwrap_or(""), 160)),
        ));
        if rc != Some(0) {
            failed.push(Issue {
                title: format!("没达到：{}", c.text),
                detail: match tail(&out, 1500).trim() {
                    "" => format!("`{}` {how}", c.run.as_deref().unwrap_or("")),
                    said => format!("`{}` {how}：\n{said}", c.run.as_deref().unwrap_or("")),
                },
                item: None,
                criterion: Some(c.id.clone()),
                fix: c.fix.clone(),
            });
        }
    }
    Ok((proofs, failed))
}

pub fn input_var(k: &str) -> String {
    let k: String = k
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("FLOWMAP_INPUT_{k}")
}

// ---------------------------------------------------------------------------
// 人的决定与控制
// ---------------------------------------------------------------------------

pub struct Decision<'a> {
    pub action: &'a str,
    pub text: &'a str,
    /// 从哪个入口来的，写进流水
    pub via: &'a str,
    pub route: Option<String>,
    pub target: Option<String>,
}

/// 只记下决定，不往下推进：hook 在宿主的沙箱外面运行，流程里的脚本不该从那里跑起来。
pub fn decide(run: &Run, code: &str, d: &Decision) -> Result<String> {
    let g = run.g();
    let name = run.tx(|st| {
        let Some(w) = st.waits.get(code).cloned() else {
            return refuse(format!("没有等待中的决定 {code}（可能已经处理过）"));
        };
        if !w.actions.iter().any(|a| a == d.action) {
            return refuse(format!(
                "这里只能 {}",
                w.actions
                    .iter()
                    .map(|a| word(a))
                    .collect::<Vec<_>>()
                    .join(" / ")
            ));
        }
        let (key, item, node) = (w.node.as_str(), w.item.as_deref(), &g.nodes[&w.node]);
        let said = d.text.trim();
        if matches!(d.action, "reject" | "answer") && said.is_empty() {
            return refuse("请写明原因或答复内容");
        }
        let routes = d.route.clone().map(|r| vec![r]).unwrap_or(w.routes.clone());
        if d.action == "approve" && item.is_none() {
            // 先试算，分支没选就别把这次等待消费掉
            sched::route(g, key, &routes, &|n| work::read_artifact(run, st, n))?;
        }
        if d.action == "approve" && w.kind == "script_question" {
            let ctx = ctx_of(run, node, item_value(run, key, item)?)?;
            let bad = work::check_outputs(run, node, &ctx, None)?;
            if !bad.is_empty() {
                return refuse(format!(
                    "这一步的产物还没有，批准了后面也用不了：{}。请答复它的问题",
                    bad.join("；")
                ));
            }
        }
        st.waits.shift_remove(code);
        st.event(
            "human.decided",
            json!({"node": key, "item": item, "action": d.action, "text": said, "via": d.via}),
        );
        if w.kind == ASIDE {
            if d.action == "stop" {
                st.waits.retain(|_, w| w.kind != ASIDE);
                st.settled.clear();
                fail(st, key, format!("用户终止：{said}"));
            } else {
                st.settled.push(Settled {
                    node: key.into(),
                    item: item.unwrap_or_default().into(),
                    ask: w.reason.clone(),
                    answer: (d.action == "answer").then(|| said.to_string()),
                });
            }
            st.status = Status::Running;
            return Ok(node.name.clone());
        }
        match d.action {
            "approve" => {
                let who = if d.via == "agent" {
                    "用户批准（Agent 转述）"
                } else {
                    "用户批准"
                };
                let note = if said.is_empty() {
                    who.to_string()
                } else {
                    format!("{who}：{said}")
                };
                let own: Proofs = node
                    .by(By::Human)
                    .map(|c| (c.id.clone(), true, By::Human, note.clone()))
                    .collect();
                prove(st, key.into(), code, own);
                drop_held(st, key);
                if w.kind == "rework_limit" {
                    st.nodes[key].left = w.issues.iter().map(|i| i.title.clone()).collect();
                }
                if item.is_none() {
                    finish_ok(run, st, key, routes, note);
                } else {
                    let s = st.slot(key, item);
                    (s.status, s.summary, s.routes) = (Status::Ok, Some(note), routes);
                    s.back.clear();
                    settle_items(run, st, key);
                }
            }
            "reject" => {
                let t = d.target.as_ref().and_then(|t| {
                    node.reject_to
                        .iter()
                        .find(|x| *x == t || x.rsplit('/').next() == Some(t))
                });
                let t = t
                    .or(g.earliest(node.reject_to.iter()))
                    .unwrap_or(&node.reject_to[0])
                    .clone();
                rework(
                    run,
                    st,
                    &[key],
                    &t,
                    vec![Issue::new(said, "")],
                    true,
                    Some("用户打回"),
                )?;
            }
            "continue" => {
                let mut v = w.issues.clone();
                if !said.is_empty() {
                    v.push(Issue::new("用户补充", said));
                }
                let by = match st.nodes[key].held {
                    Some(_) => gathered(g, st).0,
                    None => vec![key.to_string()],
                };
                rework(
                    run,
                    st,
                    &by.iter().map(String::as_str).collect::<Vec<_>>(),
                    w.target.as_deref().unwrap_or_default(),
                    v,
                    true,
                    None,
                )?;
            }
            "answer" | "retry" => {
                let s = st.slot(key, item);
                if !said.is_empty() {
                    s.answer = Some(
                        s.answer
                            .take()
                            .map_or(said.into(), |a| format!("{a}\n\n{said}")),
                    );
                }
                s.tries = 0;
                if item.is_none() {
                    sched::reset(g, st, &HashSet::from([key.to_string()]));
                } else {
                    s.status = Status::Pending;
                    st.nodes[key].status = Status::Running;
                }
            }
            _ => {
                let why = if said.is_empty() {
                    "用户终止".into()
                } else {
                    format!("用户终止：{said}")
                };
                drop_held(st, key);
                if item.is_none() {
                    fail(st, key, why);
                } else {
                    let s = st.slot(key, item);
                    (s.status, s.error) = (Status::Failed, Some(why));
                    settle_items(run, st, key);
                }
            }
        }
        st.status = Status::Running;
        Ok(node.name.clone())
    })?;
    Ok(format!("已记录：{name} → {}", word(d.action)))
}

/// 从某个节点重跑：它和下游都重来。
pub fn retry(run: &Run, key: &str) -> Result<String> {
    let g = run.g();
    run.tx(|st| {
        if !g.real().any(|k| k == key) {
            return refuse(format!("没有节点 {key}"));
        }
        if sched::join(g, st, key) != Some(true) {
            return refuse(format!("{key} 的上游还没跑完，不能从它开始"));
        }
        let mut keys = g.descendants(key);
        keys.insert(key.into());
        void(st, &keys);
        st.waits.retain(|_, w| !keys.contains(&w.node));
        st.settled.retain(|s| !keys.contains(&s.node));
        sched::reset(g, st, &keys);
        for k in &keys {
            let n = &mut st.nodes[k];
            *n = Slot {
                reworks: n.reworks,
                past: std::mem::take(&mut n.past),
                feedback: n.feedback.take(),
                answer: n.answer.take(),
                ..Slot::default()
            };
        }
        (st.status, st.engine_error) = (Status::Running, None);
        st.event("run.retry", json!({"node": key}));
        Ok(())
    })?;
    driver::spawn(run)?;
    Ok(format!("从 {key} 重跑"))
}

pub fn stop(run: &Run) -> Result<String> {
    run.tx(|st| {
        st.status = Status::Stopped;
        let own = run.meta.agent_cmd.is_some();
        let live: Vec<String> = st
            .tasks
            .iter()
            .filter(|(_, t)| t.open && (t.kind != "agent" || own))
            .map(|(k, _)| k.clone())
            .collect();
        for tid in live {
            interrupt(run, st, &tid);
            st.event("task.killed", json!({"task": tid}));
        }
        st.event("run.stopped", json!({}));
        Ok(())
    })?;
    Ok(format!("已停止。继续用 {}", cmd(&["resume", &run.path()])))
}

/// 停掉任务的进程并作废，节点放回待执行（恢复后重跑，不算失败）。
pub fn interrupt(run: &Run, st: &mut State, tid: &str) {
    let t = &mut st.tasks[tid];
    (t.open, t.void) = (false, true);
    if let (Some(p), Some(m)) = (t.pid, &t.mark) {
        if !m.is_empty() && &work::pid_mark(p) == m {
            work::kill(p);
        }
    }
    let (key, item) = (t.node.clone(), t.item.clone());
    match item {
        None => sched::reset(run.g(), st, &HashSet::from([key])),
        Some(i) => st.slot(&key, Some(&i)).status = Status::Pending,
    }
}

pub fn resume(run: &Run) -> Result<String> {
    run.tx(|st| {
        if st.status != Status::Stopped {
            return refuse("没有停止，不需要恢复");
        }
        st.status = Status::Running;
        st.event("run.resumed", json!({}));
        Ok(())
    })?;
    driver::spawn(run)?;
    Ok("已恢复".into())
}

pub fn result(run: &Run, st: &State) -> Value {
    let g = run.g();
    let names: Vec<&String> = if g.top.outputs.is_empty() {
        st.artifacts.keys().collect()
    } else {
        g.top.outputs.iter().collect()
    };
    let outs: Map<String, Value> = names
        .iter()
        .filter_map(|n| {
            Some((
                (*n).clone(),
                json!(run.work().join(&st.artifacts.get(*n)?.path)),
            ))
        })
        .collect();
    let failed: Map<String, Value> = st
        .nodes
        .iter()
        .filter(|(_, n)| n.status == Status::Failed)
        .map(|(k, n)| (k.clone(), json!(n.error)))
        .collect();
    json!({"run": run.id(), "status": st.status, "outputs": outs, "failed": failed, "accept": st.accept})
}

pub const WORDS: &[(&str, &str)] = &[
    ("approve", "批准"),
    ("reject", "打回"),
    ("continue", "继续"),
    ("answer", "答复"),
    ("retry", "重试"),
    ("stop", "终止"),
];

pub fn word(a: &str) -> &str {
    WORDS.iter().find(|(k, _)| *k == a).map_or(a, |(_, w)| w)
}

pub fn graph_name(g: &Graph) -> &str {
    if g.top.name.is_empty() {
        "流程"
    } else {
        &g.top.name
    }
}
