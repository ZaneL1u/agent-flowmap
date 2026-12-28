//! 项目里有哪些流程。流程多了以后，Agent 按名字和说明挑，不用知道文件在哪。

use crate::error::{Error, Result, refuse};
use crate::spec::{self, Graph};
use serde_json::Value;
use std::path::{Path, PathBuf};

const DIR: &str = "flows";
const TEMPLATE: &str = include_str!("text/template.yaml");

/// 按先后找：当前目录往上到仓库根的 `flows/`、`$FLOWMAP_FLOWS`、`~/.config/flowmap/flows`。
/// 同名时前面的算数，所以项目里的能盖过全局的。
fn dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(cwd) = std::env::current_dir() {
        for d in cwd.ancestors() {
            v.push(d.join(DIR));
            if d.join(".git").exists() {
                break;
            }
        }
    }
    if let Some(p) = std::env::var_os("FLOWMAP_FLOWS") {
        v.extend(std::env::split_paths(&p).filter(|p| !p.as_os_str().is_empty()));
    }
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|x| !x.is_empty())
            .map(PathBuf::from)
    };
    let conf = var("XDG_CONFIG_HOME").or(var("HOME").map(|h| h.join(".config")));
    v.extend(conf.map(|c| c.join("flowmap").join(DIR)));
    v.retain(|d| d.is_dir());
    v
}

fn is_flow(p: &Path) -> bool {
    let known = spec::is_yaml(p) || p.extension().is_some_and(|x| x == "json");
    known
        && std::fs::read_to_string(p).is_ok_and(|t| {
            t.contains(spec::FORMAT) && (t.contains("format:") || t.contains("\"format\""))
        })
}

/// 一个目录里的流程文件，连子目录一起，按路径排好。
pub fn scan(dir: &Path) -> Vec<PathBuf> {
    let (mut out, mut todo) = (vec![], vec![dir.to_path_buf()]);
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let (p, name) = (e.path(), e.file_name());
            let hidden = name.to_string_lossy().starts_with('.');
            if hidden || name == "node_modules" {
                continue;
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push(p);
            } else if is_flow(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn stem(p: &Path) -> String {
    let n = p.file_name().unwrap_or_default().to_string_lossy();
    n.split('.').next().unwrap_or("").into()
}

/// 全部流程文件；名字重复的只留先找到的。
pub fn all() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for p in dirs().iter().flat_map(|d| scan(d)) {
        if !out.iter().any(|x| stem(x) == stem(&p) || *x == p) {
            out.push(p);
        }
    }
    out
}

/// 用户给的可以是文件，也可以是 `flowmap list` 里的名字。
pub fn resolve(given: &Path) -> Result<PathBuf> {
    if given.is_file() {
        return Ok(given.into());
    }
    let name = given.to_string_lossy();
    let id = |p: &PathBuf| {
        spec::parse(p)
            .ok()
            .and_then(|v| v["id"].as_str().map(String::from))
    };
    let v = all();
    let hit = v
        .iter()
        .find(|p| stem(p) == name)
        .or_else(|| v.iter().find(|p| id(p).as_deref() == Some(&*name)));
    match hit {
        Some(p) => Ok(p.clone()),
        None if v.is_empty() => refuse(format!("找不到流程文件 {name}")),
        None => refuse(format!(
            "找不到流程 {name}。现有的：{}（用 flowmap list 看说明）",
            v.iter().map(|p| stem(p)).collect::<Vec<_>>().join("、")
        )),
    }
}

/// 把命令行给的文件、目录、名字都摊成文件；什么都没给就是全部。
pub fn expand(given: &[PathBuf]) -> Result<Vec<PathBuf>> {
    if given.is_empty() {
        let v = all();
        return if v.is_empty() {
            refuse(format!("没有找到流程。写明文件，或者把流程放进 {DIR}/"))
        } else {
            Ok(v)
        };
    }
    let mut out = vec![];
    for g in given {
        if g.is_dir() {
            let v = scan(g);
            if v.is_empty() {
                return refuse(format!("{} 里没有流程文件", g.display()));
            }
            out.extend(v);
        } else {
            out.push(resolve(g)?);
        }
    }
    Ok(out)
}

fn inputs(g: &Graph) -> Vec<String> {
    let Some(s) = &g.top.inputs else {
        return vec![];
    };
    let must = |k: &str| {
        s["required"]
            .as_array()
            .is_some_and(|r| r.iter().any(|x| x == k))
    };
    s["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, p)| {
            let mut note: Vec<String> = vec![];
            if must(k) && p.get("default").is_none() {
                note.push("必填".into());
            }
            note.extend(p["description"].as_str().map(String::from));
            note.extend(p.get("default").map(|d: &Value| format!("默认 {d}")));
            if note.is_empty() {
                k.clone()
            } else {
                format!("{k}（{}）", note.join("，"))
            }
        })
        .collect()
}

pub fn list() -> String {
    let v = all();
    if v.is_empty() {
        return format!(
            "这里还没有流程。流程放在项目的 {DIR}/ 目录里，用 flowmap new <名字> 新建一个。"
        );
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let mut l = vec![format!("{} 个流程：", v.len())];
    for p in &v {
        let at = p.strip_prefix(&cwd).unwrap_or(p).display();
        l.push(String::new());
        match spec::load(p) {
            Err(e) => {
                let why = e.to_string();
                let why: Vec<&str> = why.lines().take(3).collect();
                l.push(format!("✗ {}（{at}）用不了：{}", stem(p), why.join(" ")));
            }
            Ok(g) => {
                let name = if g.top.name == stem(p) {
                    String::new()
                } else {
                    format!("  {}", g.top.name)
                };
                l.push(format!("{}{name}（{at}）", stem(p)));
                let goal = g.stages.get("").and_then(|s| s.goal.clone());
                let about = Some(g.top.description.clone())
                    .filter(|d| !d.is_empty())
                    .or(goal);
                l.extend(about.map(|d| format!("  {}", crate::render::one_line(&d, 200))));
                let i = inputs(&g);
                if !i.is_empty() {
                    l.push(format!("  输入：{}", i.join("、")));
                }
            }
        }
    }
    l.extend([
        String::new(),
        "开始其中一个：flowmap start <名字> -i 键=值 -w <工作目录>".into(),
    ]);
    l.join("\n")
}

/// 从模板新建一个能直接跑的流程，返回写到了哪。
pub fn create(name: &str) -> Result<PathBuf> {
    let given = Path::new(name);
    let f = if spec::is_yaml(given) {
        given.to_path_buf()
    } else if name.contains(['/', '.']) || name.trim().is_empty() {
        return refuse("写一个名字（放进 flows/），或一个 .yaml 路径");
    } else {
        let root = crate::install::root()?;
        root.join(DIR).join(format!("{name}.yaml"))
    };
    if f.exists() {
        return refuse(format!("{} 已经存在，换个名字", f.display()));
    }
    let id = crate::store::slug(&stem(&f));
    let id = if id.is_empty() { "flow".into() } else { id };
    let t = TEMPLATE
        .replace("__ID__", &id)
        .replace("__NAME__", &stem(&f));
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| Error::Refused(e.to_string()))?;
    }
    std::fs::write(&f, t)?;
    Ok(f)
}
