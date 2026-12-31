//! 把技能说明和 hook 装进 Agent。可以重复运行；只动自己的那几条，别的配置原样留着。

use crate::engine::{on_path, quote};
use crate::error::{Error, Result, refuse};
use crate::store::{dump, write};
use clap::ValueEnum;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// 技能的名字就要说清是干什么的：有的宿主（Codex 0.176 起）只把名字给模型看，不给说明。
const SKILLS: [(&str, &str); 2] = [
    ("run-flowmap-workflow", include_str!("text/SKILL.md")),
    ("create-flowmap-workflow", include_str!("text/create.md")),
];
/// 0.1.0 用过的名字，装新的、卸载时顺手清掉。
const OLD: &str = "agent-flowmap";
static OURS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"flowmap['"]?\s+(hook\s+\w+|statusline)\b"#).unwrap());

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Agent {
    Claude,
    Codex,
    Cursor,
    Antigravity,
    /// 其他认 .agents/skills 的 Agent（Kimi Code、OpenCode、Gemini CLI 等）：只装技能说明
    Other,
}

pub const ALL: [Agent; 5] = [
    Agent::Claude,
    Agent::Codex,
    Agent::Cursor,
    Agent::Antigravity,
    Agent::Other,
];

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Cursor => "Cursor",
            Agent::Antigravity => "Antigravity",
            Agent::Other => "其他（.agents/skills）",
        }
    }
}

/// 装到哪：一个项目，或者这台机器上的所有项目。
#[derive(Clone, Debug)]
pub enum Scope {
    Project(PathBuf),
    Global,
}

/// 当前项目的根：往上第一个有 .git 的目录，没有就是当前目录。
pub fn root() -> Result<PathBuf> {
    let cwd = std::env::current_dir()?;
    let root = cwd.ancestors().find(|p| p.join(".git").exists());
    Ok(root.unwrap_or(&cwd).into())
}

impl Scope {
    pub fn project() -> Result<Scope> {
        Ok(Scope::Project(root()?))
    }

    fn word(&self) -> &'static str {
        match self {
            Scope::Project(_) => "工作区",
            Scope::Global => "全局",
        }
    }
}

fn user_dir(var: &str, default: &str) -> Result<PathBuf> {
    if let Some(d) = std::env::var_os(var).filter(|d| !d.is_empty()) {
        return Ok(d.into());
    }
    match std::env::var_os("HOME") {
        Some(h) => Ok(PathBuf::from(h).join(default)),
        None => refuse("没有 HOME 环境变量，不知道全局配置在哪"),
    }
}

fn skills_dir(a: Agent, s: &Scope) -> Result<PathBuf> {
    let base = match (a, s) {
        (Agent::Claude, Scope::Project(p)) => p.join(".claude"),
        (Agent::Claude, Scope::Global) => user_dir("CLAUDE_CONFIG_DIR", ".claude")?,
        (Agent::Antigravity, Scope::Global) => user_dir("", ".gemini/config")?,
        (_, Scope::Project(p)) => p.join(".agents"),
        (_, Scope::Global) => user_dir("", ".agents")?,
    };
    Ok(base.join("skills"))
}

/// 每个技能：(该在哪个文件, 该是什么内容)。
fn skill_files(a: Agent, s: &Scope) -> Result<Vec<(PathBuf, &'static str)>> {
    let d = skills_dir(a, s)?;
    Ok(SKILLS
        .iter()
        .map(|(n, t)| (d.join(n).join("SKILL.md"), *t))
        .collect())
}

fn hook_file(a: Agent, s: &Scope) -> Result<Option<PathBuf>> {
    let (var, dir, file) = match a {
        Agent::Claude => ("CLAUDE_CONFIG_DIR", ".claude", "settings.json"),
        Agent::Codex => ("CODEX_HOME", ".codex", "hooks.json"),
        Agent::Cursor => ("", ".cursor", "hooks.json"),
        Agent::Antigravity => ("", ".gemini/config", "hooks.json"),
        Agent::Other => return Ok(None),
    };
    Ok(Some(match s {
        Scope::Project(p) if a == Agent::Antigravity => p.join(".agents").join(file),
        Scope::Project(p) => p.join(dir).join(file),
        Scope::Global => user_dir(var, dir)?.join(file),
    }))
}

