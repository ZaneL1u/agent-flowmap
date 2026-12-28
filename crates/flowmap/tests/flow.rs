//! 流程怎么走：确定性步骤、打回、等人、进程被杀。
// 测试里直接传 json!(…) 更好读
#![allow(clippy::needless_pass_by_value)]

mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::process::Command;
use std::time::Duration;

fn pgrep(p: &str) -> Vec<i32> {
    let o = Command::new("pgrep").args(["-f", p]).output().unwrap();
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| l.parse().ok())
        .collect()
}

fn kill_driver(r: &R) {
    let v = pgrep(&format!("_drive {}", r.id()));
    assert!(!v.is_empty());
    for p in &v {
        drop(Command::new("kill").args(["-9", &p.to_string()]).status());
    }
    std::thread::sleep(Duration::from_millis(200));
}

fn started(r: &R, file: &str) {
    wait_for("脚本跑起来", || !r.read(file).is_empty());
    std::thread::sleep(Duration::from_millis(100));
}

#[test]
fn scripts_only_run_to_end() {
    let t = T::new();
    let schema = json!({"type": "object", "properties": {"n": {"type": "integer"}}});
    let r = t
        .try_go(
            json!({
                "inputs": {"type": "object", "required": ["n"], "properties": {"n": {"type": "integer"}}}, "outputs": ["b"],
                "nodes": [
                    sh("a", "printf '{\"n\":%s}' \"$FLOWMAP_INPUT_N\" > a.json", json!({"outputs": [{"name": "a", "path": "a.json", "schema": schema}]})),
                    sh("b", "import json,os;a=json.load(open(json.load(open(os.environ['FLOWMAP_ARTIFACTS']))['a']));open('b.txt','w').write(str(a['n']*2))", json!({"shell": "python", "outputs": [{"name": "b", "path": "b.txt"}]})),
                ],
                "edges": ["a -> b"],
            }),
            &["-i", "n=21"],
        )
        .unwrap();
    let n = r.next();
    assert_eq!(n.status, "ok", "{}", n.text);
    assert_eq!(r.read("b.txt"), "42");
    assert!(n.text.contains("b.txt"));
}

#[test]
fn bad_input_starts_nothing() {
    let t = T::new();
    let top = json!({"inputs": {"type": "object", "required": ["n"]}, "nodes": [sh("a", "true", json!({}))]});
    assert!(t.try_go(top, &[]).err().unwrap().contains("缺少字段 n"));
    assert!(!t.path(".flowmap/runs").exists());
}

#[test]
fn input_is_never_shell_code() {
    let t = T::new();
    let r = t
        .try_go(
            json!({"nodes": [sh("a", "echo \"$FLOWMAP_INPUT_X\" > a.txt", json!({}))]}),
            &["-i", "x=$(touch pwned); `touch pwned`"],
        )
        .unwrap();
    assert_eq!(r.next().status, "ok");
    assert!(!r.work.join("pwned").exists());
}

#[test]
fn routes_and_skip() {
    let t = T::new();
    let r = t.go(
        json!([sh("a", "echo '{\"route\":\"big\"}' > \"$FLOWMAP_RESULT_FILE\"", json!({})), sh("s", "true", json!({})), sh("b", "true", json!({})), sh("end", "true", json!({"join": "any"}))]),
        json!([{"from": "a", "to": "s", "when": {"route": ["small"]}}, {"from": "a", "to": "b", "when": {"route": ["big"]}}, "s -> end", "b -> end"]),
    );
    assert_eq!(r.next().status, "ok");
    let st = r.state();
    let got: Vec<&str> = ["a", "s", "b", "end"]
        .iter()
        .map(|k| st["nodes"][k]["status"].as_str().unwrap())
        .collect();
    assert_eq!(got, ["ok", "skipped", "ok", "ok"]);
}

#[test]
fn script_failure_retries_then_stops() {
    let t = T::new();
    let r = t.go(
        json!([
            sh(
                "a",
                "echo x >> n; echo 坏了 >&2; exit 3",
                json!({"retries": 2})
            ),
            sh("b", "true", json!({}))
        ]),
        json!(["a -> b"]),
    );
    let n = r.next();
    assert!(
        n.status == "failed" && n.text.contains("坏了") && n.text.contains("退出码 3"),
        "{}",
        n.text
    );
    assert_eq!(r.read("n").lines().count(), 3);
    assert_eq!(r.state()["nodes"]["b"]["status"], "pending");
}

