//! 流程图的读取、展开与检查。
//!
//! 一张图 = 节点 + 边。环节（`type: stage`）在加载时展开成一张平铺的图：`S` 是入口、`S/$end` 是出口，
//! 里面的节点叫 `S/<id>`，所以调度器只认识一层。环节的验收标准也在这里变成普通节点（`S/$check`、`S/$review`、
//! `S/$human`），调度器不需要知道"验收"这回事。前向边必须无环，回头改一律走 `rejectTo`。

use crate::error::{Error, Result};
use crate::schema;
use crate::store::slug;
use crate::tpl;
use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

pub const FORMAT: &str = "flowmap/v1";
pub const END: &str = "$end";
const MAX_REWORKS: u32 = 3;
static ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_\x{4e00}-\x{9fff}][\w.\-]*$").unwrap());
static SECRET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{\s*secret\.(\w+)\s*\}\}").unwrap());

const TOP: &[&str] = &[
    "$schema",
    "format",
    "id",
    "name",
    "description",
    "goal",
    "accept",
    "inputs",
    "outputs",
    "nodes",
    "edges",
    "rework",
    "resultEnv",
    "source",
];
const COMMON: &[&str] = &[
    "id",
    "type",
    "name",
    "desc",
    "join",
    "timeout",
    "retries",
    "rejectTo",
    "maxReworks",
    "gather",
    "outputs",
    "forEach",
    "accept",
];

fn fields(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "script" => &[
            "run", "shell", "env", "secrets", "onFail", "once", "unbound",
        ],
        "http" => &["request", "expect", "secrets", "once", "onFail"],
        "agent" => &[
            "prompt",
            "promptFile",
            "role",
            "roleFile",
            "reads",
            "writes",
            "readOnly",
            "tools",
            "verdict",
            "maxSubmits",
            "model",
            "inline",
        ],
        "human" => &["ask", "show", "notify"],
        "stage" => &["ref", "with", "goal", "nodes", "edges"],
        _ => return None,
    })
}

/// 一条标准由谁来验。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    /// 引擎亲自跑命令
    Check,
    /// 执行者自己核对，并逐条给出证据
    #[serde(rename = "self")]
    Own,
    /// 另起一个没参与实现的 Agent 逐条核对
    Review,
    /// 用户
    Human,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Criterion {
    pub id: String,
    pub text: String,
    pub by: By,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    /// 没达到时回到哪一步改（只有环节和整条流程的标准能写）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Output {
    pub name: String,
    pub path: String,
    pub required: Option<bool>,
    pub schema: Option<Value>,
    pub desc: Option<String>,
    pub allow_old: bool,
}

impl Output {
    pub fn must(&self) -> bool {
        self.required.unwrap_or(true)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForEach {
    pub items: String,
    #[serde(default = "three")]
    pub parallel: usize,
}
fn three() -> usize {
    3
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    #[serde(rename = "use")]
    pub usage: String,
    #[serde(default)]
    pub desc: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(clippy::struct_excessive_bools, reason = "字段和流程 JSON 一一对应")]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub desc: Option<String>,
    pub join: Option<String>,
    pub timeout: Option<f64>,
    pub retries: u32,
    pub reject_to: Vec<String>,
    pub max_reworks: Option<u32>,
    /// 没通过时先记着，等连着的几项检查都查完再一起打回
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gather: bool,
    pub outputs: Vec<Output>,
    pub for_each: Option<ForEach>,
    pub accept: Vec<Criterion>,
    // script / http
    pub run: Option<Value>,
    pub shell: Option<String>,
    pub env: IndexMap<String, Value>,
    pub secrets: Vec<String>,
    pub on_fail: Option<String>,
    pub once: Option<bool>,
    pub unbound: Option<String>,
    pub request: Option<Value>,
    pub expect: Vec<u16>,
    // agent
    pub prompt: Option<String>,
    pub role: Option<String>,
    pub reads: Option<Vec<String>>,
    pub writes: Option<Vec<String>>,
    pub read_only: bool,
    pub tools: Vec<Tool>,
    pub verdict: bool,
    pub max_submits: Option<u32>,
    pub model: Option<String>,
    pub inline: bool,
    // human
    pub ask: Option<String>,
    pub show: Vec<String>,
    pub notify: bool,
    // 展开时填的
    pub level: String,
    pub with: Vec<Value>,
    /// 由验收标准自动生成的节点
    pub auto: bool,
}

impl Node {
    pub fn by(&self, by: By) -> impl Iterator<Item = &Criterion> {
        self.accept.iter().filter(move |c| c.by == by)
    }