/// 配置里怎么写这个命令。装进工作区的会提交给同事，所以 PATH 里找得到时只写名字，
/// 对方没装 flowmap 时也不能报错。
///
/// 用包管理器装的，真实路径里带版本号或哈希，升级就失效。这时由外层用 `FLOWMAP_BIN`
/// 给一个不会变的写法。只认 `flowmap` 或以它结尾的绝对路径：相对路径换个目录就找不到，
/// 换了名字以后认不出是自己装的。
fn call(args: &str) -> Result<String> {
    let set = std::env::var("FLOWMAP_BIN")
        .ok()
        .filter(|s| s == "flowmap" || Path::new(s).is_absolute() && s.ends_with("/flowmap"));
    let bin = if let Some(s) = set {
        quote(&s)
    } else {
        let me = std::env::current_exe()?.canonicalize()?;
        if on_path(&me) {
            "flowmap".into()
        } else {
            quote(&me.display().to_string())
        }
    };
    Ok(format!(
        "command -v {bin} >/dev/null 2>&1 && {bin} {args} || true"
    ))
}

/// 事件名 → 配置项。
fn hooks(a: Agent) -> Result<Vec<(&'static str, Value)>> {
    if a == Agent::Cursor {
        let one = |kind: &str| {
            Ok::<_, Error>(json!({"command": call(&format!("hook {kind}"))?, "timeout": 20}))
        };
        // 拦几次由我们自己数
        let free = |kind: &str| {
            let mut v = one(kind)?;
            v["loop_limit"] = Value::Null;
            Ok::<_, Error>(v)
        };
        return Ok(vec![
            ("stop", free("stop")?),
            ("subagentStop", free("substop")?),
            ("beforeSubmitPrompt", one("prompt")?),
            ("preToolUse", one("pretool")?),
            ("postToolUse", one("progress")?),
        ]);
    }
    let one = |kind: &str, on: &str| {
        let mut v = json!({"hooks": [{"type": "command", "command": call(&format!("hook {kind}"))?, "timeout": 20}]});
        if !on.is_empty() {
            v["matcher"] = json!(on);
        }
        Ok::<_, Error>(v)
    };
    let edits = if a == Agent::Codex {
        "Bash|apply_patch|spawn_agent"
    } else {
        "Bash|Edit|Write|NotebookEdit|Agent|Task"
    };
    Ok(vec![
        ("Stop", one("stop", "")?),
        ("SubagentStop", one("substop", "")?),
        ("UserPromptSubmit", one("prompt", "")?),
        ("PreToolUse", one("pretool", edits)?),
        ("PostToolUse", one("progress", "Bash")?),
        ("SessionStart", one("session", "compact|resume")?),
    ])
}

/// Antigravity 的格式：最外层是自己起的名字，只有和工具有关的事件带 matcher。
const GROUP: &str = "flowmap";
fn antigravity() -> Result<Value> {
    let one = |kind: &str| {
        Ok::<_, Error>(
            json!({"type": "command", "command": call(&format!("hook {kind}"))?, "timeout": 20}),
        )
    };
    Ok(json!({
        "SessionStart": [one("session")?],
        "PreInvocation": [one("prompt")?],
        "PreToolUse": [{"matcher": "run_command|write_file|edit_file|invoke_subagent", "hooks": [one("pretool")?]}],
        "Stop": [one("stop")?],
    }))
}

fn read(f: &Path) -> Result<Map<String, Value>> {
    let Ok(t) = std::fs::read_to_string(f) else {
        return Ok(Map::new());
    };
    if t.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(&t) {
        Ok(Value::Object(o)) => Ok(o),
        _ => refuse(format!(
            "{} 不是一个合法的 JSON 对象，没有动它。先把它改对再装",
            f.display()
        )),
    }
}

fn ours(v: &Value) -> bool {
    OURS.is_match(&v.to_string().replace("\\\"", "\""))
}