#[test]
fn timeout_kills_whole_process_group() {
    let t = T::new();
    let r = t.go(
        json!([sh(
            "a",
            "sleep 77 & echo $! > pid; sleep 77",
            json!({"timeout": 0.6})
        )]),
        json!([]),
    );
    assert_eq!(r.next().status, "failed");
    let pid = r.read("pid");
    wait_for("子进程也停掉", || {
        !Command::new("kill")
            .args(["-0", pid.trim()])
            .output()
            .unwrap()
            .status
            .success()
    });
}

#[test]
fn http_node_and_secrets() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let got = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let (mut buf, mut b) = (String::new(), [0u8; 4096]);
        while !buf.contains("条\"}") {
            let n = s.read(&mut b).unwrap();
            buf += &String::from_utf8_lossy(&b[..n]);
        }
        s.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\n{\"id\": 7}",
        )
        .unwrap();
        buf
    });
    let mut t = T::new();
    let top = json!({"nodes": [{
        "id": "h", "type": "http", "outputs": [{"name": "r", "path": "r.json", "schema": {"type": "object", "required": ["id"]}}],
        "request": {"url": format!("http://127.0.0.1:{port}/ok"), "headers": {"Authorization": "Bearer {{secret.HOOK_TOKEN}}"}, "body": {"list": "{{inputs.l}}", "t": "共 {{inputs.n}} 条"}},
    }]});
    let args = ["-i", "l=[1,2]", "-i", "n=2"];
    assert!(
        t.try_go(top.clone(), &args)
            .err()
            .unwrap()
            .contains("HOOK_TOKEN")
    );
    t.env.push(("HOOK_TOKEN".into(), "tok-123456".into()));
    let r = t.try_go(top, &args).unwrap();
    let n = r.next();
    assert_eq!(n.status, "ok", "{}", n.text);
    let req = got.join().unwrap();
    assert!(
        req.starts_with("POST /ok")
            && req.contains("Bearer tok-123456")
            && req.contains(r#"{"list":[1,2],"t":"共 2 条"}"#),
        "{req}"
    );
    assert!(!grep(&r.dir, "tok-123456"));
}

fn grep(d: &std::path::Path, s: &str) -> bool {
    fs::read_dir(d).unwrap().flatten().any(|e| {
        let p = e.path();
        if p.is_dir() {
            grep(&p, s)
        } else {
            String::from_utf8_lossy(&fs::read(p).unwrap_or_default()).contains(s)
        }
    })
}

#[test]
fn secret_is_masked_in_logs() {
    let mut t = T::new();
    t.env.push(("KEY_X".into(), "very-secret-value".into()));
    let r = t.go(
        json!([sh(
            "a",
            "echo \"用 $KEY_X\"; exit 1",
            json!({"secrets": ["KEY_X"]})
        )]),
        json!([]),
    );
    assert!(r.next().text.contains("***"));
    assert!(!grep(&r.dir, "very-secret-value"));
}

#[test]
fn next_repeats_without_side_effects() {
    let t = T::new();
    let r = t.go(
        json!([agent("a", json!({})), agent("b", json!({}))]),
        json!(["a -> b"]),
    );
    let (x, y) = (r.next(), r.next_in("0.3"));
    assert!(x.tasks == ["a#1"] && y.tasks == ["a#1"]);
    assert!(x.text.contains("新的") && y.status == "do", "{}", y.text);
    // 提示词给过，不等于有人接手：上次的输出可能没人看到，不能说“还在做”
    assert!(y.text.contains("还没看到有子 Agent 接手"), "{}", y.text);
    let say = x.text.lines().find(|l| l.contains("brief.md")).unwrap();
    t.hook(
        "pretool",
        json!({"session_id": "s1", "cwd": t.path(""), "tool_name": "Agent", "tool_input": {"prompt": say}}),
    );
    let z = r.next_in("0.3");
    assert!(
        z.status == "working" && z.text.contains("不要另起一个"),
        "{}",
        z.text
    );
    assert_eq!(r.state()["tasks"].as_object().unwrap().len(), 1);
}