    /// 不能重复执行的步骤：写了 `once` 的，以及会改东西的 HTTP 请求。
    pub fn single(&self) -> bool {
        let body = |r: &Value| r.get("body").is_some();
        let get = self
            .request
            .as_ref()
            .and_then(|r| r.get("method"))
            .and_then(Value::as_str)
            .unwrap_or(if self.request.as_ref().is_some_and(body) {
                "POST"
            } else {
                "GET"
            });
        self.once
            .unwrap_or(self.kind == "http" && !get.eq_ignore_ascii_case("GET"))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct When {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub equals: Value,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Edge {
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Top {
    pub id: String,
    pub name: String,
    pub description: String,
    pub inputs: Option<Value>,
    pub outputs: Vec<String>,
    /// downstream（缺省）：打回后目标的全部下游重来；path：只重来目标到打回人之间的
    pub rework: Option<String>,
    pub result_env: Vec<String>,
    pub source: Option<String>,
}

/// 一个环节（空键 = 整条流程）的目标和验收标准，只用来写任务书、画图、出验收单。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stage {
    pub name: String,
    pub goal: Option<String>,
    pub accept: Vec<Criterion>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "Raw")]
pub struct Graph {
    pub top: Top,
    pub stages: IndexMap<String, Stage>,
    pub nodes: IndexMap<String, Node>,
    pub edges: Vec<Edge>,
    #[serde(skip)]
    outs: HashMap<String, Vec<usize>>,
    #[serde(skip)]
    ins: HashMap<String, Vec<usize>>,
}

#[derive(Deserialize)]
struct Raw {
    top: Top,
    stages: IndexMap<String, Stage>,
    nodes: IndexMap<String, Node>,
    edges: Vec<Edge>,
}

impl From<Raw> for Graph {
    fn from(r: Raw) -> Self {
        Graph::new(r.top, r.stages, r.nodes, r.edges)
    }
}

impl Graph {
    pub fn new(
        top: Top,
        stages: IndexMap<String, Stage>,
        nodes: IndexMap<String, Node>,
        edges: Vec<Edge>,
    ) -> Self {
        let (mut outs, mut ins): (HashMap<String, Vec<usize>>, HashMap<String, Vec<usize>>) =
            Default::default();
        for (i, e) in edges.iter().enumerate() {
            outs.entry(e.from.clone()).or_default().push(i);
            ins.entry(e.to.clone()).or_default().push(i);
        }
        Graph {
            top,
            stages,
            nodes,
            edges,
            outs,
            ins,
        }
    }

    pub fn out(&self, k: &str) -> impl Iterator<Item = &Edge> {
        self.outs
            .get(k)
            .into_iter()
            .flatten()
            .map(|i| &self.edges[*i])
    }

    pub fn into(&self, k: &str) -> impl Iterator<Item = &Edge> {
        self.ins
            .get(k)
            .into_iter()
            .flatten()
            .map(|i| &self.edges[*i])
    }

    pub fn descendants(&self, k: &str) -> HashSet<String> {
        let (mut seen, mut stack) = (HashSet::new(), vec![k.to_string()]);
        while let Some(x) = stack.pop() {
            for e in self.out(&x) {
                if seen.insert(e.to.clone()) {
                    stack.push(e.to.clone());
                }
            }
        }
        seen
    }

    pub fn ancestors(&self, k: &str) -> HashSet<String> {
        let (mut seen, mut stack) = (HashSet::new(), vec![k.to_string()]);
        while let Some(x) = stack.pop() {
            for e in self.into(&x) {
                if seen.insert(e.from.clone()) {
                    stack.push(e.from.clone());
                }
            }
        }
        seen
    }

    /// 会真正执行的节点（不含环节的入口、出口标记）。
    pub fn real(&self) -> impl Iterator<Item = &String> {
        self.nodes
            .iter()
            .filter(|(_, n)| n.kind != "enter" && n.kind != "leave")
            .map(|(k, _)| k)
    }

    pub fn cap(&self, k: &str) -> u32 {
        self.nodes[k].max_reworks.unwrap_or(MAX_REWORKS)
    }

    pub fn sha(&self) -> String {
        crate::store::sha(serde_json::to_string(self).unwrap_or_default().as_bytes())
    }

    /// 离入口更近的排前面；用来在几个返工目标里挑最靠上游的一个。
    pub fn earliest<'a>(&self, keys: impl Iterator<Item = &'a String>) -> Option<&'a String> {
        keys.min_by_key(|k| (self.ancestors(k).len(), self.nodes.get_index_of(*k)))
    }

    pub fn unbound(&self) -> Vec<(&String, &String)> {
        self.nodes
            .iter()
            .filter(|(_, n)| n.run.is_none())
            .filter_map(|(k, n)| n.unbound.as_ref().map(|u| (k, u)))
            .collect()
    }

