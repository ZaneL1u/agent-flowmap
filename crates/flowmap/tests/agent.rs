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
    let o = t.run(
        &["start", f.to_str().unwrap(), "-i", "x=2", "--wait", "5"],
        None,
    );
    assert!(
        o.out.starts_with("状态：DO") && o.out.contains("同样的输入已经在跑"),
        "{}",
        o.out
    );
}

/// 每家的提问工具叫什么都说出来，有没有 hook 都一样，不让用户去敲命令。
#[test]
fn asks_with_the_hosts_own_tool() {
    for (var, tool) in [
        ("CLAUDE_CODE_SESSION_ID", "AskUserQuestion"),
        ("CODEX_SESSION_ID", "request_user_input"),
        ("CURSOR_CONVERSATION_ID", "AskQuestion"),
        ("OPENCODE_SESSION_ID", "question 工具"),
        ("GEMINI_CLI", "ask_user"),
        ("ANTIGRAVITY_CONVERSATION_ID", "ask_question"),
    ] {
        let mut t = T::new();
        t.env.push((var.into(), "s1".into()));
        let r = asking(&t);
        ok(r.finish(&r.next().tasks[0], "x"));
        let n = r.next();
        let how = format!("decide {} {}", r.id(), r.code());
        assert!(n.text.contains(tool) && n.text.contains(&how), "{}", n.text);
        assert!(!n.text.contains("打开终端"), "{}", n.text);
    }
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
        base(json!({"tool_name": "Shell", "tool_input": {"command": "flowmap hook prompt"}})),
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
        for n in ["run-flowmap-workflow", "create-flowmap-workflow"] {
            let s = fs::read_to_string(t.path(p).join(format!("skills/{n}/SKILL.md"))).unwrap();
            assert!(s.starts_with(&format!("---\nname: {n}\n")));
        }
    }
    assert!(go(&["install", "claude", "codex", "cursor"]).contains("已是最新"));
    assert_eq!(fs::read_to_string(&f).unwrap(), one, "装几次都一样");
    assert!(go(&["install", "-g", "codex"]).contains("hook 已经装在工作区"));
    go(&["doctor"]);
    go(&["uninstall"]);
    assert_eq!(json(&f), mine, "卸掉后和原来一样");
    assert!(!t.path(".codex/hooks.json").exists() && !t.path(".cursor/hooks.json").exists());
}