#[test]
fn rework_carries_reason_and_voids_old_work() {
    let t = T::new();
    let test = r#"grep -q 修好 dev.txt || echo '{"outcome":"rework","issues":[{"title":"登录按钮没反应","detail":"点了之后 500"}]}' > "$FLOWMAP_RESULT_FILE""#;
    let r = t.go(
        json!([agent("dev", json!({})), sh("test", test, json!({"rejectTo": ["dev"]})), agent("doc", json!({})),
            {"id": "rev", "type": "agent", "prompt": "评", "verdict": true, "readOnly": true, "rejectTo": ["dev"], "accept": ["能登录"]}]),
        json!(["dev -> test", "dev -> doc", "test -> rev", "doc -> rev"]),
    );
    ok(r.finish(&r.next().tasks[0], "初版"));
    wait_for("打回", || !r.events("node.rework").is_empty());
    assert!(r.next().tasks.contains(&"dev#2".into()));
    assert!(r.brief("dev#2").contains("登录按钮没反应：点了之后 500"));
    if r.state()["tasks"].get("doc#1").is_some() {
        refused(r.finish("doc#1", "基于旧代码写的"), "作废");
    }
    ok(r.finish("dev#2", "修好"));
    let mut rev = None;
    for _ in 0..4 {
        for x in r.next().tasks {
            if x.starts_with("doc") {
                ok(r.finish(&x, "新文档"));
            } else {
                rev = Some(x);
            }
        }
        if rev.is_some() {
            break;
        }
    }
    ok(r.submit(&rev.unwrap(), &["--accept", &answers(&["a1"])]));
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.events("node.rework").len(), 1);
}

#[test]
fn rework_limit_then_human() {
    let t = T::new();
    let r = t.go(
        json!([
            agent("dev", json!({"maxReworks": 1})),
            sh(
                "test",
                "echo 还是红的; exit 1",
                json!({"onFail": "rework", "rejectTo": ["dev"]})
            ),
            sh("ship", "touch shipped", json!({}))
        ]),
        json!(["dev -> test", "test -> ship"]),
    );
    ok(r.finish(&r.next().tasks[0], "1"));
    ok(r.finish(&r.next().tasks[0], "2"));
    let n = r.next();
    assert!(
        n.status == "ask" && n.text.contains("已返工 1 次") && n.text.contains("还是红的"),
        "{}",
        n.text
    );
    let c = r.code();
    assert!(
        t.chat(&format!("答复 {c} x"))
            .to_string()
            .contains("这里只能")
    );
    t.chat(&format!("继续 {c} 看一下时区"));
    let n = r.next();
    assert!(r.brief(&n.tasks[0]).contains("看一下时区"));
    ok(r.finish(&n.tasks[0], "3"));
    assert_eq!(r.next().status, "ask");
    t.chat(&format!("批准 {}", r.code()));
    assert_eq!(r.next().status, "ok");
    assert!(r.work.join("shipped").exists());
}

#[test]
fn foreach_redoes_only_named_items() {
    let t = T::new();
    let check = "import json,os;bad=[k for k in ('home','my page','set') if '坏' in open(f'p/{k}.txt').read()];json.dump({'outcome':'rework' if bad else 'pass','issues':[{'item':k,'title':k+' 不对'} for k in bad]},open(os.environ['FLOWMAP_RESULT_FILE'],'w'))";
    let r = t.go(
        json!([
            sh("plan", r#"echo '{"pages":[{"key":"home"},{"key":"my page"},{"key":"set"}]}' > plan.json"#, json!({"outputs": [{"name": "plan", "path": "plan.json"}]})),
            agent("dev", json!({"forEach": {"items": "plan#/pages", "parallel": 2}, "prompt": "做页面 {{item.key}}", "outputs": [{"name": "page", "path": "p/{{item.key}}.txt"}]})),
            sh("check", check, json!({"shell": "python", "rejectTo": ["dev"]})),
        ]),
        json!(["plan -> dev", "dev -> check"]),
    );
    let mut made = vec![];
    for _ in 0..12 {
        let n = r.next();
        if n.status == "ok" {
            break;
        }
        assert!(n.tasks.len() <= 2, "{}", n.text);
        for x in n.tasks {
            let item = r.state()["tasks"][&x]["item"].as_str().unwrap().to_string();
            r.put(
                &format!("p/{item}.txt"),
                if x == "dev[my page]#1" { "坏" } else { "好" },
            );
            ok(r.submit(&x, &[]));
            made.push(x);
        }
    }
    made.sort();
    assert_eq!(
        made,
        [
            "dev[home]#1",
            "dev[my page]#1",
            "dev[my page]#2",
            "dev[set]#1"
        ]
    );
    assert!(r.brief("dev[my page]#2").contains("my page 不对"));
    let st = r.state();
    let arts: Vec<&String> = st["artifacts"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| k.starts_with("page"))
        .collect();
    assert_eq!(arts.len(), 3);
}

fn gate(t: &T) -> R<'_> {
    t.go(
        json!([sh("a", "echo 报告 > r.md", json!({"outputs": [{"name": "r", "path": "r.md"}]})), {"id": "ok", "type": "human", "ask": "可以发布吗", "show": ["r"], "rejectTo": ["a"]}, sh("z", "touch shipped", json!({}))]),
        json!(["a -> ok", "ok -> z"]),
    )
}

