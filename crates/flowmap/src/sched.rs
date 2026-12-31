//! 调度规则：纯函数，不碰文件、时间、进程。
//! 谁能跑、走哪条边、打回后哪些节点重来，全部在这里算，任何模型都不参与。

use crate::error::{Error, Result, refuse};
use crate::schema::same;
use crate::spec::Graph;
use crate::store::{Slot, State, Status};
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::HashSet;

/// 等待的一种：这一步做完了，只是其中一项有疑问。不挡住其余的项。
pub const ASIDE: &str = "aside";

pub fn init(g: &Graph) -> State {
    State {
        nodes: g
            .nodes
            .keys()
            .map(|k| (k.clone(), Slot::default()))
            .collect(),
        edges: g.edges.iter().map(|e| (e.id.clone(), None)).collect(),
        ..State::default()
    }
}

/// `Some(true)` 可以跑；`Some(false)` 永远满足不了（跳过）；`None` 还要等。
pub fn join(g: &Graph, st: &State, k: &str) -> Option<bool> {
    let d: Vec<Option<bool>> = g.into(k).map(|e| st.edges[&e.id]).collect();
    if d.is_empty() {
        return Some(true);
    }
    let open = d.contains(&None);
    if g.nodes[k].join.as_deref() == Some("any") {
        if d.iter().all(|x| *x == Some(false)) {
            return Some(false);
        }
        return (!open).then_some(true);
    }
    if d.contains(&Some(false)) {
        return Some(false);
    }
    (!open).then_some(true)
}

pub fn skip_dead(g: &Graph, st: &mut State) {
    loop {
        let dead: Vec<&String> = g
            .nodes
            .keys()
            .filter(|k| st.nodes[*k].status == Status::Pending && join(g, st, k) == Some(false))
            .collect();
        if dead.is_empty() {
            return;
        }
        for k in dead {
            st.nodes[k].status = Status::Skipped;
            g.out(k).for_each(|e| st.edges[&e.id] = Some(false));
        }
    }
}

/// 先放在一边等用户答复的：(哪一步提的, 哪一项)。答复了还没接着做的也算。
pub fn aside(st: &State) -> Vec<(&str, &str)> {
    let wait = st.waits.values().filter(|w| w.kind == ASIDE);
    wait.map(|w| (w.node.as_str(), w.item.as_deref().unwrap_or("")))
        .chain(st.settled.iter().map(|s| (s.node.as_str(), &*s.item)))
        .collect()
}

/// 该问先放着的那几项了：能往前走的都走完了。
pub fn idle(st: &State) -> bool {
    !st.nodes.values().any(|n| n.status == Status::Running)
}

/// 现在有没有要问用户的。先放着的几项不急，等别的都走不动了再一起问。
pub fn asking(st: &State) -> bool {
    st.waits.values().any(|w| w.kind != ASIDE || idle(st))
}

pub fn ready(g: &Graph, st: &State) -> Vec<String> {
    // 有几项先放着的时候，后面只有逐项做的步骤能先做别的项；整批一起做的要等
    let part: HashSet<String> = aside(st)
        .iter()
        .flat_map(|(k, _)| g.descendants(k))
        .collect();
    let split =
        |n: &crate::spec::Node| n.for_each.is_some() || matches!(&*n.kind, "enter" | "leave");
    // 有检查没通过、先记着的时候，后面只放同样写了 `gather` 的检查过去
    let held = st.nodes.iter().filter(|(_, n)| n.held.is_some());
    let shut: HashSet<String> = held.flat_map(|(k, _)| g.descendants(k)).collect();
    // 失败了的步骤，后面不能再走：对先放着的问题选了终止时，后面的路已经开了
    let lost = st.nodes.iter().filter(|(_, n)| n.status == Status::Failed);
    let dead: HashSet<String> = lost.flat_map(|(k, _)| g.descendants(k)).collect();
    g.nodes
        .iter()
        .filter(|(k, n)| {
            st.nodes[*k].status == Status::Pending
                && join(g, st, k) == Some(true)
                && (n.gather || !shut.contains(*k))
                && !dead.contains(*k)
                && (split(n) || !part.contains(*k))
        })
        .map(|(k, _)| k.clone())
        .collect()
}

/// 有记着的问题，而且能接着查的都查完了：该一起打回了。
pub fn due(g: &Graph, st: &State) -> bool {
    let on = |k: &String| g.nodes[k].gather;
    st.nodes.values().any(|n| n.held.is_some())
        && !ready(g, st).iter().any(on)
        && !st
            .nodes
            .iter()
            .any(|(k, n)| on(k) && matches!(n.status, Status::Running | Status::Waiting))
}

