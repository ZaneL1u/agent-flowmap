//! 给 Agent 用起来稳不稳：输出的形状、重复操作、各家 hook、安装、YAML、进度图。
// 测试里直接传 json!(…) 更好读
#![allow(clippy::needless_pass_by_value)]

mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;
use std::process::{Command, Stdio};
use std::time::Duration;

fn asking(t: &T) -> R<'_> {
    t.go(
        json!([agent("a", json!({})), {"id": "h", "type": "human", "ask": "可以发布吗"}, sh("z", "true", json!({}))]),
        json!(["a -> h", "h -> z"]),
    )
}

/// 模拟宿主在 Agent 运行命令前后各触发一次 hook。
fn bash(t: &T, kind: &str, command: String) -> Value {
    t.hook(
        kind,
        json!({"session_id": "s1", "cwd": t.path(""), "tool_name": "Bash", "tool_input": {"command": command}}),
    )
}

#[test]
fn every_answer_has_the_same_shape() {
    let t = T::new();
    let r = asking(&t);
    let shape = |text: &str, word: &str, last: &str| {
        let l: Vec<&str> = text.lines().collect();
        assert_eq!(l[0], format!("状态：{word}"), "{text}");
        assert!(l[1].contains("━") || l[1].contains("─"), "{text}");
        assert!(l[l.len() - 2].starts_with("然后："), "{text}");
        assert!(l[l.len() - 1].ends_with(last), "{text}");
    };
    let n = r.next();
    shape(&n.text, "DO", &format!("next {}", r.id()));
    assert!(n.text.contains("用 Agent 工具"), "说出工具名：{}", n.text);
    ok(r.finish(&n.tasks[0], "x"));
    let n = r.next();
    shape(&n.text, "ASK", &format!("next {}", r.id()));
    t.chat(&format!("批准 {}", r.code()));
    shape(&r.next().text, "DONE", &format!("report {}", r.id()));

    let r = t.go(json!([sh("a", "exit 3", json!({}))]), json!([]));
    shape(&r.next().text, "FAILED", &format!("retry {} a", r.id()));
    let r = t.go(json!([sh("a", "sleep 30", json!({}))]), json!([]));
    let o = t.run(&["next", r.id(), "--wait", "0.3"], None);
    shape(o.out.trim_end(), "WORKING", &format!("next {}", r.id()));
    t.run(&["stop", r.id()], None);
    shape(&r.next().text, "STOPPED", &format!("resume {}", r.id()));
}

#[test]
fn json_says_the_same_thing() {
    let t = T::new();
    let r = t.go(
        json!([
            agent("a", json!({"inline": true})),
            agent("b", json!({"model": "haiku"}))
        ]),
        json!([]),
    );
    let o = t.run(&["next", r.id(), "--json"], None);
    let v: Value = serde_json::from_str(&o.out).unwrap();
    assert_eq!(v["status"], "do");
    let l = v["tasks"].as_array().unwrap();
    assert!(l[0]["by"] == "self" && l[1]["by"] == "subagent" && l[1]["model"] == "haiku");
    assert!(
        l[1]["prompt"]
            .as_str()
            .unwrap()
            .ends_with("照它做完并交卷。")
    );
    assert!(v["next"]["run"].as_str().unwrap().contains(" next "));
}

#[test]
fn starting_twice_is_one_run() {
    let t = T::new();
    let top = json!({"nodes": [agent("a", json!({}))]});
    let go = |args: &[&str]| t.try_go(top.clone(), args).unwrap().dir;
    let one = go(&["-i", "x=1"]);
    assert_eq!(one, go(&["-i", "x=1"]), "忘了开始过，再来一次还是它");
    assert_ne!(one, go(&["-i", "x=2"]), "输入不同就是另一件事");
    assert_ne!(one, go(&["-i", "x=1", "--new"]));
    let f = t.path("map.json");
    let o = t.run(&["start", f.to_str().unwrap(), "-i", "x=2"], None);
    assert!(
        o.out.starts_with("同一条流程、同样的输入已经在跑"),
        "{}",
        o.out
    );
}

#[test]
fn asks_differently_with_and_without_hooks() {
    let t = T::new();
    let r = asking(&t);
    ok(r.finish(&r.next().tasks[0], "x"));
    let n = r.next();
    let c = r.code();
    assert!(
        n.text.contains(&format!("decide {} {c}", r.id())) && !n.text.contains("请在聊天里回复"),
        "没有 hook 时聊天里回复没有用，要说清楚去哪决定：{}",
        n.text
    );
    bash(&t, "pretool", format!("{BIN} next {}", r.id()));
    let n = r.next();
    assert!(
        n.text.contains("请在聊天里回复") && !n.text.contains(" decide "),
        "{}",
        n.text
    );
}