#[test]
fn agent_cannot_approve() {
    let t = T::new();
    let r = gate(&t);
    let (n, c) = (r.next(), r.code());
    assert!(
        n.status == "ask"
            && n.text.contains("可以发布吗")
            && n.text.contains("r.md")
            && n.text.contains(&c)
    );
    let o = t.run(&["decide", r.id(), &c, "批准", "--text", ""], None);
    assert!(o.code == 2 && o.err.contains("只能由用户做"));
    let bash = |c: String| {
        t.hook(
            "pretool",
            json!({"tool_name": "Bash", "tool_input": {"command": c}}),
        )
    };
    let edit = |f: std::path::PathBuf| {
        t.hook(
            "pretool",
            json!({"tool_name": "Write", "tool_input": {"file_path": f}}),
        )
    };
    assert_eq!(
        bash(format!("{BIN} decide {} {c} 批准", r.id()))["hookSpecificOutput"]["permissionDecision"],
        "deny"
    );
    assert!(bash(format!("{BIN} next {}", r.id())).is_null());
    assert!(!edit(r.dir.join("state.json")).is_null());
    assert!(edit(r.work.join("a.txt")).is_null());
    assert!(!r.work.join("shipped").exists());
}

#[test]
fn user_approves_in_chat() {
    let t = T::new();
    let r = gate(&t);
    r.next();
    let c = r.code();
    for miss in [
        "批准 zzzz".into(),
        "这个批准吗".into(),
        format!("我还没想好要不要批准 {c}"),
        "继续".into(),
    ] {
        assert!(t.chat(&miss).is_null(), "{miss}");
    }
    assert!(
        t.hook(
            "prompt",
            json!({"session_id": "other", "cwd": t.path(""), "prompt": format!("批准 {c}")})
        )
        .is_null()
    );
    assert!(
        t.chat(&format!("打回 {c}"))
            .to_string()
            .contains("请写明原因")
    );
    t.chat(&format!("打回 {c}：数字不对"));
    r.next();
    let new = r.code();
    assert_ne!(new, c);
    assert!(t.chat(&format!("批准 {c}")).is_null(), "旧代码批不了新一轮");
    assert!(
        t.chat(&format!("批准 {new}"))
            .to_string()
            .contains("已记录")
    );
    assert_eq!(r.next().status, "ok");
    assert!(r.events("human.decided").iter().all(|e| e["via"] == "chat"));
}

#[test]
fn stop_hook() {
    let t = T::new();
    let r = t.go(
        json!([agent("a", json!({})), {"id": "h", "type": "human"}]),
        json!(["a -> h"]),
    );
    let a = r.next().tasks.remove(0);
    let d = json!({"session_id": "s1", "cwd": t.path("")});
    assert!(
        t.hook("stop", json!({"session_id": "别的会话", "cwd": t.path("")}))
            .is_null()
    );
    let got: Vec<bool> = (0..5)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(1050)); // 隔得太近会当成同一个 hook 装了两份
            !t.hook("stop", d.clone()).is_null()
        })
        .collect();
    assert_eq!(
        got,
        [true, true, true, false, false],
        "没进展就放行，不死循环"
    );
    assert!(t.hook("session", d.clone()).to_string().contains("next"));
    ok(r.finish(&a, "x"));
    r.next();
    assert!(t.hook("stop", d.clone()).is_null(), "等人时可以结束这一轮");
    t.chat(&format!("批准 {}", r.code()));
    r.next();
    assert!(t.hook("stop", d.clone()).is_null() && t.hook("session", d).is_null());
    assert_eq!(t.run(&["hook", "stop"], Some("不是 json")).code, 0);
}