pub fn pointer<'a>(doc: &'a Value, ptr: &str) -> Option<&'a Value> {
    match ptr {
        "" | "/" => Some(doc),
        p if p.starts_with('/') => doc.pointer(p),
        p => doc.pointer(&format!("/{p}")),
    }
}

pub fn labels(g: &Graph, k: &str) -> Vec<String> {
    let mut v: Vec<String> = g
        .out(k)
        .filter_map(|e| e.when.as_ref()?.route.clone())
        .flatten()
        .collect();
    v.sort();
    v.dedup();
    v
}

/// 节点成功后给每条出边定去留。一条都没选中就报错。
pub fn route(
    g: &Graph,
    k: &str,
    routes: &[String],
    read: &dyn Fn(&str) -> Option<String>,
) -> Result<IndexMap<String, Option<bool>>> {
    let mut hit: HashSet<&str> = HashSet::new();
    for e in g.out(k) {
        let Some(w) = &e.when else { continue };
        if let Some(r) = &w.route {
            if r.iter().any(|x| routes.contains(x)) {
                hit.insert(&e.id);
            }
            continue;
        }
        let name = w.artifact.as_deref().unwrap_or("");
        let Some(raw) = read(name) else { continue };
        let doc: Value = serde_json::from_str(&raw)
            .map_err(|_| Error::Refused(format!("产物 {name} 不是合法 JSON，没法按它选分支")))?;
        if pointer(&doc, w.pointer.as_deref().unwrap_or("")).is_some_and(|v| same(v, &w.equals)) {
            hit.insert(&e.id);
        }
    }
    let d: IndexMap<String, Option<bool>> = g
        .out(k)
        .map(|e| {
            let on = if e.when.is_some() {
                hit.contains(e.id.as_str())
            } else {
                !e.default || hit.is_empty()
            };
            (e.id.clone(), Some(on))
        })
        .collect();
    if !d.is_empty() && !d.values().any(|x| *x == Some(true)) {
        return refuse(format!(
            "{k} 没有匹配的分支：可用标签 {:?}，给出的是 {routes:?}",
            labels(g, k)
        ));
    }
    Ok(d)
}

pub fn succeed(g: &Graph, st: &mut State, k: &str, d: IndexMap<String, Option<bool>>) {
    st.edges.extend(d);
    st.nodes[k].status = Status::Ok;
    skip_dead(g, st);
}

/// 打回时要重来的节点。`downstream`（缺省）：目标的全部下游，它们用过的旧产物已经作废；
/// `path`：只重来目标到打回人之间的，旁支保留。
pub fn plan_rework(g: &Graph, by: &str, target: &str) -> Result<HashSet<String>> {
    let to = &g.nodes[by].reject_to;
    if !to.iter().any(|t| t == target) {
        return refuse(format!("{by} 不能打回到 {target}，可选：{to:?}"));
    }
    let mut keys = g.descendants(target);
    if g.top.rework.as_deref() == Some("path") {
        let up = g.ancestors(by);
        keys.retain(|k| up.contains(k));
    }
    keys.extend([target.to_string(), by.to_string()]);
    Ok(keys)
}

pub fn exhausted(g: &Graph, st: &State, target: &str) -> bool {
    st.nodes[target].reworks >= g.cap(target)
}

/// 把节点放回待执行。
pub fn reset(g: &Graph, st: &mut State, keys: &HashSet<String>) {
    for k in g.nodes.keys().filter(|k| keys.contains(*k)) {
        st.nodes[k].status = Status::Pending;
        g.out(k).for_each(|e| st.edges[&e.id] = None);
    }
    loop {
        // 被跳过的节点，入边重新变成"未定"的也要放回来
        let back: Vec<&String> = g
            .nodes
            .keys()
            .filter(|k| {
                st.nodes[*k].status == Status::Skipped
                    && g.into(k).any(|e| st.edges[&e.id].is_none())
            })
            .collect();
        if back.is_empty() {
            return;
        }
        for k in back {
            st.nodes[k].status = Status::Pending;
            g.out(k).for_each(|e| st.edges[&e.id] = None);
        }
    }
}

pub fn verdict(g: &Graph, st: &State) -> Status {
    let has = |s: Status| st.nodes.values().any(|n| n.status == s);
    if has(Status::Running) || !ready(g, st).is_empty() || due(g, st) {
        Status::Running
    } else if has(Status::Waiting) {
        Status::Waiting
    } else if has(Status::Failed) {
        Status::Failed
    } else if !aside(st).is_empty() {
        Status::Waiting
    } else if has(Status::Pending) {
        Status::Failed
    } else if g
        .nodes
        .keys()
        .any(|k| g.out(k).next().is_none() && st.nodes[k].status == Status::Ok)
    {
        Status::Ok
    } else {
        Status::Failed
    }
}