    pub fn secrets(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for n in self.nodes.values() {
            out.extend(n.secrets.iter().cloned());
            if let Some(r) = &n.request {
                out.extend(
                    SECRET
                        .captures_iter(&r.to_string())
                        .map(|c| c[1].to_string()),
                );
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// 之后会有人拿着这些标准来验 `k` 的成果，没达到就打回给它：(谁来验, 标准)。
    /// 写进 `k` 的任务书，让它开工前就知道。
    pub fn judged_later(&self, k: &str) -> Vec<(&Node, &Criterion)> {
        let down = self.descendants(k);
        self.nodes
            .iter()
            // 不把关的步骤写 rejectTo，是说上游不成立时退回去，它自己的标准不拿来验别人
            .filter(|(_, n)| n.kind != "agent" || n.verdict)
            .filter(|(j, n)| down.contains(*j) && n.reject_to.iter().any(|t| t == k))
            .flat_map(|(_, n)| n.accept.iter().map(move |c| (n, c)))
            .filter(|(_, c)| c.fix.as_deref().is_none_or(|f| f == k))
            .collect()
    }
}

pub fn is_yaml(path: &Path) -> bool {
    path.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("yaml") || x.eq_ignore_ascii_case("yml"))
}

/// 读进来就是同一份数据：YAML 只是写法不同，后面的检查、展开、冻结都不区分。
pub fn parse(path: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(path)
        .map_err(|_| Error::Map(vec![format!("找不到流程文件 {}", path.display())]))?;
    let bad = |kind: &str, at: Option<(usize, usize)>, e: String| {
        let at = at.map_or(String::new(), |(l, c)| format!("第 {l} 行第 {c} 列，"));
        Error::Map(vec![format!("{} 不是合法 {kind}：{at}{e}", path.display())])
    };
    if is_yaml(path) {
        // 先读成 YAML 自己的值：重复的键在这里会报错，直接转 JSON 会悄悄留下后一个
        yaml_serde::from_str::<yaml_serde::Value>(&text)
            .and_then(yaml_serde::from_value)
            .map_err(|e| {
                let at = e.location().map(|l| (l.line(), l.column()));
                bad("YAML", at, e.to_string())
            })
    } else {
        serde_json::from_str(&text)
            .map_err(|e| bad("JSON", Some((e.line(), e.column())), e.to_string()))
    }
}

/// 换一种写法存：内容不变，`promptFile`、`ref` 这些引用也原样留着。
pub fn write_as(v: &Value, yaml: bool) -> Result<String> {
    if yaml {
        yaml_serde::to_string(v).map_err(|e| Error::Refused(format!("写不成 YAML：{e}")))
    } else {
        Ok(crate::store::dump(v) + "\n")
    }
}

fn read(path: &Path) -> Result<Map<String, Value>> {
    let v = parse(path)?;
    match v {
        Value::Object(o) if o.get("format").and_then(Value::as_str) == Some(FORMAT) => Ok(o),
        _ => Err(Error::Map(vec![format!(
            "{} 的 format 必须是 {FORMAT}",
            path.display()
        )])),
    }
}

/// 读取、展开、检查；有任何问题一次列全。
pub fn load(path: &Path) -> Result<Graph> {
    let path = path
        .canonicalize()
        .map_err(|_| Error::Map(vec![format!("找不到流程文件 {}", path.display())]))?;
    let m = read(&path)?;
    let mut x = Expand::default();
    x.level(
        &m,
        m.get("name"),
        path.parent().unwrap_or(Path::new("/")),
        "",
        &[],
        std::slice::from_ref(&path),
        None,
    );
    let mut head = m.clone();
    head.retain(|k, _| {
        !["nodes", "edges", "accept", "goal", "format", "$schema"].contains(&k.as_str())
    });
    let mut top: Top = serde_json::from_value(Value::Object(head)).unwrap_or_else(|e| {
        x.bad.push(format!("顶层字段类型不对：{e}"));
        Top::default()
    });
    if top.name.is_empty() {
        top.name.clone_from(&top.id);
    }
    if slug(&top.id).is_empty() {
        // 没写 id 时用文件名。文件名全是中文也行，但运行号要能直接写在命令行里
        let stem = path.file_name().map(|s| s.to_string_lossy());
        let stem = slug(
            stem.as_deref()
                .unwrap_or("")
                .split('.')
                .next()
                .unwrap_or(""),
        );
        top.id = if stem.is_empty() { "flow".into() } else { stem };
    }
    if top.name.is_empty() {
        top.name.clone_from(&top.id);
    }
    outward(&mut x.nodes);
    let g = Graph::new(top, x.stages, x.nodes, x.edges);
    if x.bad.is_empty() {
        x.bad = check(&g);
    }
    if x.bad.is_empty() {
        Ok(g)
    } else {
        Err(Error::Map(x.bad))
    }
}

/// 打回目标先在本环节里找，没有就往外一层找：环节里发现外面的结论不成立时，也退得回去。
fn outward(nodes: &mut IndexMap<String, Node>) {
    let find = |k: &str| {
        let mut parts: Vec<&str> = k.split('/').collect();
        let id = parts.pop()?;
        while !parts.is_empty() {
            parts.pop();
            let near = join(&parts.join("/"), id);
            if nodes.contains_key(&near) {
                return Some(near);
            }
        }
        None
    };
    let moved: HashMap<String, String> = nodes
        .values()
        .flat_map(|n| {
            let fix = n.accept.iter().filter_map(|c| c.fix.as_ref());
            n.reject_to.iter().chain(fix)
        })
        .filter(|t| !nodes.contains_key(*t))
        .filter_map(|t| Some((t.clone(), find(t)?)))
        .collect();
    for n in nodes.values_mut() {
        let fix = n.accept.iter_mut().filter_map(|c| c.fix.as_mut());
        for t in n.reject_to.iter_mut().chain(fix) {
            if let Some(x) = moved.get(t) {
                t.clone_from(x);
            }
        }
    }
}

#[derive(Default)]
struct Expand {
    stages: IndexMap<String, Stage>,
    nodes: IndexMap<String, Node>,
    edges: Vec<Edge>,
    bad: Vec<String>,
}

fn join(level: &str, id: &str) -> String {
    if level.is_empty() {
        id.into()
    } else {
        format!("{level}/{id}")
    }
}

impl Expand {
    /// 把标准写成统一的样子：一句话也行；写了 run 就由引擎跑，否则步骤默认自己举证、环节默认独立评审。
    fn criteria(&mut self, at: &str, raw: Vec<Value>, other: By) -> Vec<Criterion> {
        let mut out: Vec<Criterion> = vec![];
        for (i, v) in raw.into_iter().enumerate() {
            let mut o = match v {
                Value::String(s) => Map::from_iter([("text".to_string(), json!(s))]),
                Value::Object(o) => o,
                _ => {
                    self.bad.push(format!(
                        "{at}：第 {} 条验收标准要写成一句话或一个对象",
                        i + 1
                    ));
                    continue;
                }
            };
            let own = if o.contains_key("run") {
                By::Check
            } else {
                other
            };
            o.entry("id")
                .or_insert_with(|| json!(format!("a{}", i + 1)));
            o.entry("by").or_insert_with(|| json!(own));
            match serde_json::from_value::<Criterion>(Value::Object(o)) {
                Err(e) => self
                    .bad
                    .push(format!("{at}：第 {} 条验收标准不对：{e}", i + 1)),
                Ok(c) => {
                    if c.text.trim().is_empty() || !ID.is_match(&c.id) {
                        self.bad.push(format!(
                            "{at}：第 {} 条验收标准要有 text，id 只能用字母、数字、汉字",
                            i + 1
                        ));
                    }
                    if (c.by == By::Check) != c.run.is_some() {
                        self.bad.push(format!(
                            "{at}：标准「{}」写了 run 才由引擎验，由引擎验就要写 run",
                            c.text
                        ));
                    }
                    if out.iter().any(|x| x.id == c.id) {
                        self.bad.push(format!("{at}：验收标准的 id 重复 {}", c.id));
                    }
                    out.push(c);
                }
            }
        }
        out
    }

    /// 为一组标准生成验收节点，按 引擎 → 独立评审 → 用户 串起来。返回 (第一个, 最后一个)。
    #[allow(clippy::too_many_arguments)]
    fn gates(
        &mut self,
        prefix: &str,
        level: &str,
        what: &str,
        goal: Option<&str>,
        accept: &[Criterion],
        with: &[Value],
        step: Option<&str>,
    ) -> Option<(String, String)> {
        let mut chain: Vec<String> = vec![];
        for (by, tag, zh) in [
            (By::Check, "check", "检查"),
            (By::Review, "review", "独立评审"),
            (By::Human, "human", "人工验收"),
        ] {
            let mine: Vec<Criterion> = accept.iter().filter(|c| c.by == by).cloned().collect();
            if mine.is_empty() || (step.is_some() && by == By::Check) {
                continue;
            }
            let key = format!("{prefix}{tag}");
            let mut back: Vec<String> = vec![];
            for c in &mine {
                let t = step.map(String::from).or(c.fix.clone()).unwrap_or_default();
                if !t.is_empty() && !back.contains(&t) {
                    back.push(t);
                }
            }
            let goal = goal.map(|g| format!("\n\n目标：{g}")).unwrap_or_default();
            let n = Node {
                id: key.rsplit('/').next().unwrap_or(&key).into(),
                kind: match by {
                    By::Check => "check",
                    By::Human => "human",
                    _ => "agent",
                }
                .into(),
                name: format!("{what} · {zh}"),
                join: Some(if chain.is_empty() && step.is_none() { "any" } else { "all" }.into()),
                reject_to: back,
                accept: mine,
                level: level.into(),
                with: with.to_vec(),
                auto: true,
                prompt: (by == By::Review).then(|| {
                    format!("验收「{what}」的成果，判断它有没有达到下面每一条标准。{goal}\n\n每一条都自己动手核实：读成果、运行、构造边界情况。说明里写了做到不算证据；文件存在不等于内容是真的，也不等于已经接上能用。\n\n判没达到，要指得出对不上的是哪一句原文、哪条命令的输出。要靠推测才成立的，再查一步，查不实就不算；只是觉得可以更好的，写进 --summary。判错了，做的人会把对的也改掉。标准以外的问题，只有确实影响使用才提。")
                }),
                read_only: by == By::Review,
                verdict: by == By::Review,
                ask: (by == By::Human).then(|| format!("请验收「{what}」。{goal}")),
                ..Node::default()
            };
            self.nodes.insert(key.clone(), n);
            if let Some(p) = chain.last() {
                self.edges.push(Edge {
                    id: format!("{p}->{key}"),
                    from: p.clone(),
                    to: key.clone(),
                    ..Edge::default()
                });
            }
            chain.push(key);
        }
        Some((chain.first()?.clone(), chain.last()?.clone()))
    }

    /// 展开一层。返回 (没有入边的节点, 没有出边的节点)。
    #[allow(clippy::too_many_arguments)]
    fn level(
        &mut self,
        m: &Map<String, Value>,
        name: Option<&Value>,
        base: &Path,
        level: &str,
        with: &[Value],
        trail: &[PathBuf],
        outer: Option<&Map<String, Value>>,
    ) -> (Vec<String>, Vec<String>) {
        let name = name
            .or(m.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("流程")
            .to_string();
        let at = if level.is_empty() {
            name.clone()
        } else {
            level.to_string()
        };
        if outer.is_none_or(|o| !std::ptr::eq(o, m)) {
            self.bad.extend(
                m.keys()
                    .filter(|k| !TOP.contains(&k.as_str()))
                    .map(|k| format!("{at}：不认识的顶层字段 {k}（可以写：{}）", TOP.join("、"))),
            );
        }
        let raws: Vec<&Map<String, Value>> = m
            .get("nodes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .collect();
        if raws.is_empty() {
            self.bad.push(format!("{at}：没有节点"));
        }
        let mut enter: IndexMap<String, String> = IndexMap::new();
        let mut leave: HashMap<String, String> = HashMap::new();
        let mut gated: HashSet<String> = HashSet::new();
        for raw in raws {
            let mut n = raw.clone();
            let id = n
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let kind = n
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !ID.is_match(&id) {
                self.bad.push(format!("{at}：节点 id 不合法 {id:?}"));
                continue;
            }
            if enter.contains_key(&id) {
                self.bad.push(format!("{at}：节点 id 重复 {id}"));
                continue;
            }
            let key = join(level, &id);
            enter.insert(id.clone(), key.clone());
            leave.insert(id.clone(), key.clone());
            let Some(own) = fields(&kind) else {
                self.bad.push(format!(
                    "{key}：type 只能是 script/http/agent/human/stage，实际是 {kind:?}"
                ));
                continue;
            };
            self.bad.extend(
                n.keys()
                    .filter(|k| !COMMON.contains(&k.as_str()) && !own.contains(&k.as_str()))
                    .map(|k| {
                        format!(
                            "{key}：{kind} 节点不认识字段 {k}（可以写：{}）",
                            [own, COMMON].concat().join("、")
                        )
                    }),
            );
            let title = n
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&id)
                .to_string();
            if kind == "stage" {
                let (a, b) = self.stage(&n, &key, level, &title, base, with, trail);
                enter.insert(id.clone(), a);
                leave.insert(id, b);
                continue;
            }
            for (src, dst) in [("promptFile", "prompt"), ("roleFile", "role")] {
                if let Some(f) = n.remove(src) {
                    let f = base.join(f.as_str().unwrap_or(""));
                    match std::fs::read_to_string(&f) {
                        Ok(t) => drop(n.insert(dst.into(), json!(t))),
                        Err(_) => self
                            .bad
                            .push(format!("{key}：{src} 不存在 {}", f.display())),
                    }
                }
            }
            let accept = n
                .remove("accept")
                .map(|v| v.as_array().cloned().unwrap_or_else(|| vec![v]))
                .unwrap_or_default();
            let other = if n.get("verdict") == Some(&json!(true)) {
                By::Review
            } else {
                By::Own
            };
            let accept = self.criteria(&key, accept, other);
            let mut node: Node = match serde_json::from_value(Value::Object(n)) {
                Ok(x) => x,
                Err(e) => {
                    self.bad.push(format!("{key}：字段类型不对：{e}"));
                    continue;
                }
            };
            node.name.clone_from(&title);
            node.level = level.into();
            node.with = with.to_vec();
            node.reject_to = node.reject_to.iter().map(|t| join(level, t)).collect();
            if accept.iter().any(|c| c.fix.is_some()) && !node.verdict {
                self.bad.push(format!(
                    "{key}：步骤自己的标准没达到就是它自己改，不用写 fix"
                ));
            }
            let judge = node.verdict;
            node.accept.clone_from(&accept);
            for c in &mut node.accept {
                c.fix = c.fix.as_ref().map(|f| join(level, f));
            }
            // 把关节点自己就是评审；其余步骤的 review / human 标准放到它后面单独验
            let later: Vec<Criterion> = if judge { vec![] } else { accept };
            if !judge {
                node.accept.retain(|c| matches!(c.by, By::Check | By::Own));
            }
            if !matches!(node.kind.as_str(), "agent" | "script") && !node.accept.is_empty() {
                self.bad.push(format!(
                    "{key}：只有 agent 和 script 能写由引擎或自己验的标准"
                ));
            }
            self.nodes.insert(key.clone(), node);
            if let Some((a, b)) = self.gates(
                &format!("{key}~"),
                level,
                &title,
                None,
                &later,
                with,
                Some(&key),
            ) {
                self.edges.push(Edge {
                    id: format!("{key}->{a}"),
                    from: key,
                    to: a,
                    ..Edge::default()
                });
                leave.insert(id.clone(), b);
                gated.insert(id);
            }
        }
        let (mut has_in, mut has_out) = (HashSet::new(), HashSet::new());
        let wires: Vec<Value> = match m.get("edges") {
            Some(v) => v.as_array().cloned().unwrap_or_default(),
            // 不写连线就按写的顺序一步接一步；想同时做要明写 []
            None => enter
                .keys()
                .zip(enter.keys().skip(1))
                .map(|(a, b)| Value::String(format!("{a} -> {b}")))
                .collect(),
        };
        for (i, raw) in wires.iter().enumerate() {
            let parsed = match raw {
                Value::String(s) => match s.split_once("->") {
                    Some((a, b)) => Ok(Edge {
                        from: a.trim().into(),
                        to: b.trim().into(),
                        ..Edge::default()
                    }),
                    None => Ok(Edge {
                        from: s.clone(),
                        ..Edge::default()
                    }),
                },
                v => serde_json::from_value::<Edge>(v.clone()),
            };
            let mut e = match parsed {
                Ok(e) => e,
                Err(x) => {
                    self.bad
                        .push(format!("{at}：第 {} 条边写得不对：{x}", i + 1));
                    continue;
                }
            };
            let (Some(a), Some(b)) = (leave.get(&e.from), enter.get(&e.to)) else {
                self.bad
                    .push(format!("{at}：边 {} -> {} 指向不存在的节点", e.from, e.to));
                continue;
            };
            if gated.contains(&e.from) && e.when.as_ref().is_some_and(|w| w.route.is_some()) {
                self.bad.push(format!(
                    "{at}：{} 既要别人验收又要自己选分支；把它放进一个环节，标准写在环节上",
                    e.from
                ));
            }
            has_out.insert(e.from.clone());
            has_in.insert(e.to.clone());
            (e.id, e.from, e.to) = (format!("{a}->{b}~{i}"), a.clone(), b.clone());
            self.edges.push(e);
        }
        let starts = enter
            .iter()
            .filter(|(k, _)| !has_in.contains(*k))
            .map(|(_, v)| v.clone())
            .collect();
        let mut sinks: Vec<String> = enter
            .keys()
            .filter(|k| !has_out.contains(*k))
            .map(|k| leave[k].clone())
            .collect();

        // 这一层自己的目标和标准
        let mut raw = m
            .get("accept")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut goal = m.get("goal").and_then(Value::as_str).map(String::from);
        if let Some(o) = outer.filter(|o| !std::ptr::eq(*o, m)) {
            raw.extend(
                o.get("accept")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
            );
            goal = o
                .get("goal")
                .and_then(Value::as_str)
                .map(String::from)
                .or(goal);
        }
        let mut accept = self.criteria(&at, raw, By::Review);
        if accept.iter().any(|c| c.by == By::Own) {
            self.bad.push(format!(
                "{at}：环节的标准不能由执行者自己验（by: self），改成 review、human 或写 run"
            ));
        }
        let within = |k: &str| level.is_empty() || k.starts_with(&format!("{level}/"));
        let doers: Vec<String> = self
            .nodes
            .iter()
            .filter(|(k, n)| within(k) && n.kind == "agent" && !n.verdict && !n.read_only)
            .map(|(k, _)| k.clone())
            .collect();
        for c in &mut accept {
            c.fix = match (&c.fix, doers.as_slice()) {
                (Some(f), _) => Some(join(level, f)),
                (None, [one]) => Some(one.clone()),
                _ => {
                    self.bad.push(format!(
                        "{at}：标准「{}」没达到时回哪一步改？请写 fix（可选：{}）",
                        c.text,
                        doers.join("、")
                    ));
                    None
                }
            };
        }
        let prefix = if level.is_empty() {
            "$".to_string()
        } else {
            format!("{level}/$")
        };
        if let Some((a, b)) =
            self.gates(&prefix, level, &name, goal.as_deref(), &accept, with, None)
        {
            for s in &sinks {
                self.edges.push(Edge {
                    id: format!("{s}->{a}"),
                    from: s.clone(),
                    to: a.clone(),
                    ..Edge::default()
                });
            }
            sinks = vec![b];
        }
        self.stages
            .insert(level.into(), Stage { name, goal, accept });
        (starts, sinks)
    }

    #[allow(clippy::too_many_arguments)]
    fn stage(
        &mut self,
        n: &Map<String, Value>,
        key: &str,
        level: &str,
        title: &str,
        base: &Path,
        with: &[Value],
        trail: &[PathBuf],
    ) -> (String, String) {
        let end = format!("{key}/{END}");
        let mark = |kind: &str, name: String, level: &str, join: Option<String>| Node {
            id: if kind == "enter" {
                key.rsplit('/').next().unwrap_or(key).into()
            } else {
                END.into()
            },
            kind: kind.into(),
            name,
            level: level.into(),
            join,
            ..Node::default()
        };
        let j = n.get("join").and_then(Value::as_str).map(String::from);
        self.nodes
            .insert(key.into(), mark("enter", title.into(), level, j));
        for k in [
            "rejectTo",
            "maxReworks",
            "gather",
            "outputs",
            "forEach",
            "timeout",
            "retries",
        ] {
            if n.contains_key(k) {
                self.bad
                    .push(format!("{key}：环节不能写 {k}，写到里面的节点上"));
            }
        }
        let mut with = with.to_vec();
        with.extend(n.get("with").cloned());
        let out = match n.get("ref").and_then(Value::as_str) {
            None => self.level(n, Some(&json!(title)), base, key, &with, trail, Some(n)),
            Some(r) => {
                let f = base.join(r);
                let child = f.canonicalize().unwrap_or(f);
                if n.contains_key("nodes") {
                    self.bad.push(format!("{key}：ref 和 nodes 只能写一个"));
                }
                if trail.contains(&child) {
                    self.bad.push(format!("{key}：环节循环引用 {r}"));
                    return (key.into(), end);
                }
                match read(&child) {
                    Err(e) => {
                        if let Error::Map(p) = e {
                            self.bad
                                .extend(p.into_iter().map(|x| format!("{key}：{x}")));
                        }
                        return (key.into(), end);
                    }
                    Ok(sub) => {
                        let mut t = trail.to_vec();
                        t.push(child.clone());
                        self.level(
                            &sub,
                            Some(&json!(title)),
                            child.parent().unwrap_or(base),
                            key,
                            &with,
                            &t,
                            Some(n),
                        )
                    }
                }
            }
        };
        self.nodes.insert(
            end.clone(),
            mark("leave", format!("{title}（结束）"), key, Some("any".into())),
        );
        for s in out.0 {
            self.edges.push(Edge {
                id: format!("{key}->{s}"),
                from: key.into(),
                to: s,
                ..Edge::default()
            });
        }
        for s in out.1 {
            self.edges.push(Edge {
                id: format!("{s}->{end}"),
                from: s,
                to: end.clone(),
                ..Edge::default()
            });
        }
        (key.into(), end)
    }
}

fn ring(g: &Graph) -> Vec<String> {
    let mut deg: IndexMap<&String, usize> =
        g.nodes.keys().map(|k| (k, g.into(k).count())).collect();
    let mut q: Vec<&String> = deg
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(k, _)| *k)
        .collect();
    while let Some(k) = q.pop() {
        for e in g.out(k) {
            let d = &mut deg[&e.to];
            *d -= 1;
            if *d == 0 {
                q.push(&e.to);
            }
        }
    }
    deg.into_iter()
        .filter(|(_, d)| *d > 0)
        .map(|(k, _)| k.clone())
        .collect()
}

fn check(g: &Graph) -> Vec<String> {
    let mut bad = vec![];
    let r = ring(g);
    if !r.is_empty() {
        return vec![format!(
            "前向边成环（回头改请用 rejectTo）：{}",
            r[..r.len().min(8)].join("、")
        )];
    }
    if !matches!(g.top.rework.as_deref(), None | Some("downstream" | "path")) {
        bad.push("rework 只能是 downstream 或 path".into());
    }
    if let Some(s) = &g.top.inputs {
        bad.extend(schema::check(s, "inputs"));
    }
    let mut made: HashMap<&str, Vec<&String>> = HashMap::new();
    for (k, n) in &g.nodes {
        for o in &n.outputs {
            made.entry(&o.name).or_default().push(k);
        }
    }
    for (k, n) in &g.nodes {
        let up = g.ancestors(k);
        let made_above = |name: &str| {
            made.get(name)
                .is_some_and(|v| v.iter().any(|p| up.contains(*p)))
        };
        if !matches!(n.join.as_deref(), None | Some("all" | "any")) {
            bad.push(format!("{k}：join 只能是 all 或 any"));
        }
        for t in &n.reject_to {
            if !g.nodes.contains_key(t) {
                bad.push(format!("{k}：打回目标 {t} 不存在"));
            } else if !up.contains(t) {
                bad.push(format!("{k}：打回目标 {t} 不在它上游"));
            }
        }
        for o in &n.outputs {
            if o.name.is_empty() || o.path.is_empty() {
                bad.push(format!("{k}：outputs 每项都要有 name 和 path"));
            } else if Path::new(&o.path)
                .components()
                .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
            {
                bad.push(format!("{k}：产物路径必须在工作目录内 {}", o.path));
            }
            if let Some(s) = &o.schema {
                bad.extend(schema::check(s, &format!("{k} 产物 {} 的 schema", o.name)));
            }
        }
        for name in tpl::artifacts(&serde_json::to_string(n).unwrap_or_default()) {
            if !made_above(&name) {
                bad.push(format!("{k}：{{{{artifacts.{name}}}}} 没有上游节点产出"));
            }
        }
        match n.kind.as_str() {
            "script" => {
                if n.run.is_none() && n.unbound.is_none() {
                    bad.push(format!("{k}：script 节点要写 run"));
                }
                if !matches!(n.shell.as_deref(), None | Some("bash" | "python" | "node")) {
                    bad.push(format!("{k}：shell 只能是 bash、python 或 node"));
                }
            }
            "http"
                if n.request
                    .as_ref()
                    .and_then(|r| r.get("url"))
                    .and_then(Value::as_str)
                    .is_none() =>
            {
                bad.push(format!("{k}：http 节点要写 request.url"));
            }
            "agent" => {
                if n.prompt.as_deref().is_none_or(|p| p.trim().is_empty()) {
                    bad.push(format!("{k}：agent 节点要写 prompt 或 promptFile"));
                }
                let judged = g
                    .nodes
                    .get(&format!("{k}~review"))
                    .or(g.nodes.get(&format!("{k}~human")))
                    .is_some();
                if n.accept.is_empty() && !judged {
                    bad.push(format!(
                        "{k}：没有写验收标准（accept），引擎无从判断它做没做完"
                    ));
                }
                if n.verdict && n.reject_to.is_empty() {
                    bad.push(format!(
                        "{k}：把关节点要写 rejectTo，否则没达到时不知道打回给谁"
                    ));
                }
                if n.verdict && n.accept.iter().any(|c| matches!(c.by, By::Own | By::Human)) {
                    bad.push(format!(
                        "{k}：把关节点的标准只能由它自己（review）或引擎（run）来验"
                    ));
                }
                for c in n
                    .accept
                    .iter()
                    .filter(|c| c.fix.as_ref().is_some_and(|f| !n.reject_to.contains(f)))
                {
                    bad.push(format!("{k}：标准「{}」的 fix 不在 rejectTo 里", c.text));
                }
                for name in n.reads.iter().flatten().filter(|x| !made_above(x)) {
                    bad.push(format!("{k}：reads 里的 {name} 没有上游节点产出"));
                }
            }
            _ => {}
        }
        if !matches!(n.on_fail.as_deref(), None | Some("fail" | "rework")) {
            bad.push(format!("{k}：onFail 只能是 fail 或 rework"));
        }
        if n.gather && (n.reject_to.is_empty() || n.kind == "human") {
            bad.push(format!(
                "{k}：gather 是给检查用的，要同时写 rejectTo，人工步骤不能写"
            ));
        }
        if n.on_fail.as_deref() == Some("rework") && n.reject_to.is_empty() {
            bad.push(format!("{k}：onFail=rework 要同时写 rejectTo"));
        }
        if let Some(f) = &n.for_each {
            let name = f.items.split('#').next().unwrap_or("");
            if !matches!(n.kind.as_str(), "agent" | "script") {
                bad.push(format!("{k}：只有 agent / script 能用 forEach"));
            }
            if name != "inputs" && !made_above(name) {
                bad.push(format!("{k}：forEach 的列表 {name} 没有上游节点产出"));
            }
        }
        let mut seen: HashMap<&String, usize> = HashMap::new();
        for e in g.out(k) {
            match &e.when {
                None => {}
                Some(When {
                    route: Some(r),
                    artifact: None,
                    pointer: None,
                    equals: Value::Null,
                }) => {
                    for x in r {
                        *seen.entry(x).or_default() += 1;
                    }
                }
                Some(When {
                    route: None,
                    artifact: Some(a),
                    pointer: Some(_),
                    ..
                }) => {
                    if !made_above(a) && !n.outputs.iter().any(|o| &o.name == a) {
                        bad.push(format!("{k} -> {}：条件用的产物 {a} 没有节点产出", e.to));
                    }
                }
                _ => bad.push(format!(
                    "{k} -> {}：when 只能写 {{route:[…]}} 或 {{artifact, pointer, equals}}",
                    e.to
                )),
            }
        }
        bad.extend(
            seen.iter()
                .filter(|(_, n)| **n > 1)
                .map(|(x, _)| format!("{k}：路由标签 {x} 出现在多条边上")),
        );
    }
    bad.extend(
        g.top
            .outputs
            .iter()
            .filter(|n| !made.contains_key(n.as_str()))
            .map(|n| format!("outputs 里的 {n} 没有节点产出")),
    );
    bad
}

const VAGUE: &[&str] = &[
    "合理",
    "完善",
    "尽量",
    "高质量",
    "优雅",
    "适当",
    "良好",
    "友好",
    "符合要求",
    "没有问题",
    "符合规范",
    "properly",
    "high quality",
    "reasonable",
    "as needed",
    "user-friendly",
];

/// 怎么跑都会过的命令：写了等于没验。
static ALWAYS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(true|:|exit 0|echo\b[^|&;]*)\s*$|(\|\||;)\s*(true|:|exit 0)\s*$").unwrap()
});
static STEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*\d+[.、)）]").unwrap());
/// 一步里自证的标准、编号的动作超过这么多，就该拆开了。
const MANY: usize = 8;

