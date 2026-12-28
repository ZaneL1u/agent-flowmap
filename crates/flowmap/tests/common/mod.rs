//! 只通过真实的二进制来测：真起后台进程、真跑脚本，Agent 用函数代替。
#![allow(dead_code, clippy::struct_field_names)]

use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use tempfile::TempDir;

pub const BIN: &str = env!("CARGO_BIN_EXE_flowmap");

pub struct Out {
    pub code: i32,
    pub out: String,
    pub err: String,
}

pub struct T {
    pub tmp: TempDir,
    pub env: Vec<(String, String)>,
}

pub struct R<'a> {
    pub t: &'a T,
    pub dir: PathBuf,
    pub work: PathBuf,
}

/// 一次 next 的结果：状态、派给自己的任务、原文。
pub struct Turn {
    pub status: String,
    pub tasks: Vec<String>,
    pub text: String,
}

pub fn agent(id: &str, more: Value) -> Value {
    let mut n = json!({
        "id": id, "type": "agent", "prompt": format!("做 {id}"), "outputs": [{"name": id, "path": format!("{id}.txt")}],
        "accept": [{"text": "文件写好了", "run": "true"}],
    });
    n.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    n
}

pub fn sh(id: &str, run: &str, more: Value) -> Value {
    let mut n = json!({"id": id, "type": "script", "run": run});
    n.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    n
}

pub fn answers(ids: &[&str]) -> String {
    let m: serde_json::Map<String, Value> = ids
        .iter()
        .map(|i| {
            (
                i.to_string(),
                json!({"ok": true, "evidence": "打开看过，内容对得上"}),
            )
        })
        .collect();
    Value::Object(m).to_string()
}

impl T {
    pub fn new() -> T {
        T {
            tmp: tempfile::tempdir().unwrap(),
            env: vec![],
        }
    }

    pub fn path(&self, p: &str) -> PathBuf {
        self.tmp.path().canonicalize().unwrap().join(p)
    }

    pub fn run(&self, args: &[&str], stdin: Option<&str>) -> Out {
        let mut c = Command::new(BIN);
        c.args(args)
            .current_dir(self.tmp.path())
            .env("FLOWMAP_HOME", self.path(".flowmap"))
            .env("HOME", self.path("home"))
            .env("CLAUDE_CODE_SESSION_ID", "s1");
        // 在哪个 Agent 里跑测试都一样：外面的宿主特征不带进来
        for (k, _) in std::env::vars() {
            if [
                "CODEX_",
                "CURSOR_",
                "KIMI_",
                "OPENCODE",
                "GEMINI_",
                "CLAUDE_CONFIG",
            ]
            .iter()
            .any(|p| k.starts_with(p))
            {
                c.env_remove(k);
            }
        }
        c.envs(self.env.iter().cloned())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut p = c.spawn().unwrap();
        p.stdin
            .take()
            .unwrap()
            .write_all(stdin.unwrap_or("").as_bytes())
            .ok();
        let o = p.wait_with_output().unwrap();
        let s = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
        Out {
            code: o.status.code().unwrap_or(-1),
            out: s(o.stdout),
            err: s(o.stderr),
        }
    }

    pub fn map(&self, name: &str, top: Value) -> PathBuf {
        let mut m = json!({"format": "flowmap/v1", "id": "t", "name": "测试"});
        m.as_object_mut()
            .unwrap()
            .extend(top.as_object().unwrap().clone());
        let f = self.path(name);
        fs::write(&f, m.to_string()).unwrap();
        f
    }