/// 去掉以前装的，不管是哪个版本、写在哪个事件下面。
fn strip(o: &mut Map<String, Value>) {
    if o.get(GROUP).is_some_and(ours) {
        o.shift_remove(GROUP);
    }
    if o.get("statusLine").is_some_and(ours) {
        o.shift_remove("statusLine");
    }
    let Some(Value::Object(h)) = o.get_mut("hooks") else {
        return;
    };
    for v in h.values_mut().filter_map(Value::as_array_mut) {
        for g in v.iter_mut() {
            if let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                let n = list.len();
                list.retain(|x| !ours(x));
                if list.is_empty() && n > 0 {
                    *g = Value::Null;
                }
            } else if ours(g) {
                *g = Value::Null;
            }
        }
        v.retain(|g| !g.is_null());
    }
    h.retain(|_, v| v != &json!([]));
    if h.is_empty() {
        o.shift_remove("hooks");
    }
}

/// 软链接要写到它指向的文件，不能把链接本身换掉（很多人把配置放在 dotfiles 仓库里）。
fn save(f: &Path, text: &str) -> Result<bool> {
    let f = f.canonicalize().unwrap_or(f.into());
    if std::fs::read_to_string(&f).is_ok_and(|x| x == text) {
        return Ok(false);
    }
    write(&f, text)?;
    Ok(true)
}

fn has_hooks(a: Agent, s: &Scope) -> Result<bool> {
    Ok(match hook_file(a, s)? {
        Some(f) => {
            let c = read(&f)?;
            ["hooks", GROUP].iter().any(|k| c.get(*k).is_some_and(ours))
        }
        None => false,
    })
}

fn other(s: &Scope) -> Result<Scope> {
    match s {
        Scope::Project(_) => Ok(Scope::Global),
        Scope::Global => Scope::project(),
    }
}

pub struct Options {
    pub hooks: bool,
    pub statusline: bool,
    /// 另一处已经装了也照装
    pub force: bool,
}

/// 没点名装给谁时：这台机器上有配置目录的都装。
pub fn present() -> Vec<Agent> {
    let has = |a: Agent| {
        hook_file(a, &Scope::Global)
            .ok()
            .flatten()
            .and_then(|f| f.parent().map(Path::is_dir))
            .unwrap_or(false)
    };
    let mut v: Vec<Agent> = ALL.into_iter().filter(|a| has(*a)).collect();
    if v.is_empty() {
        v.push(Agent::Other);
    }
    v
}

pub fn install(agents: &[Agent], s: &Scope, o: &Options) -> Result<String> {
    let mut l = vec![];
    let line = |new: bool, what: &str, f: &Path| {
        format!(
            "  {} {what}：{}",
            if new { "✓ 装好" } else { "· 已是最新" },
            f.display()
        )
    };
    for &a in agents {
        l.push(format!("{}（{}）", a.name(), s.word()));
        for (f, text) in skill_files(a, s)? {
            l.push(line(save(&f, text)?, "技能说明", &f));
        }
        drop_old(&skills_dir(a, s)?)?;
        let Some(f) = hook_file(a, s)?.filter(|_| o.hooks) else {
            continue;
        };
        if !o.force && has_hooks(a, &other(s)?)? {
            l.push(format!(
                "  – hook 已经装在{}，这里不再装一份（非要装加 --force）",
                other(s)?.word()
            ));
            continue;
        }
        let mut c = read(&f)?;
        let line_before = c.get("statusLine").cloned();
        strip(&mut c);
        if a == Agent::Cursor {
            c.entry("version").or_insert(json!(1));
        }
        if a == Agent::Antigravity {
            c.insert(GROUP.into(), antigravity()?);
            l.push(line(save(&f, &(dump(&c) + "\n"))?, "hook", &f));
            l.push("  ! 在 Antigravity 里要先信任这个项目，工作区的 hook 才会运行".into());
            continue;
        }
        let Some(h) = c
            .entry("hooks")
            .or_insert_with(|| json!({}))
            .as_object_mut()
        else {
            return refuse(format!("{} 的 hooks 不是一个对象，没有动它", f.display()));
        };
        for (event, v) in hooks(a)? {
            match h.entry(event).or_insert_with(|| json!([])) {
                Value::Array(x) => x.push(v),
                _ => return refuse(format!("{} 的 {event} 不是列表，没有动它", f.display())),
            }
        }
        let mut note = None;
        if a == Agent::Claude {
            let had = line_before.as_ref().is_some_and(ours);
            if (o.statusline || had) && !c.contains_key("statusLine") {
                c.insert(
                    "statusLine".into(),
                    json!({"type": "command", "command": call("statusline")?, "refreshInterval": 5}),
                );
            } else if o.statusline {
                note = Some(
                    "  – 你已经有自己的状态栏，没有替换。想合在一起：在你的脚本里调用 flowmap statusline",
                );
            }
        }
        l.push(line(save(&f, &(dump(&c) + "\n"))?, "hook", &f));
        l.extend(note.map(String::from));
        if a == Agent::Codex {
            l.push("  ! 还差一步，不做的话 hook 不会运行，Codex 也不会提示：在 Codex 里信任这个项目，再输入 /hooks 逐条信任".into());
        }
    }
    Ok(l.join("\n"))
}