/// 一个 agent 步骤本身写得清不清楚：做到哪、写到哪、一次是不是塞得太多。
fn lint_agent(k: &str, n: &Node, out: &mut Vec<String>) {
    if n.outputs.is_empty() && n.writes.is_none() && !n.read_only && !n.verdict {
        out.push(format!(
            "{k} 没写会产出什么（outputs）、能改哪里（writes），引擎没法核对它改了什么"
        ));
    }
    if n.accept.iter().filter(|c| c.by == By::Own).count() > MANY
        || STEP.find_iter(n.prompt.as_deref().unwrap_or("")).count() > MANY
    {
        out.push(format!(
            "{k} 一步里装了太多事，容易漏。拆成几步，或把能用命令判断的标准写成 run"
        ));
    }
    if n.for_each.as_ref().is_some_and(|f| f.parallel > 1) {
        let own = |p: &String| p.contains("{{item") || p.contains("{{ item");
        if n.outputs.iter().any(|o| !own(&o.path)) {
            out.push(format!(
                "{k} 的几项会写同一个文件，后写的盖掉先写的。在产物路径里带上 {{{{item.key}}}}"
            ));
        }
        if !n.read_only && !n.writes.as_ref().is_some_and(|w| w.iter().all(own)) {
            out.push(format!(
                "{k} 有几项同时在做，但能改的路径没有按项分开，可能互相覆盖。在 writes 里带上 {{{{item.key}}}}，或写 parallel: 1"
            ));
        }
    }
}