#[test]
fn driver_killed_midway() {
    let t = T::new();
    let r = t.go(
        json!([sh(
            "a",
            "echo x >> n; [ -f again ] || { touch again; echo $$ > pid; sleep 30; }; echo 完 > a.txt",
            json!({"outputs": [{"name": "a", "path": "a.txt"}]})
        )]),
        json!([]),
    );
    started(&r, "pid");
    kill_driver(&r);
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("n").lines().count(), 2);
    let pid = r.read("pid");
    let left = Command::new("kill")
        .args(["-0", pid.trim()])
        .output()
        .unwrap();
    assert!(!left.status.success(), "上一轮的残留进程要先停掉");
    assert_eq!(r.events("task.interrupted").len(), 1);
}

#[test]
fn unrepeatable_step_asks_after_crash() {
    let t = T::new();
    let r = t.go(
        json!([sh("pay", "echo x >> n; sleep 30", json!({"once": true}))]),
        json!([]),
    );
    started(&r, "n");
    kill_driver(&r);
    let n = r.next();
    assert!(
        n.status == "ask" && n.text.contains("不确定有没有生效"),
        "{}",
        n.text
    );
    assert_eq!(r.read("n").lines().count(), 1);
}

#[test]
fn stop_and_resume() {
    let t = T::new();
    let r = t.go(
        json!([
            sh(
                "a",
                "[ -f again ] || { echo 1 > again; sleep 30; }",
                json!({})
            ),
            agent("b", json!({}))
        ]),
        json!(["a -> b"]),
    );
    started(&r, "again");
    assert_eq!(t.run(&["stop", r.id()], None).code, 0);
    assert_eq!(r.next().status, "stopped");
    assert_eq!(t.run(&["resume", r.id()], None).code, 0);
    assert_eq!(r.next().tasks, ["b#1"]);
}

#[test]
fn retry_from_failed() {
    let t = T::new();
    let r = t.go(
        json!([
            sh("a", "echo x >> n", json!({})),
            sh("b", "test -f fixed", json!({})),
            sh("c", "true", json!({}))
        ]),
        json!(["a -> b", "b -> c"]),
    );
    assert_eq!(r.next().status, "failed");
    r.put("fixed", "1");
    assert_eq!(t.run(&["retry", r.id(), "b"], None).code, 0);
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("n").lines().count(), 1);
}

#[test]
fn a_flow_finds_the_scripts_beside_it() {
    let t = T::new();
    std::fs::write(t.path("beside.sh"), "echo ok").unwrap();
    let r = t.go(
        json!([sh(
            "a",
            "bash \"$FLOWMAP_FLOW_DIR/beside.sh\" > a.txt",
            json!({"accept": [{"text": "标准里也找得到", "run": "test -f \"$FLOWMAP_FLOW_DIR/beside.sh\""}]})
        )]),
        json!([]),
    );
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("a.txt"), "ok\n");
}

#[test]
fn stage_from_file_and_inline() {
    let t = T::new();
    t.map(
        "sub.json",
        json!({"nodes": [sh("w", "echo \"$FLOWMAP_INPUT_WHO\" > w.txt", json!({"outputs": [{"name": "w", "path": "w.txt"}]}))]}),
    );
    let r = t
        .try_go(
            json!({
                "nodes": [
                    sh("a", "true", json!({})),
                    {"id": "s", "type": "stage", "ref": "sub.json", "with": {"who": "{{inputs.name}}"}},
                    {"id": "in", "type": "stage", "nodes": [sh("x", "cat w.txt > x.txt", json!({}))]},
                ],
                "edges": ["a -> s", "s -> in"],
            }),
            &["-i", "name=小光"],
        )
        .unwrap();
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("x.txt"), "小光\n");
}

#[test]
fn unattended_agent_command() {
    let t = T::new();
    let fake = r#"cat > got.md; echo 1 > a.txt; "$FLOWMAP" submit "$FLOWMAP_RUN" "$FLOWMAP_TASK" --summary 自动做完"#;
    let top = json!({"nodes": [agent("a", json!({})), sh("b", "cat a.txt", json!({}))], "edges": ["a -> b"]});
    let r = t.try_go(top, &["--agent-cmd", fake]).unwrap();
    assert_eq!(r.next().status, "ok");
    assert!(r.read("got.md").contains("做 a"));
    let r = t
        .try_go(
            json!({"nodes": [agent("a", json!({}))]}),
            &["--agent-cmd", "echo 我做完了"],
        )
        .unwrap();
    let n = r.next();
    assert!(n.status == "failed" && n.text.contains("没有交卷"));
}

