//! 和工作目录打交道：起进程、快照、核对产物和改动范围。

use crate::error::{Result, refuse};
use crate::schema;
use crate::spec::{Node, Output};
use crate::store::{Artifact, Run, State};
use crate::tpl::render;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "__pycache__",
    ".flowmap",
    "dist",
    "target",
    ".next",
    ".turbo",
];

pub fn tail(s: &str, n: usize) -> String {
    let s = s.trim();
    let len = s.chars().count();
    if len <= n {
        s.into()
    } else {
        format!("…{}", s.chars().skip(len - n).collect::<String>())
    }
}

/// 进程的启动时间，用来防止 pid 被复用后误杀别人。
pub fn pid_mark(pid: i32) -> String {
    let o = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .output();
    o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// 停掉整个进程组。
pub fn kill(pid: i32) {
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        // SAFETY: 只是发信号
        if unsafe { libc::killpg(pid, sig) } != 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// 让子进程自成一个会话，这样能整组停掉，也不会被终端的 Ctrl+C 带走。
pub fn detach(c: &mut Command) -> &mut Command {
    // SAFETY: setsid 在 fork 之后可以安全调用
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        })
    }
}

/// 跑一条命令，输出写进 `log`。返回 (退出码；超时为 None, 输出)。
pub fn exec(
    argv: &[String],
    cwd: &Path,
    env: &HashMap<String, String>,
    stdin: Option<&str>,
    timeout: f64,
    log: &Path,
    started: impl FnOnce(i32) -> Result<()>,
) -> Result<(Option<i32>, String)> {
    fs::create_dir_all(log.parent().unwrap_or(cwd))?;
    let out = fs::File::create(log)?;
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..])
        .current_dir(cwd)
        .envs(env)
        .stderr(out.try_clone()?)
        .stdout(out);
    c.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut p = match detach(&mut c).spawn() {
        Ok(p) => p,
        // 系统只说 No such file，不说是哪个。Alpine 默认就没有 bash
        Err(e) => return refuse(format!("启动不了命令 {}：{e}", argv[0])),
    };
    if let (Some(text), Some(mut pipe)) = (stdin, p.stdin.take()) {
        let text = text.to_string();
        std::thread::spawn(move || pipe.write_all(text.as_bytes()));
    }
    #[expect(clippy::cast_possible_wrap, reason = "系统的 pid 本来就是 i32")]
    let pid = p.id() as i32;
    if let Err(e) = started(pid) {
        kill(pid);
        let _ = p.wait();
        return Err(e);
    }
    let end = Instant::now() + Duration::from_secs_f64(timeout);
    let mut nap = 5;
    let rc = loop {
        if let Some(s) = p.try_wait()? {
            break Some(s.code().unwrap_or(-1));
        }
        if Instant::now() > end {
            kill(pid);
            let _ = p.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(nap));
        nap = (nap * 2).min(100);
    };
    Ok((rc, String::from_utf8_lossy(&fs::read(log)?).into_owned()))
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Snap {
    /// 每个 git 仓库（相对工作目录，自己是仓库时为空串）→ 当时的提交
    heads: IndexMap<String, String>,
    files: IndexMap<String, String>,
}

fn git(work: &Path, args: &[&str]) -> Option<String> {
    let o = Command::new("git")
        .arg("-C")
        .arg(work)
        .args(args)
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn stamp(p: &Path) -> String {
    match fs::symlink_metadata(p) {
        Ok(m) => format!(
            "{}:{}",
            m.len(),
            m.modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos())
        ),
        Err(_) => "gone".into(),
    }
}

/// `dir` 正好是一个 git 仓库的根时，用 git 记：快，而且不会把忽略的文件算进去。
fn repo(dir: &Path) -> Option<(Option<String>, Vec<String>)> {
    if !dir.join(".git").exists() {
        return None;
    }
    let ls = git(
        dir,
        &["status", "--porcelain", "-z", "-uall", "--no-renames"],
    )?;
    let files = ls
        .split('\0')
        .filter_map(|x| x.get(3..))
        .filter(|f| !f.starts_with(".flowmap/"))
        .map(String::from)
        .collect();
    let head = git(dir, &["rev-parse", "--verify", "-q", "HEAD"]).map(|h| h.trim().into());
    Some((head, files))
}