/// 不算错、但多半不划算或有风险的写法：想清楚了可以留着，所以 `--strict` 不管它。
pub fn notes(g: &Graph) -> Vec<String> {
    let names = |f: &dyn Fn(&str, &Node) -> bool| {
        let hit = g.nodes.iter().filter(|(k, n)| f(k, n));
        hit.map(|(k, _)| k.as_str()).collect::<Vec<_>>().join("、")
    };
    let mut out = vec![];
    let each = names(&|_, n| n.kind == "agent" && n.for_each.is_some());
    if !each.is_empty() {
        out.push(format!(
            "{each} 每一项都另起一个子 Agent：每个都要从头读一遍材料，还会各判各的。这一批一个 Agent 装得下，就去掉 forEach，让它整批做；一项就能占满一个 Agent、或者几项不能互相看见，才逐项派"
        ));
    }
    let asked = |k: &str| {
        let up = g.ancestors(k);
        up.iter()
            .any(|k| g.nodes[k].kind == "human" && !g.nodes[k].notify)
    };
    let blind = names(&|k, n| n.single() && !asked(k));
    if !blind.is_empty() {
        out.push(format!(
            "{blind} 做了就撤不回来，前面却没有等人同意的步骤。花钱、发布、发消息这类，前面加一个 human"
        ));
    }
    out
}

