//! 一次运行的落盘：冻结的图、状态快照、只追加的事件流水、任务书、产物存档。

use crate::error::{Error, Result, refuse};
use crate::spec::{By, Graph};
use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

pub const DIR: &str = ".flowmap";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Pending,
    Running,
    Waiting,
    Ok,
    Failed,
    Skipped,
    Stopped,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Running => "running",
            Status::Waiting => "waiting",
            Status::Ok => "ok",
            Status::Failed => "failed",
            Status::Skipped => "skipped",
            Status::Stopped => "stopped",
        }
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde 要求传引用")]
fn none(n: &u32) -> bool {
    *n == 0
}

/// 一个问题：打回时带给返工的人。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Issue {
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// 对应哪条验收标准
    #[serde(skip_serializing_if = "Option::is_none")]
    pub criterion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Issue {
    pub fn new(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Issue {
            title: title.into(),
            detail: detail.into(),
            ..Self::default()
        }
    }

    /// 说的是不是同一件事：同一条标准、同一项；没有对应标准的看标题。
    pub fn same(&self, o: &Issue) -> bool {
        self.item == o.item
            && match (&self.criterion, &o.criterion) {
                (Some(a), Some(b)) => a == b,
                _ => self.title == o.title,
            }
    }

    pub fn line(&self) -> String {
        if self.detail.is_empty() {
            format!("- {}", self.title)
        } else {
            format!("- {}：{}", self.title, self.detail)
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Feedback {
    pub by: String,
    /// 是哪个节点打回的，几项检查一起打回时用空格隔开；用户打回时是人工验收那一步
    #[serde(default)]
    pub from: String,
    pub issues: Vec<Issue>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Held {
    pub target: String,
    pub issues: Vec<Issue>,
}

/// 先放在一边的一项，用户已经答复了，还没接着做。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settled {
    pub node: String,
    pub item: String,
    pub ask: String,
    /// 没有就是“照现在做的往下走”
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

/// 一个节点（或逐项展开后的一项）的状态。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Slot {
    pub status: Status,
    pub reworks: u32,
    pub tries: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<Feedback>,
    /// 历次被打回的原因，最近的在最后。返工时一起交代，免得改好一条又弄坏一条
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub past: Vec<Feedback>,
    /// 上一个任务没做成的原因，写进下一个的任务书
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub back: Vec<Issue>,
    /// 写了 `gather` 的检查没通过：先记在这里，等连着的几项都查完一起打回
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<Held>,
    /// 通过了但还有没解决的事，走到人那里和走完时都要说
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<String>,
    /// 前面的步骤对这一项有疑问，还没轮到它做（`status` 是 `waiting`，但等的不是它自己的问题）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub parked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<IndexMap<String, Slot>>,
}

#[expect(clippy::struct_excessive_bools, reason = "字段和落盘的 JSON 一一对应")]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub node: String,
    pub item: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub open: bool,
    pub issued: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<f64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub void: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handed: Option<String>,
    /// 真有人接手了：看见子 Agent 起来，或者它交过卷。打印过提示词不算，那段输出可能没人看到
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub taken: bool,
    /// 作废以后，已经请主会话把做它的子 Agent 停掉了
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub recalled: bool,
    /// 领了任务、没交卷就结束的子 Agent 有几个
    #[serde(skip_serializing_if = "none")]
    pub dropped: u32,
    pub rejects: u32,
    /// 最近一次交卷被退回的原因
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wait {
    pub node: String,
    pub item: Option<String>,
    pub kind: String,
    pub reason: String,
    pub actions: Vec<String>,
    pub since: String,
    pub show: Vec<String>,
    pub routes: Vec<String>,
    pub target: Option<String>,
    pub issues: Vec<Issue>,
    pub shown: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Artifact {
    pub path: String,
    pub node: String,
    pub task: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<String>,
}

/// 一条标准的验收结果。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proof {
    pub ok: bool,
    pub by: By,
    pub evidence: String,
    pub task: String,
    pub at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub status: Status,
    pub nodes: IndexMap<String, Slot>,
    pub edges: IndexMap<String, Option<bool>>,
    pub tasks: IndexMap<String, Task>,
    pub waits: IndexMap<String, Wait>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<Settled>,
    pub artifacts: IndexMap<String, Artifact>,
    /// 节点（或 `节点[项]`）→ 标准 id → 结果
    pub accept: IndexMap<String, IndexMap<String, Proof>>,
    pub count: IndexMap<String, u32>,
    pub notices: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_error: Option<String>,
    pub seq: u64,
    #[serde(skip)]
    pub ev: Vec<Value>,
}

impl Default for State {
    fn default() -> Self {
        State {
            status: Status::Running,
            nodes: IndexMap::new(),
            edges: IndexMap::new(),
            tasks: IndexMap::new(),
            waits: IndexMap::new(),
            settled: vec![],
            artifacts: IndexMap::new(),
            accept: IndexMap::new(),
            count: IndexMap::new(),
            notices: vec![],
            engine_error: None,
            seq: 0,
            ev: vec![],
        }
    }
}

impl State {
    pub fn slot(&mut self, key: &str, item: Option<&str>) -> &mut Slot {
        let n = &mut self.nodes[key];
        match item {
            Some(i) => n
                .items
                .as_mut()
                .and_then(|m| m.get_mut(i))
                .expect("逐项状态存在"),
            None => n,
        }
    }

    pub fn event(&mut self, name: &str, data: Value) {
        let mut o = Map::from_iter([("at".into(), json!(now())), ("event".into(), json!(name))]);
        if let Value::Object(d) = data {
            o.extend(
                d.into_iter()
                    .filter(|(_, v)| !(v.is_null() || v == "" || v == &json!([]))),
            );
        }
        self.ev.push(Value::Object(o));
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub graph: Graph,
    pub sha: String,
    pub map: String,
    pub workspace: PathBuf,
    pub inputs: Value,
    pub created: String,
    #[serde(default)]
    pub agent_cmd: Option<String>,
    #[serde(default)]
    pub session: Option<String>,
}

pub fn now() -> String {
    jiff::ZonedDateTime::now()
        .strftime("%Y-%m-%dT%H:%M:%S%z")
        .to_string()
}

pub fn epoch() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

pub fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

static ODD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w.\-]+").unwrap());

pub fn slug(s: &str) -> String {
    ODD.replace_all(s, "-").trim_matches('-').to_string()
}

/// 任务的目录名。逐项展开的键里可能有任何字符，换掉过字符的补一段哈希，免得两项撞到一起。
pub fn task_slug(tid: &str) -> String {
    let s = slug(tid);
    match tid.split_once('[').and_then(|(_, r)| r.rsplit_once(']')) {
        Some((item, _)) if slug(item) != item => format!("{s}-{}", &sha(tid.as_bytes())[..6]),
        _ => s,
    }
}

/// 原子写：断电或被杀时，要么是旧内容，要么是新内容。
pub fn write(path: &Path, text: &str) -> Result<()> {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn dump(v: &impl Serialize) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

pub fn lock(path: &Path, wait: bool) -> Result<Option<File>> {
    let f = OpenOptions::new().create(true).append(true).open(path)?;
    let op = libc::LOCK_EX | if wait { 0 } else { libc::LOCK_NB };
    loop {
        // SAFETY: fd 在 f 存活期间有效
        if unsafe { libc::flock(f.as_raw_fd(), op) } == 0 {
            return Ok(Some(f));
        }
        let e = std::io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINTR) => {}
            Some(libc::EWOULDBLOCK) if !wait => return Ok(None),
            _ => return Err(e.into()),
        }
    }
}

pub struct Run {
    pub dir: PathBuf,
    pub meta: Meta,
}

impl Run {
    pub fn open(d: &Path) -> Result<Run> {
        let dir = d
            .canonicalize()
            .map_err(|_| Error::Refused(format!("没有这次运行：{}", d.display())))?;
        let text = fs::read_to_string(dir.join("run.json")).map_err(|_| {
            Error::Refused(format!("{} 不是一次运行（没有 run.json）", dir.display()))
        })?;
        Ok(Run {
            meta: serde_json::from_str(&text)?,
            dir,
        })
    }

    /// 流程文件所在的目录：流程带着自己的脚本时，脚本步骤靠它找到它们。
    pub fn flow_dir(&self) -> String {
        Path::new(&self.meta.map)
            .parent()
            .unwrap_or(Path::new("."))
            .display()
            .to_string()
    }

    pub fn create(d: &Path, meta: &Meta, st: &State) -> Result<Run> {
        fs::create_dir_all(d.parent().unwrap_or(d))?;
        fs::create_dir(d)?;
        write(&d.join("state.json"), &dump(st))?;
        write(&d.join("run.json"), &dump(meta))?;
        Run::open(d)
    }

    pub fn g(&self) -> &Graph {
        &self.meta.graph
    }

    pub fn work(&self) -> &Path {
        &self.meta.workspace
    }

    pub fn id(&self) -> String {
        self.dir
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// 归哪个会话管：最近一次运行 `start` 或 `next` 的那个。换了会话接着做，hook 也跟着换过去。
    pub fn session(&self) -> Option<String> {
        fs::read_to_string(self.dir.join("session"))
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| self.meta.session.clone())
    }

    /// 带着流程走的那个 Agent。子 Agent 也可以自己开一条流程带着走，所以不能只看是不是子 Agent。
    pub fn leader(&self) -> Option<String> {
        fs::read_to_string(self.dir.join("leader")).ok()
    }

    pub fn lead(&self, thread: &str) -> Result<()> {
        write(&self.dir.join("leader"), thread)
    }

    pub fn bind(&self, session: &str) -> Result<()> {
        if self.session().as_deref() == Some(session) {
            return Ok(());
        }
        write(&self.dir.join("session"), session)
    }

    pub fn path(&self) -> String {
        self.dir.display().to_string()
    }

    pub fn state(&self) -> Result<State> {
        Ok(serde_json::from_str(&fs::read_to_string(
            self.dir.join("state.json"),
        )?)?)
    }

    /// 独占修改状态。`f` 返回错误则一个字都不写。
    pub fn tx<T>(&self, f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
        let _lk = lock(&self.dir.join("state.lock"), true)?;
        let mut st = self.state()?;
        let r = f(&mut st)?;
        let ev = std::mem::take(&mut st.ev);
        if !ev.is_empty() {
            st.seq += ev.len() as u64;
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.dir.join("events.jsonl"))?;
            file.write_all(
                ev.iter()
                    .map(|e| format!("{e}\n"))
                    .collect::<String>()
                    .as_bytes(),
            )?;
        }
        write(&self.dir.join("state.json"), &dump(&st))?;
        Ok(r)
    }

    pub fn events(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.dir.join("events.jsonl")).unwrap_or_default();
        text.lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    pub fn task_dir(&self, tid: &str) -> PathBuf {
        self.dir.join("tasks").join(task_slug(tid))
    }
}

/// 运行放在哪：`$FLOWMAP_HOME`，否则当前目录往上第一个已有的 `.flowmap`，再否则 `./.flowmap`。
pub fn home(cwd: Option<&Path>) -> PathBuf {
    if let Some(h) = std::env::var_os("FLOWMAP_HOME").filter(|h| !h.is_empty()) {
        return PathBuf::from(h);
    }
    let cwd = cwd
        .map(Path::to_path_buf)
        .or(std::env::current_dir().ok())
        .unwrap_or_default();
    cwd.ancestors()
        .map(|p| p.join(DIR))
        .find(|p| p.is_dir())
        .unwrap_or(cwd.join(DIR))
}

pub fn find(r: &str) -> Result<Run> {
    let p = Path::new(r);
    if p.join("run.json").is_file() {
        Run::open(p)
    } else {
        Run::open(&home(None).join("runs").join(r))
    }
}

pub fn all_runs(cwd: Option<&Path>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(home(cwd).join("runs"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("run.json").is_file())
        .collect();
    v.sort_by_key(|p| {
        fs::metadata(p.join("run.json"))
            .and_then(|m| m.modified())
            .ok()
    });
    v
}

/// 不写运行名时：唯一在跑的那条；没有在跑的就取最近开始的一条。
pub fn latest() -> Result<Run> {
    let runs: Vec<Run> = all_runs(None)
        .iter()
        .filter_map(|d| Run::open(d).ok())
        .collect();
    let live: Vec<&Run> = runs
        .iter()
        .filter(|r| r.state().is_ok_and(|s| s.status == Status::Running))
        .collect();
    let one = match live[..] {
        [one] => Some(one),
        [] => runs.last(),
        _ => {
            let names: Vec<String> = live.iter().map(|r| r.id()).collect();
            return refuse(format!("有多条在跑，请写明是哪一次：{}", names.join("、")));
        }
    };
    match one {
        Some(r) => Run::open(&r.dir),
        None => refuse("这里还没有运行"),
    }
}