/// 说明里的例子要真的能用，不然 Agent 照抄就错。
#[test]
fn example_in_the_writing_guide_passes_check() {
    let t = T::new();
    let o = t.run(&["guide", "write"], None).out;
    let y = o.split("```yaml\n").nth(1).unwrap();
    let f = t.path("x.yaml");
    fs::write(&f, y.split("```").next().unwrap()).unwrap();
    let o = t.run(&["check", f.to_str().unwrap(), "--strict"], None);
    assert_eq!(o.code, 0, "{}{}", o.out, o.err);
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

/// 包管理器装的，真实路径每次升级都变：外层给了固定写法就用它，再装一次也认得出是自己的。
#[test]
fn hooks_use_the_stable_name_when_given_one() {
    let stop = |bin: &str| {
        let mut t = T::new();
        fs::create_dir_all(t.path(".git")).unwrap();
        t.env.push(("FLOWMAP_BIN".into(), bin.into()));
        for _ in 0..2 {
            assert_eq!(t.run(&["install", "claude", "--statusline"], None).code, 0);
        }
        let v = json(&t.path(".claude/settings.json"));
        let stop = v["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 1, "装两次还是一条");
        stop[0]["hooks"][0]["command"].as_str().unwrap().to_owned()
    };
    let want = |b: &str| format!("command -v {b} >/dev/null 2>&1 && {b} hook stop || true");
    assert_eq!(stop("flowmap"), want("flowmap"));
    assert_eq!(stop("/opt/x/bin/flowmap"), want("/opt/x/bin/flowmap"));
    assert_eq!(stop("/my tools/flowmap"), want("'/my tools/flowmap'"));
    // 换个目录就找不到、以后认不出来的，不写进配置
    for bad in ["not-on-path/flowmap", "/opt/fm"] {
        assert!(!stop(bad).contains(bad));
    }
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

/// 任务书自己就说得清：哪条流程、给了什么、前面定了什么、用户说过什么。
#[test]
fn a_brief_stands_on_its_own() {
    let t = T::new();
    let top = json!({
        "inputs": {"type": "object", "properties": {
            "who": {"type": "string", "description": "写给谁看"}, "used": {"type": "string"}}},
        "nodes": [agent("a", json!({"name": "调研", "prompt": "查 {{inputs.used}}", "outputs": [{"name": "a", "path": "a.txt", "desc": "调研记录"}]})),
                  agent("b", json!({"name": "写稿"})), agent("c", json!({"name": "校对"}))],
        "edges": ["a -> b", "b -> c"]
    });
    let r = t
        .try_go(top, &["-i", "who=新同事", "-i", "used=价格"])
        .unwrap();
    let a = r.next().tasks.remove(0);
    let b = r.brief(&a);
    assert!(b.contains("流程「测试」· 做完交给：写稿"), "{b}");
    assert!(
        b.contains("who（写给谁看）：新同事") && !b.contains("used"),
        "{b}"
    );
    ok(r.submit(&a, &["--outcome", "human", "--summary", "含税还是不含税？"]));
    r.next();
    t.chat(&format!("答复 {} 都按含税价", r.code()));
    let a = r.next().tasks.remove(0);
    r.put("a.txt", "x");
    ok(r.submit(&a, &["--summary", "三家里乙最便宜"]));
    let b = r.brief(&r.next().tasks[0]);
    assert!(b.contains("- 调研：三家里乙最便宜"), "{b}");
    assert!(b.contains("用户在「调研」说过：都按含税价"), "{b}");
    assert!(b.contains("，调研记录"), "{b}");
}

/// 子 Agent 没交卷就结束：先拦两次，还是走了就把任务放回去；接连三个都这样才找用户。
#[test]
fn a_subagent_that_leaves_without_submitting() {
    let t = T::new();
    let r = t.go(json!([agent("a", json!({}))]), json!([]));
    let leave = |who: &str, first: &str| {
        let f = t.path(&format!("{who}.jsonl"));
        std::fs::write(&f, json!({"text": first}).to_string()).unwrap();
        let d = json!({"session_id": "s1", "cwd": t.path(""), "agent_id": who, "agent_transcript_path": f});
        let v = t.hook("substop", d);
        // 一秒内再来一次会当成同一个 hook 装了两份；把记下的时间拨回去，不用真等
        for f in fs::read_dir(r.dir.join("tasks/a-1")).into_iter().flatten() {
            let f = f.unwrap().path();
            if f.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("stop-")
            {
                let mut m = json(&f);
                m["at"] = json!(0);
                fs::write(&f, m.to_string()).unwrap();
            }
        }
        v
    };
    let n = r.next();
    let order = |n: &str| {
        let l = n.lines().find(|l| l.contains("brief.md")).unwrap();
        l.split('`').nth(1).unwrap().to_string()
    };
    let say = order(&n.text);
    assert_eq!(leave("other", "看看天气"), Value::Null);
    assert_eq!(
        leave("lead", &format!("flowmap next /x\n{say}")),
        Value::Null,
        "带着流程走的子 Agent 不归这里管"
    );
    for k in 1..=3 {
        let who = format!("w{k}");
        for _ in 0..2 {
            let v = leave(&who, &say);
            assert!(v["reason"].as_str().unwrap().contains("还没有交卷"), "{v}");
        }
        assert_eq!(leave(&who, &say), Value::Null, "提醒过两次就放它走");
        let n = r.next();
        if k < 3 {
            assert!(n.status == "do" && n.text.contains("新的"), "{}", n.text);
            assert!(r.brief("a#1").contains("可能有它的半成品"));
        } else {
            assert!(
                n.status == "ask" && n.text.contains("连续派了 3 次"),
                "{}",
                n.text
            );
        }
    }
}

/// 交卷被退回的原因写进任务书：中途换了人，接手的不用从头踩一遍。
#[test]
fn a_rejection_is_kept_for_whoever_takes_over() {
    let t = T::new();
    let r = t.go(json!([agent("a", json!({"maxSubmits": 2}))]), json!([]));
    let a = r.next().tasks.remove(0);
    assert!(r.submit(&a, &[]).unwrap_err().contains("缺少产物"));
    assert!(r.brief(&a).contains("最近一次交卷被退回的原因"));
    assert!(r.submit(&a, &[]).unwrap().contains("STOPPED"));
    r.next();
    t.chat(&format!("答复 {} 就写一行", r.code()));
    let b = r.brief(&r.next().tasks[0]);
    assert!(
        b.contains("上次没做成的原因") && b.contains("缺少产物 a") && b.contains("就写一行"),
        "{b}"
    );
}

/// Antigravity 的字段、回答格式、装到哪都和别家不同；多一个不认识的字段，整个回答会被丢掉。
#[test]
fn antigravity_speaks_its_own_format() {
    let mut t = T::new();
    t.env.push(("CLAUDE_CODE_SESSION_ID".into(), String::new()));
    t.env
        .push(("ANTIGRAVITY_CONVERSATION_ID".into(), "g1".into()));
    let r = t.go(json!([agent("a", json!({}))]), json!([]));
    let n = r.next();
    assert!(n.text.contains("invoke_subagent"), "{}", n.text);
    let base = |id: &str, more: Value| {
        let mut d = json!({"conversationId": id, "rootConversationId": "g1", "workspacePaths": [t.path("")], "cwd": t.path("")});
        d.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        d
    };
    let end = |why: &str, idle: bool| json!({"terminationReason": why, "fullyIdle": idle, "executionNum": 1});
    let none = json!({});
    assert_eq!(t.hook("stop", base("g1", end("USER_CANCELED", true))), none);
    assert_eq!(t.hook("stop", base("g1", end("NO_TOOL_CALL", false))), none);
    let v = t.hook("stop", base("g1", end("NO_TOOL_CALL", true)));
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert!(
        keys == ["decision", "reason"] && v["decision"] == "continue",
        "{v}"
    );

    let v = t.hook("session", base("g1", json!({})));
    assert!(v.to_string().contains("还在进行"), "{v}");
    assert_eq!(
        t.hook("session", base("g2", json!({}))),
        none,
        "不能叫子 Agent 去推进流程"
    );

    // 子 Agent 收工也走 Stop，按没交卷处理
    let log = t.path("sub.jsonl");
    let say = n.text.lines().find(|l| l.contains("brief.md")).unwrap();
    fs::write(&log, say.split('`').nth(1).unwrap()).unwrap();
    let mut d = base("g2", end("NO_TOOL_CALL", true));
    d["transcriptPath"] = json!(log);
    let v = t.hook("stop", d);
    assert!(v["reason"].as_str().unwrap().contains("还没有交卷"), "{v}");

    let call = |name: &str, args: Value| {
        t.hook(
            "pretool",
            base(
                "g1",
                json!({"toolCall": {"id": "1", "name": name, "args": args}}),
            ),
        )
    };
    let v = call("run_command", json!({"CommandLine": "flowmap hook prompt"}));
    assert_eq!(v["decision"], "deny");
    let v = call(
        "edit_file",
        json!({"TargetFile": "/w/.flowmap/runs/r/state.json"}),
    );
    assert_eq!(v["decision"], "deny");
    assert_eq!(
        call("run_command", json!({"CommandLine": "flowmap next"})),
        none
    );

    ok(r.submit("a#1", &["--outcome", "human", "--summary", "选哪个？"]));
    assert!(r.next().text.contains("ask_question"));
    let word = format!("答复 {} 选甲", r.code());
    let tell = |n: u32, who: &str| {
        t.hook(
            "prompt",
            base(who, json!({"invocationNum": n, "lastUserInput": word})),
        )
    };
    assert_eq!(tell(1, "g1"), none, "同一句话后面几次调用不再处理");
    assert_eq!(tell(0, "g2"), none, "子 Agent 收到的话不是用户说的");
    let v = tell(0, "g1");
    let said = v["injectSteps"][0]["systemMessage"]["systemMessage"].as_str();
    assert!(said.unwrap().contains("已记录"), "{v}");

    fs::create_dir_all(t.path(".git")).unwrap();
    let f = t.path(".agents/hooks.json");
    fs::create_dir_all(t.path(".agents")).unwrap();
    fs::write(&f, r#"{"mine":{"Stop":[]}}"#).unwrap();
    assert_eq!(t.run(&["install", "antigravity"], None).code, 0);
    let v = json(&f);
    assert!(v["mine"].is_object() && v["flowmap"]["Stop"][0]["command"].is_string());
    assert_eq!(
        v["flowmap"]["PreToolUse"][0]["matcher"],
        "run_command|write_file|edit_file|invoke_subagent"
    );
    assert!(
        t.run(&["install", "antigravity"], None)
            .out
            .contains("已是最新")
    );
    t.run(&["uninstall", "antigravity"], None);
    assert_eq!(json(&f), json!({"mine": {"Stop": []}}));
}

/// Cursor 在用户说话的那一刻只认放行和拦下。没记上时要让用户看见。
#[test]
fn cursor_approval_answers_in_its_format() {
    let mut t = T::new();
    t.env.push(("CURSOR_CONVERSATION_ID".into(), "c1".into()));
    let r = t.go(
        json!([{"id": "h", "type": "human", "ask": "行吗"}]),
        json!([]),
    );
    r.next();
    let c = r.code();
    let tell = |s: String| {
        t.hook("prompt", json!({"cursor_version": "3", "conversation_id": "c1", "workspace_roots": [t.path("")], "prompt": s}))
    };
    let v = tell(format!("重试 {c}"));
    assert!(
        v["continue"] == false && v["user_message"].as_str().unwrap().contains("没记上"),
        "{v}"
    );
    assert_eq!(tell(format!("批准 {c}")), json!({"continue": true}));
    assert_eq!(r.next().status, "ok");
}

/// 流程多了以后，按名字用：列得出来，起得来，坏的那个不影响别的。
#[test]
fn a_library_of_flows() {
    let t = T::new();
    fs::create_dir_all(t.path(".git")).unwrap();
    let run = |a: &[&str]| t.run(a, None);
    assert!(run(&["list"]).out.contains("还没有流程"));
    let o = run(&["new", "写周报"]);
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(run(&["new", "写周报"]).code, 2, "不覆盖已有的");
    let c = run(&["check", "--strict"]);
    assert!(
        c.code == 0 && !c.out.contains('?'),
        "模板自己要过得了检查：{}",
        c.out
    );
    let l = run(&["list"]).out;
    assert!(
        l.contains("写周报（flows/写周报.yaml）") && l.contains("topic（必填，要做的是什么）"),
        "{l}"
    );
    let o = run(&["start", "写周报", "-i", "topic=本周", "--no-wait"]);
    assert_eq!(o.code, 0, "{}", o.err);
    fs::write(t.path("flows/bad.yaml"), "format: flowmap/v1\nnodes: []\n").unwrap();
    let l = run(&["list"]).out;
    assert!(l.contains("✗ bad") && l.contains("写周报（"), "{l}");
    let c = run(&["check", "flows"]);
    assert!(
        c.code == 2 && c.out.contains("共 2 个：1 个用不了"),
        "{}",
        c.out
    );
    let e = run(&["start", "没有这个"]).err;
    assert!(e.contains("现有的：") && e.contains("写周报"), "{e}");
}

/// Codex 给子 Agent 派活时触发的是“用户说话”那个 hook，正好用来确认有人接手。
#[test]
fn a_codex_subagent_is_seen_when_it_starts() {
    let mut t = T::new();
    t.env.push(("CODEX_SESSION_ID".into(), "m".into()));
    t.env.push(("CODEX_THREAD_ID".into(), "m".into()));
    let r = t.go(json!([agent("a", json!({}))]), json!([]));
    let n = r.next();
    let l = n.text.lines().find(|l| l.contains("brief.md")).unwrap();
    let say = l.split('`').nth(1).unwrap();
    let cwd = t.path("");
    t.hook(
        "prompt",
        json!({"session_id": "m", "cwd": cwd, "agent_id": "w", "prompt": "别的事"}),
    );
    assert_eq!(r.next_in("0.3").status, "do");
    t.hook(
        "prompt",
        json!({"session_id": "m", "cwd": cwd, "agent_id": "w", "prompt": say}),
    );
    let n = r.next_in("0.3");
    assert!(
        n.status == "working" && n.text.contains("先用 wait 等它结束"),
        "{}",
        n.text
    );
}

/// 打回以后，还在做旧任务的子 Agent 会抢着写同一批文件：说清要停掉谁，只说一次。
#[test]
fn a_voided_subagent_is_called_off_once() {
    let t = T::new();
    let r = t.go(
        json!([
            agent("a", json!({})),
            agent("slow", json!({})),
            sh(
                "check",
                r#"grep -q 好 a.txt || echo '{"outcome":"rework","issues":["不对"]}' > "$FLOWMAP_RESULT_FILE""#,
                json!({"rejectTo": ["root"]})
            ),
            sh("root", "true", json!({})),
        ]),
        json!(["root -> a", "root -> slow", "a -> check"]),
    );
    let n = r.next();
    assert_eq!(n.tasks.len(), 2, "{}", n.text);
    let a = n.tasks.iter().find(|x| x.starts_with("a#")).unwrap();
    ok(r.finish(a, "坏"));
    let mut said = 0;
    for _ in 0..3 {
        let n = r.next_in("2");
        said += usize::from(n.text.contains("TaskStop"));
    }
    assert_eq!(said, 1);
    assert_eq!(r.state()["tasks"]["slow#1"]["recalled"], true);
}

/// 一问用户，主会话就停在那里：马上能派的活先派出去，再问。
#[test]
fn work_is_handed_out_before_asking() {
    let t = T::new();
    let r = t.go(
        json!([
            {"id": "h", "type": "human", "ask": "范围对吗"},
            sh("prep", "sleep 1", json!({})),
            agent("dev", json!({})),
        ]),
        json!(["prep -> dev"]),
    );
    let n = r.next();
    assert_eq!((n.status.as_str(), n.tasks.len()), ("do", 1), "{}", n.text);
    assert!(
        n.text.contains("范围对吗") && n.text.contains("子 Agent 起好就行"),
        "{}",
        n.text
    );
    assert!(!n.text.contains("不要直接在聊天里问"), "{}", n.text);
    // 手上已经有一个能派的，后面马上还有：先派手上的，问题压到都派完
    let r = t.go(
        json!([
            {"id": "h", "type": "human", "ask": "范围对吗"},
            agent("first", json!({})),
            sh("prep", "sleep 2", json!({})),
            agent("dev", json!({})),
        ]),
        json!(["prep -> dev"]),
    );
    let n = r.next();
    assert_eq!((n.status.as_str(), n.tasks.len()), ("do", 1), "{}", n.text);
    assert!(
        !n.text.contains("范围对吗") && n.text.contains("不用等它做完，马上运行"),
        "{}",
        n.text
    );
    let n = r.next();
    assert_eq!((n.status.as_str(), n.tasks.len()), ("do", 1), "{}", n.text);
    assert!(
        n.tasks[0].starts_with("dev#") && n.text.contains("范围对吗"),
        "{}",
        n.text
    );
    // 后面的 Agent 步骤要等人答了才有：不等，马上问
    let r = t.go(
        json!([
            {"id": "h", "type": "human", "ask": "范围对吗"},
            sh("slow", "sleep 20", json!({})),
            agent("dev", json!({})),
        ]),
        json!(["h -> dev", "slow -> dev"]),
    );
    let at = std::time::Instant::now();
    assert_eq!(r.next().status, "ask");
    assert!(at.elapsed() < Duration::from_secs(8));
    t.run(&["stop", r.id()], None);
}