/// 不影响运行、但会让验收落空的写法。
pub fn lint(g: &Graph) -> Vec<String> {
    let mut out = vec![];
    if g.stages.get("").is_none_or(|s| s.goal.is_none()) {
        out.push("没有写整条流程的目标（goal），每一步都不知道自己在为什么服务".into());
    }
    if g.top.description.trim().is_empty() {
        out.push("没有写说明（description），流程多了以后 Agent 不知道什么时候用它".into());
    }
    if let Some(s) = &g.top.inputs {
        let named = s["properties"].as_object().into_iter().flatten();
        for (k, _) in named.filter(|(_, p)| p["description"].as_str().is_none()) {
            out.push(format!(
                "输入 {k} 没有说明（description），Agent 不知道该向用户问什么"
            ));
        }
    }
    for (k, s) in &g.stages {
        let at = if k.is_empty() {
            "整条流程"
        } else {
            k.as_str()
        };
        let within = |x: &String| k.is_empty() || x == k || x.starts_with(&format!("{k}/"));
        // 全是脚本的环节结果是算出来的；里面有步骤能把活退回来的，也有人管
        let inside = || g.nodes.iter().filter(|(x, _)| within(x));
        let covered = !k.is_empty()
            && (inside().all(|(_, n)| n.kind != "agent")
                || inside().any(|(_, n)| n.reject_to.iter().any(&within)));
        if s.accept.is_empty()
            && !covered
            && !g
                .stages
                .iter()
                .any(|(x, s)| within(x) && !s.accept.is_empty())
        {
            out.push(format!(
                "{at} 没有写环节验收标准（accept），只能靠里面每一步各自过关"
            ));
        }
    }
    for (k, n) in &g.nodes {
        if n.kind == "agent" && !n.auto {
            lint_agent(k, n, &mut out);
        }
        for c in &n.accept {
            if c.run.as_ref().is_some_and(|r| ALWAYS.is_match(r)) {
                out.push(format!(
                    "{k} 的标准「{}」跑的命令怎样都会通过，等于没验",
                    c.text
                ));
            }
            if let Some(w) = VAGUE
                .iter()
                .find(|w| c.run.is_none() && c.text.contains(*w))
            {
                out.push(format!(
                    "{k} 的标准「{}」里“{w}”没法核对，换成能看出是或否的说法",
                    c.text
                ));
            }
        }
        // 后面有人能把它打回，就不算没人管
        if n.kind == "agent"
            && !n.auto
            && !n.verdict
            && n.accept.iter().all(|c| c.by == By::Own)
            && !g.nodes.values().any(|x| x.reject_to.contains(k))
        {
            out.push(format!("{k} 的标准全靠它自己说，没有命令、评审或用户来验"));
        }
    }
    out
}