/// 清掉旧名字的那一份，否则同一个技能会出现两次。只认自己写的。
fn drop_old(skills: &Path) -> Result<()> {
    let d = skills.join(OLD);
    let f = d.join("SKILL.md");
    let mine =
        std::fs::read_to_string(&f).is_ok_and(|t| t.starts_with(&format!("---\nname: {OLD}\n")));
    if mine {
        std::fs::remove_file(&f)?;
        let _ = std::fs::remove_dir(d);
    }
    Ok(())
}

pub fn uninstall(agents: &[Agent], s: &Scope) -> Result<String> {
    let mut l = vec![];
    for &a in agents {
        l.push(format!("{}（{}）", a.name(), s.word()));
        // .agents/skills 是几家共用的，点名卸了谁就一起没了，写清楚
        drop_old(&skills_dir(a, s)?)?;
        for (f, _) in skill_files(a, s)? {
            if let Some(d) = f.parent().filter(|_| f.is_file()) {
                std::fs::remove_file(&f)?;
                let _ = std::fs::remove_dir(d); // 里面还有别的文件就留着
                l.push(format!("  ✓ 删掉技能说明：{}", f.display()));
            }
        }
        if let Some(f) = hook_file(a, s)?.filter(|f| f.is_file()) {
            let mut c = read(&f)?;
            let old = c.clone();
            strip(&mut c);
            if c == old {
                continue;
            }
            if c.keys().all(|k| k == "version") {
                std::fs::remove_file(&f)?;
            } else {
                save(&f, &(dump(&c) + "\n"))?;
            }
            l.push(format!("  ✓ 去掉 hook：{}", f.display()));
        }
    }
    Ok(l.join("\n"))
}

/// 装成什么样了，有没有问题。返回 (说明, 有没有问题)。
pub fn doctor() -> Result<(String, bool)> {
    let me = std::env::current_exe()?;
    let mut l = vec![
        format!("flowmap {}（{}）", env!("CARGO_PKG_VERSION"), me.display()),
        String::new(),
    ];
    let scopes = [Scope::project()?, Scope::Global];
    let mut bad = false;
    for a in ALL {
        let mut hooked = 0;
        let mut skill = false;
        let mut v = vec![];
        for s in &scopes {
            let files = skill_files(a, s)?;
            let old: Vec<_> = files
                .iter()
                .filter_map(|(f, t)| Some(std::fs::read_to_string(f).ok()? == *t))
                .collect();
            let h = has_hooks(a, s)?;
            hooked += usize::from(h);
            skill |= !old.is_empty();
            let t = if old.is_empty() {
                "没装"
            } else if old.len() == files.len() && old.iter().all(|same| *same) {
                "已装"
            } else {
                bad = true;
                "旧版，重新 install 一次"
            };
            let h = match (a, h) {
                (Agent::Other, _) => "这类 Agent 不装",
                (_, true) => "已装",
                _ => "没装",
            };
            v.push(format!("  {}：技能说明 {t}，hook {h}", s.word()));
        }
        l.push(a.name().into());
        l.extend(v);
        if hooked > 1 {
            l.push("  ! hook 装了两份。不会出错，但没有必要：用 uninstall 去掉一处".into());
        }
        if hooked > 0 && !skill {
            bad = true;
            l.push("  ! 有 hook 但没有技能说明，Agent 不知道怎么开始".into());
        }
        if a == Agent::Codex && hooked > 0 {
            l.push("  ! 这里看不出 Codex 有没有批准这些 hook（项目要先被信任，hook 也要逐条信任）：在 Codex 里用 /hooks 确认".into());
        }
    }
    Ok((l.join("\n"), bad))
}