pub fn snapshot(work: &Path) -> Snap {
    let real = work.canonicalize().unwrap_or(work.into());
    let (mut snap, mut dirs) = (Snap::default(), vec![real.clone()]);
    while let Some(d) = dirs.pop() {
        let rel = |p: &Path| {
            p.strip_prefix(&real)
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        // 工作目录里可以套着仓库，比如 repos/<仓>
        if let Some((head, files)) = repo(&d) {
            snap.heads.extend(head.map(|h| (rel(&d), h)));
            snap.files.extend(files.into_iter().map(|f| {
                let p = d.join(f);
                (rel(&p), stamp(&p))
            }));
            continue;
        }
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let (p, name) = (e.path(), e.file_name());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if !SKIP.contains(&name.to_string_lossy().as_ref()) {
                    dirs.push(p);
                }
            } else {
                snap.files.insert(rel(&p), stamp(&p));
            }
        }
        if snap.files.len() > 50_000 {
            return Snap::default();
        }
    }
    snap
}

pub fn changed(work: &Path, old: &Snap) -> BTreeSet<String> {
    let new = snapshot(work);
    let mut out: BTreeSet<String> = old
        .files
        .keys()
        .chain(new.files.keys())
        .filter(|f| old.files.get(*f) != new.files.get(*f))
        .cloned()
        .collect();
    // 新冒出来的仓库里，已提交的文件 git 不会列出来，记它本身
    let born = new.heads.keys().filter(|k| !old.heads.contains_key(*k));
    out.extend(born.map(|at| Path::new(at).join(".git").to_string_lossy().into_owned()));
    for (at, a) in &old.heads {
        if let Some(b) = new.heads.get(at).filter(|b| *b != a) {
            // 提交会让文件从"未提交"里消失，按提交里的真实改动算
            let dir = work.join(at);
            let d = git(&dir, &["diff", "--name-only", "-z", a, b]).unwrap_or_default();
            out.extend(
                d.split('\0')
                    .filter(|f| !f.is_empty())
                    .map(|f| Path::new(at).join(f).to_string_lossy().into_owned()),
            );
        }
    }
    out
}

pub fn hit(f: &str, globs: &[String]) -> bool {
    globs.iter().any(|g| {
        f == g
            || g.strip_suffix("**")
                .is_some_and(|p| p.ends_with('/') && f.starts_with(p))
            || glob::Pattern::new(g).is_ok_and(|p| p.matches(f))
    })
}

/// 每个声明的产物 → (声明, 相对路径, 实际文件)；路径可以带通配符。
pub fn paths<'a>(
    run: &Run,
    node: &'a Node,
    ctx: &Value,
) -> Result<Vec<(&'a Output, String, Vec<PathBuf>)>> {
    node.outputs
        .iter()
        .map(|o| {
            let rel = render(&o.path, ctx)?;
            let p = run.work().join(&rel);
            let v = if p.exists() {
                vec![p]
            } else if rel.contains(['*', '?', '[']) {
                let mut v: Vec<PathBuf> = glob::glob(&format!(
                    "{}/{rel}",
                    glob::Pattern::escape(&run.work().to_string_lossy())
                ))
                .into_iter()
                .flatten()
                .flatten()
                .collect();
                v.sort();
                v
            } else {
                vec![]
            };
            Ok((o, rel, v))
        })
        .collect()
}

/// 产物要多新才算数。
#[derive(Clone, Copy)]
pub struct Fresh {
    /// 这一步在这次运行里第一次派出的时间，比它还旧的是以前留下的
    pub first: f64,
    /// 这个任务派出的时间
    pub now: f64,
    /// 这次必须动过。答复了放着的几项再来补做时不要求，答复可能就是“照现在的”
    pub touch: bool,
}