    pub fn try_go(&self, top: Value, args: &[&str]) -> Result<R<'_>, String> {
        let f = self.map("map.json", top);
        let mut a = vec!["start", f.to_str().unwrap(), "--no-wait"];
        a.extend(args);
        let o = self.run(&a, None);
        if o.code != 0 {
            return Err(o.err);
        }
        let dir = PathBuf::from(o.out.trim());
        let meta: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("run.json")).unwrap()).unwrap();
        Ok(R {
            t: self,
            dir,
            work: PathBuf::from(meta["workspace"].as_str().unwrap()),
        })
    }

    pub fn go(&self, nodes: Value, edges: Value) -> R<'_> {
        self.try_go(json!({"nodes": nodes, "edges": edges}), &[])
            .unwrap()
    }

    pub fn hook(&self, kind: &str, d: Value) -> Value {
        let o = self.run(&["hook", kind], Some(&d.to_string()));
        assert_eq!(o.code, 0);
        serde_json::from_str(&o.out).unwrap_or(Value::Null)
    }

    pub fn chat(&self, text: &str) -> Value {
        self.hook(
            "prompt",
            json!({"session_id": "s1", "cwd": self.path(""), "prompt": text}),
        )
    }
}

impl R<'_> {
    pub fn id(&self) -> &str {
        self.dir.to_str().unwrap()
    }

    pub fn state(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.dir.join("state.json")).unwrap()).unwrap()
    }

    pub fn events(&self, name: &str) -> Vec<Value> {
        let s = fs::read_to_string(self.dir.join("events.jsonl")).unwrap();
        s.lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|e| e["event"] == name)
            .collect()
    }

    fn brief_path(&self, tid: &str) -> PathBuf {
        let node = fs::read_dir(self.dir.join("tasks"))
            .unwrap()
            .flatten()
            .map(|e| e.path().join("brief.md"));
        node.into_iter()
            .find(|p| {
                fs::read_to_string(p)
                    .unwrap_or_default()
                    .contains(&format!("任务 `{tid}`"))
            })
            .unwrap_or_else(|| panic!("没有 {tid} 的任务书"))
    }

    pub fn brief(&self, tid: &str) -> String {
        fs::read_to_string(self.brief_path(tid)).unwrap()
    }

    pub fn next(&self) -> Turn {
        self.next_in("20")
    }

    /// 最多等这么多秒。
    pub fn next_in(&self, wait: &str) -> Turn {
        let o = self
            .t
            .run(&["next", self.id(), "--wait", wait, "--json"], None);
        let v: Value =
            serde_json::from_str(&o.out).unwrap_or_else(|_| panic!("{}{}", o.out, o.err));
        let text = v["text"].as_str().unwrap().to_string();
        let st = self.state();
        let ids = st["tasks"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, t)| t["type"] == "agent" && t["open"] == true)
            .map(|(k, _)| k.clone());
        let tasks = ids
            .filter(|t| text.contains(self.brief_path(t).to_str().unwrap()))
            .collect();
        Turn {
            status: v["status"].as_str().unwrap().into(),
            tasks,
            text,
        }
    }

    pub fn submit(&self, tid: &str, args: &[&str]) -> Result<String, String> {
        let mut a = vec!["submit", self.id(), tid];
        if !args.contains(&"--summary") {
            a.extend(["--summary", "做完了"]);
        }
        a.extend(args);
        let o = self.t.run(&a, None);
        if o.code == 0 { Ok(o.out) } else { Err(o.err) }
    }

    pub fn put(&self, file: &str, text: &str) {
        let p = self.work.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    /// 写出 `<节点>.txt` 再交卷。
    pub fn finish(&self, tid: &str, text: &str) -> Result<String, String> {
        let name = tid
            .split(['#', '['])
            .next()
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap();
        self.put(&format!("{name}.txt"), text);
        self.submit(tid, &[])
    }

    pub fn code(&self) -> String {
        self.state()["waits"]
            .as_object()
            .unwrap()
            .keys()
            .next()
            .expect("有等待中的决定")
            .clone()
    }

    pub fn read(&self, f: &str) -> String {
        fs::read_to_string(self.work.join(f)).unwrap_or_default()
    }
}

pub fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("等不到：{what}");
}

pub fn git(dir: &Path, args: &[&str]) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(who)
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

pub fn ok<E: std::fmt::Debug>(r: Result<String, E>) {
    assert!(r.unwrap().starts_with("ACCEPTED"));
}

pub fn refused(r: Result<String, String>, want: &str) {
    let e = r.expect_err("应当被拒绝");
    assert!(e.contains(want), "应当提到「{want}」：{e}");
}