#[test]
fn progress_goes_to_the_user_once() {
    let t = T::new();
    let r = asking(&t);
    let a = r.next().tasks.remove(0);
    let see = || bash(&t, "progress", format!("{BIN} next {}", r.id()));
    let v = see();
    let m = v["systemMessage"].as_str().unwrap();
    assert!(m.contains("▶ a") && m.contains("· h"), "{m}");
    assert!(v["hookSpecificOutput"].is_null(), "只给用户看，不进上下文");
    assert!(see().is_null(), "没有变化就不再显示");
    ok(r.finish(&a, "x"));
    r.next();
    assert!(see()["systemMessage"].as_str().unwrap().contains("⏸ h"));
    assert!(bash(&t, "progress", "ls".into()).is_null());
}

#[test]
fn hook_binds_the_session_the_shell_does_not_know() {
    let mut t = T::new();
    t.env.push(("CLAUDE_CODE_SESSION_ID".into(), String::new()));
    let r = t.go(json!([agent("a", json!({}))]), json!([]));
    r.next();
    let d = json!({"session_id": "s1", "cwd": t.path("")});
    assert!(t.hook("stop", d.clone()).is_null(), "不知道归谁管，不拦");
    bash(&t, "progress", format!("{BIN} start map.json"));
    assert_eq!(t.hook("stop", d)["decision"], "block");
}

#[test]
fn next_moves_the_run_to_this_session() {
    let mut t = T::new();
    let dir = t.go(json!([agent("a", json!({}))]), json!([])).dir;
    t.env.push(("CLAUDE_CODE_SESSION_ID".into(), "s2".into()));
    t.run(&["next", dir.to_str().unwrap()], None);
    let stop = |s: &str| t.hook("stop", json!({"session_id": s, "cwd": t.path("")}));
    assert!(stop("s1").is_null(), "旧会话不再管它");
    assert_eq!(stop("s2")["decision"], "block");
}

#[test]
fn stop_is_allowed_while_a_subagent_works() {
    let t = T::new();
    let r = t.go(json!([agent("a", json!({}))]), json!([]));
    r.next();
    let stop = |more: Value| {
        let mut d = json!({"session_id": "s1", "cwd": t.path("")});
        d.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        t.hook("stop", d)
    };
    let task =
        |kind: &str, status: &str| json!({"background_tasks": [{"type": kind, "status": status}]});
    assert!(stop(task("subagent", "running")).is_null());
    assert!(
        stop(json!({"agent_id": "x"})).is_null(),
        "子 Agent 自己结束"
    );
    assert!(!stop(task("shell", "running")).is_null());
}

#[test]
fn same_hook_installed_twice_acts_once() {
    let t = T::new();
    let r = asking(&t);
    let a = r.next().tasks.remove(0);
    // 两份同时启动，和 Codex 的行为一样
    let both = |kind: &str, d: Value| -> Vec<Value> {
        let go = || {
            let mut c = Command::new(BIN);
            c.args(["hook", kind])
                .env("FLOWMAP_HOME", t.path(".flowmap"))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            let mut p = c.spawn().unwrap();
            serde_json::to_writer(p.stdin.take().unwrap(), &d).unwrap();
            p
        };
        let l = [go(), go()];
        l.map(|p| serde_json::from_slice(&p.wait_with_output().unwrap().stdout).unwrap_or_default())
            .into_iter()
            .filter(|v: &Value| !v.is_null())
            .collect()
    };
    let d = json!({"session_id": "s1", "cwd": t.path("")});
    assert_eq!(both("stop", d.clone()).len(), 1);
    ok(r.finish(&a, "x"));
    r.next();
    let mut d = d;
    d["prompt"] = json!(format!("批准 {}", r.code()));
    let v = both("prompt", d);
    assert!(v.len() == 1 && v[0].to_string().contains("已记录"), "{v:?}");
    assert_eq!(r.next().status, "ok");
}