#[test]
fn check_reports_everything_at_once() {
    let t = T::new();
    let f = t.map("bad.json", json!({"nodes": [sh("b", "true", json!({"rejectTo": ["c"], "typo": 1})), sh("c", "true", json!({})), {"id": "d", "type": "magic"}], "edges": ["b -> c", "c -> x"]}));
    let e = t.run(&["check", f.to_str().unwrap()], None).err;
    assert!(
        ["不认识字段 typo", "magic", "不存在的节点"]
            .iter()
            .all(|x| e.contains(x)),
        "{e}"
    );
    let f = t.map("bad.json", json!({"nodes": [{"id": "a", "type": "agent", "prompt": "x"}, sh("b", "true", json!({"rejectTo": ["c"]})), sh("c", "true", json!({}))], "edges": ["a -> b", "b -> c"]}));
    let e = t.run(&["check", f.to_str().unwrap()], None).err;
    assert!(
        e.contains("没有写验收标准") && e.contains("不在它上游") && e.lines().count() == 3,
        "{e}"
    );
}

#[test]
fn two_drivers_never_run_twice() {
    let t = T::new();
    let nodes: Vec<Value> = (0..6)
        .map(|i| sh(&format!("n{i}"), "echo x >> n; sleep 0.1", json!({})))
        .collect();
    let r = t.go(json!(nodes), json!([]));
    let ps: Vec<_> = (0..6)
        .map(|_| Command::new(BIN).args(["_drive", r.id()]).spawn().unwrap())
        .collect();
    for mut p in ps {
        assert!(p.wait().unwrap().success());
    }
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("n").lines().count(), 6);
}

#[test]
fn engine_crash_is_visible() {
    let t = T::new();
    let r = t.go(
        json!([agent("a", json!({})), agent("b", json!({}))]),
        json!(["a -> b"]),
    );
    let a = r.next().tasks.remove(0);
    ok({
        // 让引擎写不出下一份任务书
        fs::rename(r.dir.join("tasks"), r.dir.join("tasks.bak")).unwrap();
        fs::write(r.dir.join("tasks"), "").unwrap();
        r.finish(&a, "x")
    });
    wait_for("引擎出错被记下来", || {
        r.state()["status"] == "failed"
    });
    let o = t.run(&["next", r.id()], None);
    assert!(o.code == 1 && o.out.contains("引擎出错"), "{}", o.out);
    fs::remove_file(r.dir.join("tasks")).unwrap();
    fs::rename(r.dir.join("tasks.bak"), r.dir.join("tasks")).unwrap();
    assert_eq!(t.run(&["retry", r.id(), "b"], None).code, 0);
    assert!(r.next().tasks[0].starts_with("b#"));
}

#[test]
fn without_edges_steps_run_in_written_order() {
    let t = T::new();
    let r = t
        .try_go(json!({"nodes": [sh("a", "sleep 0.2; echo 1 > a.txt", json!({})), sh("b", "cat a.txt > b.txt", json!({}))]}), &[])
        .unwrap();
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("b.txt"), "1\n");
}

#[test]
fn artifact_content_in_templates() {
    let t = T::new();
    let made =
        json!({"outputs": [{"name": "plan", "path": "p.json"}, {"name": "note", "path": "n.md"}]});
    let top = |ask: &str| {
        json!({"nodes": [
            sh("a", "echo '{\"title\": \"登录\"}' > p.json; echo '第一行 \"引号\"' > n.md", made.clone()),
            {"id": "h", "type": "human", "ask": ask},
        ]})
    };
    let r = t
        .try_go(
            top("上线「{{artifacts.plan.title}}」？{{artifacts.note}}"),
            &[],
        )
        .unwrap();
    let n = r.next();
    assert!(
        n.text.contains("上线「登录」？第一行 \"引号\""),
        "{}",
        n.text
    );
    let e = t.try_go(top("{{artifacts.nope}}"), &[]).err().unwrap();
    assert!(e.contains("{{artifacts.nope}} 没有上游节点产出"), "{e}");
}