pub fn check_outputs(
    run: &Run,
    node: &Node,
    ctx: &Value,
    since: Option<Fresh>,
) -> Result<Vec<String>> {
    let mut bad = vec![];
    for (o, rel, files) in paths(run, node, ctx)? {
        if files.is_empty() && o.must() {
            bad.push(format!("缺少产物 {}：{rel}", o.name));
        }
        let (many, mut old, mut touched) = (files.len(), vec![], false);
        for p in files {
            let name = p
                .strip_prefix(run.work())
                .unwrap_or(&p)
                .to_string_lossy()
                .into_owned();
            let m = fs::metadata(&p)?;
            let age = m
                .modified()?
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64());
            touched |= since.is_none_or(|s| age >= s.now - 1.0);
            if m.is_file() && m.len() == 0 && o.must() {
                bad.push(format!("产物是空文件：{name}"));
            } else if since.is_some_and(|s| age < s.first - 1.0) && !o.allow_old {
                old.push(name);
            } else if let Some(s) = &o.schema {
                match serde_json::from_str::<Value>(&fs::read_to_string(&p).unwrap_or_default()) {
                    Err(e) => bad.push(format!("{name} 不是合法 JSON：{e}")),
                    Ok(doc) => bad.extend(
                        schema::errors(&doc, s, "")
                            .into_iter()
                            .take(12)
                            .map(|x| format!("{name}：{x}")),
                    ),
                }
            }
        }
        if !old.is_empty() {
            let more = if old.len() > 5 {
                format!(" 等 {} 个", old.len())
            } else {
                String::new()
            };
            old.truncate(5);
            bad.push(format!(
                "产物 {}{more} 是接到任务之前的旧文件，这次没有更新",
                old.join("、")
            ));
        } else if many > 0 && !touched && !o.allow_old && since.is_some_and(|s| s.touch) {
            // 一批文件打回时往往只有几个要改，动过一个就行；只有一个的，就是它
            bad.push(if many > 1 {
                format!("产物 {rel} 共 {many} 个，都是接到任务之前的旧文件，这次一个都没有更新")
            } else {
                format!("产物 {rel} 是接到任务之前的旧文件，这次没有更新")
            });
        }
    }
    Ok(bad)
}

/// 存档并登记产物。下游只认登记表，打回后作废的产物会从表里拿掉。
pub fn keep(
    run: &Run,
    st: &mut State,
    tid: &str,
    node: &Node,
    key: &str,
    ctx: &Value,
) -> Result<()> {
    let item = st.tasks[tid].item.clone();
    for (o, rel, files) in paths(run, node, ctx)? {
        let many = files.len() > 1;
        for p in files {
            let mut name = if many {
                format!(
                    "{}:{}",
                    o.name,
                    p.file_name().unwrap_or_default().to_string_lossy()
                )
            } else {
                o.name.clone()
            };
            if let Some(i) = &item {
                name = format!("{name}[{i}]");
            }
            let path = p
                .strip_prefix(run.work())
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or(rel.clone());
            let mut a = Artifact {
                path,
                node: key.into(),
                task: tid.into(),
                ..Artifact::default()
            };
            let m = fs::metadata(&p)?;
            if m.is_file() && m.len() < 20_000_000 {
                let dst = run
                    .dir
                    .join("artifacts")
                    .join(crate::store::task_slug(tid))
                    .join(&a.path);
                fs::create_dir_all(dst.parent().unwrap_or(&run.dir))?;
                fs::copy(&p, &dst)?;
                a.sha = Some(crate::store::sha(&fs::read(&p)?));
                a.bytes = Some(m.len());
                a.kept = dst
                    .strip_prefix(&run.dir)
                    .ok()
                    .map(|r| r.to_string_lossy().into_owned());
            }
            st.artifacts.insert(name, a);
        }
    }
    Ok(())
}

pub fn read_artifact(run: &Run, st: &State, name: &str) -> Option<String> {
    fs::read_to_string(run.dir.join(st.artifacts.get(name)?.kept.as_ref()?)).ok()
}