#[test]
fn chat_approval_only_records() {
    let t = T::new();
    let r = asking(&t);
    ok(r.finish(&r.next().tasks[0], "x"));
    r.next();
    t.chat(&format!("批准 {}", r.code()));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        r.state()["nodes"]["z"]["status"],
        "pending",
        "hook 在沙箱外面，脚本要等 Agent 自己运行 next 才跑"
    );
    assert_eq!(r.next().status, "ok");
}

#[test]
fn cursor_and_codex_payloads() {
    let mut t = T::new();
    t.env.push(("CURSOR_CONVERSATION_ID".into(), "c1".into()));
    let r = t.go(json!([agent("a", json!({}))]), json!([]));
    r.next();
    let base = |more: Value| {
        let mut d = json!({"cursor_version": "3", "conversation_id": "c1", "workspace_roots": [t.path("")]});
        d.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        d
    };
    assert!(t.hook("stop", base(json!({"status": "aborted"}))).is_null());
    let v = t.hook("stop", base(json!({"status": "completed"})));
    assert!(v["followup_message"].as_str().unwrap().contains("next"));
    let v = t.hook(
        "pretool",
        base(json!({"tool_name": "Shell", "tool_input": {"command": "flowmap decide x"}})),
    );
    assert_eq!(v["permission"], "deny");

    let patch = |f: &str| {
        let c = format!("*** Begin Patch\n*** Update File: {f}\n@@\n-a\n+b\n*** End Patch");
        t.hook(
            "pretool",
            json!({"session_id": "x", "cwd": t.path(""), "tool_name": "apply_patch", "tool_input": {"command": c}}),
        )
    };
    assert!(!patch(".flowmap/runs/r/state.json").is_null());
    assert!(patch(".flowmap/runs/r/work/a.md").is_null() && patch("src/a.rs").is_null());
}

fn json(f: &std::path::Path) -> Value {
    serde_json::from_str(&fs::read_to_string(f).unwrap()).unwrap()
}

#[test]
fn install_is_repeatable_and_keeps_your_settings() {
    let t = T::new();
    fs::create_dir_all(t.path(".git")).unwrap();
    fs::create_dir_all(t.path(".claude")).unwrap();
    let f = t.path(".claude/settings.json");
    let mine = json!({"model": "opus", "statusLine": {"type": "command", "command": "my.sh"}, "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say done"}]}]}});
    fs::write(&f, mine.to_string()).unwrap();
    let go = |args: &[&str]| {
        let o = t.run(args, None);
        assert_eq!(o.code, 0, "{}", o.err);
        o.out
    };
    go(&["install", "claude", "codex", "cursor", "--statusline"]);
    let one = fs::read_to_string(&f).unwrap();
    let v = json(&f);
    assert!(v["model"] == "opus" && v["statusLine"]["command"] == "my.sh");
    assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
    for (p, event) in [(".codex", "PostToolUse"), (".cursor", "stop")] {
        assert!(json(&t.path(p).join("hooks.json"))["hooks"][event][0].is_object());
    }
    for p in [".claude", ".agents"] {
        let s = fs::read_to_string(t.path(p).join("skills/agent-flowmap/SKILL.md")).unwrap();
        assert!(s.starts_with("---\nname: agent-flowmap\n"));
    }
    assert!(go(&["install", "claude", "codex", "cursor"]).contains("已是最新"));
    assert_eq!(fs::read_to_string(&f).unwrap(), one, "装几次都一样");
    assert!(go(&["install", "-g", "codex"]).contains("hook 已经装在工作区"));
    go(&["doctor"]);
    go(&["uninstall"]);
    assert_eq!(json(&f), mine, "卸掉后和原来一样");
    assert!(!t.path(".codex/hooks.json").exists() && !t.path(".cursor/hooks.json").exists());
}

#[test]
fn install_never_overwrites_what_it_cannot_read() {
    let t = T::new();
    fs::create_dir_all(t.path(".git")).unwrap();
    fs::create_dir_all(t.path(".claude")).unwrap();
    let f = t.path(".claude/settings.json");
    fs::write(&f, "{ // 带注释\n}").unwrap();
    let o = t.run(&["install", "claude"], None);
    assert!(o.code == 2 && o.err.contains("没有动它"));
    assert_eq!(fs::read_to_string(&f).unwrap(), "{ // 带注释\n}");
    // 配置是指向别处的链接时，写到它指向的文件
    let real = t.path("dotfiles.json");
    fs::write(&real, "{}").unwrap();
    fs::remove_file(&f).unwrap();
    std::os::unix::fs::symlink(&real, &f).unwrap();
    assert_eq!(t.run(&["install", "claude"], None).code, 0);
    assert!(f.is_symlink() && json(&real)["hooks"]["Stop"].is_array());
}

/// 装进去的命令真的能被 shell 跑起来；同事没装 flowmap 时也不报错。
#[test]
fn installed_command_runs() {
    let t = T::new();
    fs::create_dir_all(t.path(".git")).unwrap();
    t.run(&["install", "claude"], None);
    let r = t.go(json!([agent("a", json!({}))]), json!([]));
    r.next();
    let v = json(&t.path(".claude/settings.json"));
    let c = v["hooks"]["Stop"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    let sh = |c: &str| {
        let mut p = Command::new("sh")
            .args(["-c", c])
            .env("FLOWMAP_HOME", t.path(".flowmap"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let d = json!({"session_id": "s1", "cwd": t.path("")});
        drop(serde_json::to_writer(p.stdin.take().unwrap(), &d));
        let o = p.wait_with_output().unwrap();
        (o.status.success(), String::from_utf8(o.stdout).unwrap())
    };
    assert!(sh(c).1.contains("\"decision\":\"block\""));
    assert_eq!(
        sh(&c.replace(BIN, "/no/such/flowmap")),
        (true, String::new())
    );
}

#[test]
fn yaml_is_the_same_map() {
    let t = T::new();
    let yaml = "\
# 注释可以写
format: flowmap/v1
id: y
name: YAML 写的
nodes:
  - id: a
    type: script
    run: |
      printf '%s' \"$FLOWMAP_INPUT_X\" > a.txt
      echo no >> a.txt
    outputs: [{ name: a, path: a.txt }]
  - { id: b, type: script, run: 'true', desc: no }
";
    let y = t.path("m.yaml");
    fs::write(&y, yaml).unwrap();
    let p = |f: &std::path::Path| f.to_str().unwrap().to_string();
    let o = t.run(&["start", &p(&y), "-i", "x=1", "--json"], None);
    let v: Value = serde_json::from_str(&o.out).unwrap();
    assert_eq!(v["status"], "ok", "{}", o.out);
    assert_eq!(
        fs::read_to_string(v["outputs"]["a"].as_str().unwrap()).unwrap(),
        "1no\n"
    );

    let (j, y2) = (t.path("m.json"), t.path("m2.yml"));
    assert_eq!(t.run(&["convert", &p(&y), &p(&j)], None).code, 0);
    assert_eq!(t.run(&["convert", &p(&j), &p(&y2)], None).code, 0);
    assert_eq!(json(&j)["nodes"][1]["desc"], "no", "no 是文字，不是 false");
    let draw = |f: &std::path::Path| {
        t.run(&["render", &p(f), "-f", "mermaid", "-o", "-"], None)
            .out
    };
    assert!(draw(&y) == draw(&j) && draw(&j) == draw(&y2));
    assert_eq!(
        t.run(&["convert", &p(&y), &p(&j)], None).code,
        2,
        "不覆盖已有文件"
    );

    let bad = |text: &str| {
        fs::write(&y, text).unwrap();
        t.run(&["check", &p(&y)], None).err
    };
    assert!(bad("format: flowmap/v1\nid: a\nid: b\n").contains("不是合法 YAML"));
    let e = bad("format: flowmap/v1\nnodes:\n  - id: a\n   type: script\n");
    assert!(e.contains("第 4 行"), "{e}");
}

#[test]
fn progress_map_folds_what_is_done() {
    let t = T::new();
    let step = |i: usize| sh(&format!("s{i}"), "true", json!({}));
    let mut nodes: Vec<Value> = (0..8).map(step).collect();
    nodes.push(json!({"id": "g", "type": "stage", "name": "修复环节", "accept": [{"text": "能用", "run": "true"}], "nodes": [agent("fix", json!({}))]}));
    nodes.extend((8..16).map(step));
    let r = t.try_go(json!({"nodes": nodes}), &[]).unwrap();
    let a = r.next().tasks.remove(0);
    let s = t.run(&["status", r.id()], None).out;
    let want = [
        "  ✓ 前面 5 步已走完",
        "  ✓ s7",
        "  ▶ 修复环节",
        "  │  ▶ fix  Agent 在做",
        "  │  · 检查",
        "  · s8",
        "  · 后面还有 4 步",
    ];
    let mut rest = s.as_str();
    for w in want {
        let i = rest.find(w).unwrap_or_else(|| panic!("缺「{w}」：\n{s}"));
        rest = &rest[i..];
    }
    assert!(!s.contains("s0") && !s.contains('\x1b'));
    ok(r.finish(&a, "x"));
    r.next();
    let s = t.run(&["watch", r.id()], None).out;
    assert!(
        s.contains("走完了") && s.contains("✓ 修复环节  2 步"),
        "{s}"
    );
}

#[test]
fn no_arguments_explains_itself() {
    let t = T::new();
    let o = t.run(&[], None);
    assert!(o.code == 0 && o.out.contains("flowmap next") && o.out.contains("REJECTED"));
    assert!(o.out.lines().count() < 100);
}

#[test]
fn a_dispatched_codex_agent_does_not_drive_the_flow() {
    let mut t = T::new();
    let codex = |t: &mut T, thread: &str| {
        t.env = vec![
            ("CODEX_SESSION_ID".into(), "main".into()),
            ("CODEX_THREAD_ID".into(), thread.into()),
        ];
    };
    codex(&mut t, "main");
    let (dir, work, brief) = {
        let r = asking(&t);
        let n = r.next();
        assert!(n.text.contains("spawn_agent"), "{}", n.text);
        (r.id().to_string(), r.work.clone(), r.brief("a#1"))
    };
    assert!(brief.contains("不要运行 `flowmap next`"), "{brief}");
    codex(&mut t, "sub");
    let o = t.run(&["next", &dir], None).out;
    assert!(o.contains("你是被派来做一个任务的子 Agent"), "{o}");
    fs::write(work.join("a.txt"), "x").unwrap();
    let o = t
        .run(&["submit", &dir, "a#1", "--summary", "好了"], None)
        .out;
    assert!(
        o.starts_with("ACCEPTED") && o.contains("停下") && !o.contains("next"),
        "{o}"
    );
    // 带头的自己把活干了，要告诉它接着走
    codex(&mut t, "main");
    assert!(t.run(&["next", &dir], None).out.contains("状态：ASK"));
}

#[test]
fn a_subagent_may_lead_its_own_flow() {
    let mut t = T::new();
    t.env = vec![
        ("CODEX_SESSION_ID".into(), "main".into()),
        ("CODEX_THREAD_ID".into(), "sub".into()),
    ];
    let r = asking(&t);
    let n = r.next();
    assert_eq!(n.tasks, ["a#1"], "{}", n.text);
    let o = r.finish("a#1", "x").unwrap();
    assert!(o.contains(" next ") && !o.contains("停下"), "{o}");
}

#[test]
fn a_prompt_written_for_a_subagent_is_not_the_user() {
    let t = T::new();
    let r = asking(&t);
    ok(r.finish(&r.next().tasks[0], "x"));
    r.next();
    let v = t.hook(
        "prompt",
        json!({"session_id": "s1", "agent_id": "x", "cwd": t.path(""), "prompt": format!("批准 {}", r.code())}),
    );
    assert!(v.is_null() && r.next().status == "ask", "{v}");
}

#[test]
fn a_flow_named_in_chinese_gets_a_usable_run_id() {
    let t = T::new();
    let f = t.map(
        "发布.json",
        json!({"id": "", "name": "发布上线", "nodes": [sh("a", "true", json!({}))]}),
    );
    let o = t.run(&["start", f.to_str().unwrap()], None);
    assert!(
        o.out.contains("发布上线") && o.out.contains("/发布-"),
        "{}",
        o.out
    );
}

#[test]
fn unknown_fields_come_with_the_ones_you_can_use() {
    let t = T::new();
    let f = t.map(
        "bad.json",
        json!({"nodes": [{"id": "h", "type": "human", "prompt": "行吗"}]}),
    );
    let o = t.run(&["check", f.to_str().unwrap()], None);
    let all = format!("{}{}", o.out, o.err);
    assert!(all.contains("不认识字段 prompt（可以写：ask、"), "{all}");
}

#[test]
fn the_name_printed_for_agents_is_not_used_to_start_the_engine() {
    let mut t = T::new();
    t.env
        .push(("FLOWMAP_BIN".into(), "not-on-path/flowmap".into()));
    let r = t.go(
        json!([sh("a", "true", json!({})), agent("b", json!({}))]),
        json!(["a -> b"]),
    );
    let n = r.next();
    assert_eq!(n.status, "do", "{}", n.text);
    assert!(n.text.contains("not-on-path/flowmap next"), "{}", n.text);
}
