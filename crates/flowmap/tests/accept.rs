//! 验收标准：谁来验、开工前看得到、一条都不能漏、没达到就回到该改的那一步。
// 测试里直接传 json!(…) 更好读
#![allow(clippy::needless_pass_by_value)]

mod common;
use common::*;
use serde_json::{Value, json};

fn repo(t: &T) -> String {
    let w = t.path("ws");
    std::fs::create_dir_all(w.join("src")).unwrap();
    std::fs::write(w.join("src/x.py"), "1").unwrap();
    std::fs::write(w.join("conf.py"), "1").unwrap();
    git(&w, &["init", "-q"]);
    git(&w, &["add", "."]);
    git(&w, &["commit", "-qm", "x"]);
    w.display().to_string()
}

#[test]
fn agent_cannot_skip_or_fake() {
    let t = T::new();
    let schema = json!({"type": "object", "required": ["title"], "properties": {"title": {"type": "string", "minLength": 2}}});
    let r = t.go(
        json!([
            agent("a", json!({"outputs": [{"name": "a", "path": "a.json", "schema": schema}], "accept": [{"text": "单测都过", "run": "test -f fixed || { echo 用例3失败; exit 1; }"}]})),
            agent("b", json!({})),
        ]),
        json!(["a -> b"]),
    );
    let n = r.next();
    let a = &n.tasks[0];
    assert!(
        !n.text.contains("做 b") && !r.brief(a).contains("做 b"),
        "只看得到手里这一步"
    );
    refused(r.submit("b#1", &[]), "没有任务");
    refused(r.submit(a, &[]), "缺少产物");
    refused(r.submit("a-1", &[]), "缺少产物"); // 照着任务书路径抄来的目录名也认
    r.put("a.json", r#"{"title":"x"}"#);
    refused(r.submit(a, &[]), "至少 2 个字");
    r.put("a.json", r#"{"title":"标题"}"#);
    refused(r.submit(a, &[]), "用例3失败");
    assert_eq!(r.state()["nodes"]["b"]["status"], "pending");
    r.put("fixed", "1");
    ok(r.submit(a, &[]));
    ok(r.submit(a, &[]));
    assert_eq!(r.next().tasks, ["b#1"]);
}

#[test]
fn every_criterion_needs_evidence() {
    let t = T::new();
    let r = t
        .try_go(
        json!({"nodes": [agent(
            "a",
            json!({"accept": [{"id": "len", "text": "正文不少于 {{inputs.min}} 字"}, {"id": "src", "text": "每个数字都有出处"}]})
        )]}),
        &["-i", "min=300"],
    ).unwrap();
    let a = r.next().tasks.remove(0);
    let b = r.brief(&a);
    assert!(b.contains("[len] 正文不少于 300 字") && b.contains("\"src\""));
    refused(r.finish(&a, "x"), "--accept");
    refused(
        r.submit(&a, &["--accept", &answers(&["len"])]),
        "标准 src「每个数字都有出处」没有给结论",
    );
    refused(
        r.submit(
            &a,
            &[
                "--accept",
                r#"{"len":{"ok":true,"evidence":"好"},"src":{"ok":true,"evidence":"逐个核对过"}}"#,
            ],
        ),
        "没有写证据",
    );
    refused(
        r.submit(&a, &["--accept", r#"{"len":{"ok":false,"evidence":"只有 200 字"},"src":{"ok":true,"evidence":"逐个核对过"}}"#]),
        "还没达到",
    );
    refused(
        r.submit(&a, &["--accept", &answers(&["len", "src", "zzz"])]),
        "没有 id 为 zzz",
    );
    ok(r.submit(&a, &["--accept", &answers(&["len", "src"])]));
    let n = r.next();
    assert!(
        n.status == "ok" && n.text.contains("验收标准达到 2 条（执行者自证 2）"),
        "{}",
        n.text
    );
    let rep = t.run(&["report", r.id()], None).out;
    assert!(
        rep.contains("正文不少于 300 字") && rep.contains("没有别人复核"),
        "{rep}"
    );
}

/// 任务书里印的交卷命令，原样粘贴只该因为没填证据被拒；填了就能过。
#[test]
fn printed_command_works_after_filling_evidence() {
    let t = T::new();
    let r = t.go(
        json!([agent("a", json!({"accept": ["结论写在第一段"]}))]),
        json!([]),
    );
    let a = r.next().tasks.remove(0);
    r.put("a.txt", "x");
    let b = r.brief(&a);
    let i = b.find("```bash\n").unwrap() + 8;
    let cmd = &b[i..i + b[i..].find("\n```").unwrap()];
    let sh = |c: &str| {
        std::process::Command::new("bash")
            .args(["-c", c])
            .output()
            .unwrap()
    };
    assert!(String::from_utf8_lossy(&sh(cmd).stderr).contains("没有写证据"));
    let o = sh(&cmd.replace(
        "<写证据：看了什么、跑了什么、结果是什么>",
        "看了第一段，开头就是结论",
    ));
    assert!(
        String::from_utf8_lossy(&o.stdout).starts_with("ACCEPTED"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

fn stage(accept: Value) -> Value {
    json!({
        "nodes": [
            {"id": "make", "type": "stage", "name": "写文章", "goal": "读者三分钟看懂", "accept": accept,
             "nodes": [agent("draft", json!({})), agent("polish", json!({}))], "edges": ["draft -> polish"]},
            sh("ship", "touch shipped", json!({})),
        ],
        "edges": ["make -> ship"],
    })
}

#[test]
fn stage_gate_checks_then_reviews_then_asks() {
    let t = T::new();
    // 5 个汉字加换行是 16 字节。不用 wc -m：它数出来的字数跟着系统的 locale 变
    let r = t
        .try_go(
            stage(json!([
                {"id": "n", "text": "标题不超过 5 个字", "run": "test $(head -1 make/polish.txt 2>/dev/null || head -1 polish.txt | wc -c) -le 16", "fix": "polish"},
                {"id": "fact", "text": "没有编造的数字", "fix": "draft"},
                {"id": "tone", "text": "读起来像人写的", "fix": "polish"},
                {"id": "boss", "text": "可以对外发", "by": "human", "fix": "draft"},
            ])),
            &[],
        )
        .unwrap();
    let d = r.next().tasks.remove(0);
    let b = r.brief(&d);
    assert!(
        b.contains("读者三分钟看懂")
            && b.contains("没有编造的数字（独立评审）")
            && b.contains("可以对外发（用户）"),
        "{b}"
    );
    assert!(!b.contains("读起来像人写的"), "归别的步骤改的标准不塞给它");
    ok(r.finish(&d, "稿"));
    let p = r.next().tasks.remove(0);
    assert!(r.brief(&p).contains("读起来像人写的（独立评审）"));
    ok(r.finish(&p, "一个特别特别长的标题"));

    // 引擎先验：标题太长，直接回到 polish，不浪费评审
    let p = r.next().tasks.remove(0);
    assert_eq!(p, "make/polish#2");
    assert!(r.brief(&p).contains("没达到：标题不超过 5 个字"));
    ok(r.finish(&p, "短标题"));

    // 独立评审：两条不过，分别归 draft 和 polish，回到更靠上游的 draft，各自看到各自的问题
    let v = r.next().tasks.remove(0);
    assert_eq!(v, "make/$review#1");
    let b = r.brief(&v);
    assert!(
        b.contains("[fact] 没有编造的数字")
            && !b.contains("可以对外发")
            && b.contains("不要改动工作目录里的任何文件"),
        "{b}"
    );
    refused(
        r.submit(&v, &["--accept", &answers(&["fact"])]),
        "标准 tone",
    );
    let no = r#"{"fact":{"ok":false,"evidence":"第二段的 37% 查不到出处"},"tone":{"ok":false,"evidence":"三段都以“首先”开头"}}"#;
    ok(r.submit(&v, &["--accept", no]));
    let d = r.next().tasks.remove(0);
    assert_eq!(d, "make/draft#2");
    let b = r.brief(&d);
    assert!(
        b.contains("第二段的 37% 查不到出处") && !b.contains("首先"),
        "{b}"
    );
    ok(r.finish(&d, "稿2"));
    let p = r.next().tasks.remove(0);
    assert!(r.brief(&p).contains("三段都以“首先”开头"));
    ok(r.finish(&p, "短标题"));
    let v = r.next().tasks.remove(0);
    ok(r.submit(&v, &["--accept", &answers(&["fact", "tone"])]));

    // 用户最后验，看得到前面谁验过什么
    let n = r.next();
    assert!(
        n.status == "ask"
            && n.text.contains("可以对外发")
            && n.text.contains("✓ 没有编造的数字（独立评审"),
        "{}",
        n.text
    );
    assert!(!r.work.join("shipped").exists());
    t.chat(&format!("批准 {}", r.code()));
    let n = r.next();
    assert!(
        n.status == "ok"
            && n.text.contains("引擎跑命令 3")
            && n.text.contains("独立评审 2")
            && n.text.contains("用户 1"),
        "{}",
        n.text
    );
}

#[test]
fn step_can_ask_for_outside_review() {
    let t = T::new();
    let r = t.go(
        json!([
            agent(
                "a",
                json!({"accept": [{"text": "口径和财务一致", "by": "review"}]})
            ),
            sh("z", "touch z", json!({}))
        ]),
        json!(["a -> z"]),
    );
    let a = r.next().tasks.remove(0);
    assert!(r.brief(&a).contains("口径和财务一致（独立评审）"));
    ok(r.finish(&a, "x"));
    let v = r.next().tasks.remove(0);
    assert_eq!(v, "a~review#1");
    assert!(!r.work.join("z").exists());
    ok(r.submit(
        &v,
        &[
            "--accept",
            r#"{"a1":{"ok":false,"evidence":"含税和不含税混用了"}}"#,
        ],
    ));
    let a = r.next().tasks.remove(0);
    assert!(a == "a#2" && r.brief(&a).contains("含税和不含税混用了"));
}

#[test]
fn review_can_name_items() {
    let t = T::new();
    let r = t.go(
        json!([
            sh("list", "echo '[\"a\",\"b\"]' > l.json", json!({"outputs": [{"name": "l", "path": "l.json"}]})),
            agent("page", json!({"forEach": {"items": "l"}, "outputs": [{"name": "p", "path": "{{item.key}}.txt"}], "accept": [{"text": "图片都能打开", "by": "review"}]})),
        ]),
        json!(["list -> page"]),
    );
    for x in r.next().tasks {
        r.put(
            &format!("{}.txt", r.state()["tasks"][&x]["item"].as_str().unwrap()),
            "x",
        );
        ok(r.submit(&x, &[]));
    }
    let v = r.next().tasks.remove(0);
    ok(r.submit(
        &v,
        &[
            "--accept",
            r#"{"a1":{"ok":false,"evidence":"第二张图 404","items":["b"]}}"#,
        ],
    ));
    assert_eq!(r.next().tasks, ["page[b]#2"]);
}

#[test]
fn whole_flow_has_criteria_too() {
    let t = T::new();
    let r = t
        .try_go(
            json!({"goal": "能发布", "accept": [{"text": "包能装上", "run": "test -f good"}], "nodes": [agent("a", json!({}))]}),
            &[],
        )
        .unwrap();
    let a = r.next().tasks.remove(0);
    assert!(r.brief(&a).contains("包能装上（引擎跑 `test -f good`）"));
    ok(r.finish(&a, "x"));
    let a = r.next().tasks.remove(0);
    assert_eq!(a, "a#2");
    r.put("good", "1");
    ok(r.finish(&a, "y"));
    assert_eq!(r.next().status, "ok");
}

#[test]
fn accepted_with_known_gaps_is_reported() {
    let t = T::new();
    let r = t.go(
        json!([agent(
            "a",
            json!({"maxReworks": 0, "accept": [{"text": "没有错别字", "by": "review"}]})
        )]),
        json!([]),
    );
    ok(r.finish(&r.next().tasks[0], "x"));
    let v = r.next().tasks.remove(0);
    ok(r.submit(
        &v,
        &[
            "--accept",
            r#"{"a1":{"ok":false,"evidence":"第三行写错了两个字"}}"#,
        ],
    ));
    assert!(r.next().text.contains("第三行写错了两个字"));
    t.chat(&format!("批准 {} 先这样", r.code()));
    let n = r.next();
    assert!(
        n.status == "ok" && n.text.contains("1 条没达到、由用户决定接受"),
        "{}",
        n.text
    );
}

#[test]
fn check_insists_on_usable_criteria() {
    let t = T::new();
    let check = |top: Value| {
        let f = t.map("c.json", top);
        let o = t.run(&["check", f.to_str().unwrap()], None);
        o.out + &o.err
    };
    let e = check(json!({"nodes": [agent("a", json!({"accept": []}))]}));
    assert!(e.contains("没有写验收标准"), "{e}");
    let e = check(stage(json!(["没有编造的数字"])));
    assert!(
        e.contains("回哪一步改") && e.contains("make/draft、make/polish"),
        "{e}"
    );
    let e = check(stage(json!([{"text": "x", "by": "self", "fix": "draft"}])));
    assert!(e.contains("不能由执行者自己验"), "{e}");
    let e = check(
        json!({"nodes": [agent("a", json!({"accept": [{"text": "单测过", "by": "check"}]}))]}),
    );
    assert!(e.contains("就要写 run"), "{e}");
    let e = check(json!({"nodes": [agent("a", json!({"accept": ["代码结构合理"]}))]}));
    assert!(
        e.contains("“合理”没法核对")
            && e.contains("全靠它自己说")
            && e.contains("整条流程 没有写环节验收标准"),
        "{e}"
    );
}

#[test]
fn old_file_is_not_evidence() {
    let t = T::new();
    let w = t.path("ws");
    std::fs::create_dir_all(&w).unwrap();
    std::fs::write(w.join("a.txt"), "上次留下的").unwrap();
    assert!(
        std::process::Command::new("touch")
            .args(["-t", "202601010000"])
            .arg(w.join("a.txt"))
            .status()
            .unwrap()
            .success()
    );
    let r = t
        .try_go(
            json!({"nodes": [agent("a", json!({}))]}),
            &["-w", w.to_str().unwrap()],
        )
        .unwrap();
    refused(r.submit(&r.next().tasks[0], &[]), "旧文件");
}

#[test]
fn write_scope() {
    let t = T::new();
    let ws = repo(&t);
    let r = t
        .try_go(
            json!({"nodes": [agent("a", json!({"writes": ["src/**"]}))]}),
            &["-w", &ws],
        )
        .unwrap();
    let a = r.next().tasks.remove(0);
    r.put("src/x.py", "22");
    r.put("conf.py", "22");
    refused(r.finish(&a, "x"), "不该改的文件：conf.py（");
    git(&r.work, &["commit", "-qam", "y"]);
    refused(r.finish(&a, "x"), "conf.py"); // 提交掉也藏不住
    git(&r.work, &["reset", "-q", "HEAD~1"]);
    git(&r.work, &["checkout", "-q", "conf.py"]);
    ok(r.finish(&a, "x"));
}

/// 一项交完卷又回头改了自己的文件，后派的兄弟项没动过它，也还原不了，不能怪到它头上。
#[test]
fn late_write_of_a_finished_sibling_is_not_mine() {
    let t = T::new();
    let ws = repo(&t);
    let r = t
        .try_go(
            json!({"nodes": [
                sh("l", "echo '[\"x\",\"y\"]' > l.json", json!({"outputs": [{"name": "l", "path": "l.json"}]})),
                agent("e", json!({"forEach": {"items": "l", "parallel": 1}, "writes": ["{{item.key}}.txt"], "outputs": []})),
            ], "edges": ["l -> e"]}),
            &["-w", &ws],
        )
        .unwrap();
    let x = r.next().tasks.remove(0);
    r.put("x.txt", "1");
    ok(r.submit(&x, &[]));
    let y = r.next().tasks.remove(0);
    r.put("x.txt", "改对了");
    r.put("y.txt", "1");
    r.put("conf.py", "33");
    refused(r.submit(&y, &[]), "不该改的文件：conf.py（"); // 别的照样拦
    git(&r.work, &["checkout", "-q", "conf.py"]);
    ok(r.submit(&y, &[]));
}

#[test]
fn write_scope_inside_nested_repo() {
    let t = T::new();
    repo(&t);
    let r = t
        .try_go(
            json!({"nodes": [agent("a", json!({"writes": ["ws/src/**", "a.txt"]}))]}),
            &["-w", t.path("").to_str().unwrap()],
        )
        .unwrap();
    let w = t.path("ws");
    let a = r.next().tasks.remove(0);
    r.put("ws/src/x.py", "22");
    r.put("ws/conf.py", "22");
    refused(r.finish(&a, "x"), "不该改的文件：ws/conf.py（");
    git(&w, &["commit", "-qam", "y"]);
    refused(r.finish(&a, "x"), "ws/conf.py");
    git(&w, &["reset", "-q", "HEAD~1"]);
    git(&w, &["checkout", "-q", "conf.py"]);
    ok(r.finish(&a, "x"));
}

#[test]
fn reviewer_cannot_touch_files_even_when_rejecting() {
    let t = T::new();
    let ws = repo(&t);
    let r = t
        .try_go(
            json!({"nodes": [agent("a", json!({"accept": [{"text": "能跑", "by": "review"}]}))]}),
            &["-w", &ws],
        )
        .unwrap();
    ok(r.finish(&r.next().tasks[0], "x"));
    let v = r.next().tasks.remove(0);
    let no = [
        "--accept",
        r#"{"a1":{"ok":false,"evidence":"一跑就报错退出"}}"#,
    ];
    r.put("conf.py", "33");
    refused(r.submit(&v, &no), "conf.py");
    git(&r.work, &["checkout", "-q", "conf.py"]);
    ok(r.submit(&v, &no));
}

#[test]
fn stuck_agent_goes_to_human() {
    let t = T::new();
    let r = t.go(json!([agent("a", json!({"maxSubmits": 2}))]), json!([]));
    let a = r.next().tasks.remove(0);
    refused(r.submit(&a, &[]), "缺少产物");
    assert!(r.submit(&a, &[]).unwrap().starts_with("STOPPED"));
    let n = r.next();
    assert!(n.status == "ask" && n.tasks.is_empty() && n.text.contains("缺少产物"));
    t.chat(&format!("答复 {} 文件名是 a.txt", r.code()));
    let a = r.next().tasks.remove(0);
    assert!(r.brief(&a).contains("文件名是 a.txt"));
    ok(r.finish(&a, "x"));
    assert_eq!(r.next().status, "ok");
}

/// 返工的人看得到历次的问题：反复没过的会点名，改好过的提醒别弄坏；新来的评审先核对上一轮的问题。
#[test]
fn rework_remembers_earlier_rounds() {
    let t = T::new();
    let r = t.go(
        json!([
            agent("dev", json!({})),
            {"id": "rev", "type": "agent", "prompt": "评", "verdict": true, "readOnly": true, "rejectTo": ["dev"],
             "accept": [{"id": "x", "text": "能登录"}, {"id": "y", "text": "能退出"}]}
        ]),
        json!(["dev -> rev"]),
    );
    let judge = |tid: &str, x: bool, y: bool| {
        let a = json!({"x": {"ok": x, "evidence": "点了登录，看返回"}, "y": {"ok": y, "evidence": "点了退出，看返回"}});
        ok(r.submit(tid, &["--accept", &a.to_string()]));
    };
    ok(r.finish(&r.next().tasks[0], "1"));
    judge(&r.next().tasks[0], false, false);
    let d = r.next().tasks.remove(0);
    assert!(!r.brief(&d).contains("连续"), "{}", r.brief(&d));
    ok(r.finish(&d, "2"));
    let v = r.next().tasks.remove(0);
    let b = r.brief(&v);
    assert!(
        b.contains("上一轮评审提过的问题") && b.contains("没达到：能退出"),
        "{b}"
    );
    judge(&v, false, true);
    let b = r.brief(&r.next().tasks[0]);
    assert!(
        b.contains("没达到：能登录") && b.contains("已经连续 2 次没过"),
        "{b}"
    );
    let (_, fixed) = b.split_once("别再弄坏").expect("列出改好过的");
    assert!(
        fixed.contains("能退出") && !fixed.contains("能登录：点了"),
        "{b}"
    );
}

/// 上游给的东西不成立时，执行者可以带证据退回去，不用将就，也不用惊动用户。
#[test]
fn a_step_can_refute_what_it_was_given() {
    let t = T::new();
    let r = t.go(
        json!([
            agent("plan", json!({})),
            agent(
                "do",
                json!({"rejectTo": ["plan"], "accept": ["照计划做完"]})
            )
        ]),
        json!(["plan -> do"]),
    );
    ok(r.finish(&r.next().tasks[0], "用 A 库"));
    let d = r.next().tasks.remove(0);
    let b = r.brief(&d);
    assert!(b.contains("「plan」给的结论不成立"), "{b}");
    refused(r.submit(&d, &["--outcome", "rework"]), "--issues");
    ok(r.submit(
        &d,
        &[
            "--outcome",
            "rework",
            "--issues",
            r#"[{"title": "A 库用不了", "detail": "npm view 返回 404"}]"#,
        ],
    ));
    let n = r.next();
    assert_eq!(n.tasks, ["plan#2"]);
    let b = r.brief("plan#2");
    assert!(b.contains("A 库用不了：npm view 返回 404"), "{b}");
    assert!(!b.contains("照计划做完"), "下游自己的标准不拿来验上游：{b}");
}

/// 不划算、有风险的写法只提醒一句，想清楚了可以留着，--strict 也放行。
#[test]
fn check_reminds_without_failing() {
    let t = T::new();
    let look = |nodes: Value| {
        let f = t.map(
            "m.json",
            json!({"description": "用时", "nodes": [{"id": "s", "type": "stage", "goal": "做完", "accept": [{"text": "全过", "run": "make test"}], "nodes": nodes}], "goal": "做完"}),
        );
        let o = t.run(&["check", f.to_str().unwrap(), "--strict"], None);
        assert_eq!(o.code, 0, "{}{}", o.out, o.err);
        o.out
    };
    let l = sh(
        "l",
        "true",
        json!({"outputs": [{"name": "l", "path": "l.json"}]}),
    );
    let each = json!({"forEach": {"items": "l", "parallel": 1}, "outputs": [{"name": "e", "path": "{{item.key}}.md"}], "accept": [{"text": "过", "run": "make test"}]});
    let pay = json!({"forEach": {"items": "l"}, "once": true});
    let o = look(json!([l, agent("e", each), sh("pay", "true", pay.clone())]));
    assert!(o.contains("! s/e 每一项都另起一个子 Agent"), "{o}");
    assert!(o.contains("! s/pay 做了就撤不回来"), "{o}");
    let ok = json!({"id": "ok", "type": "human", "ask": "可以付吗"});
    let o = look(json!([
        l,
        agent("e", json!({"accept": [{"text": "过", "run": "make test"}]})),
        ok,
        sh("pay", "true", pay)
    ]));
    assert!(!o.contains("! "), "{o}");
}

/// 能跑、但会让验收落空的写法，check 要点出来。
#[test]
fn check_points_out_weak_flows() {
    let t = T::new();
    let look = |top: Value| {
        let f = t.map("m.json", top);
        t.run(&["check", f.to_str().unwrap()], None).out
    };
    let o = look(json!({
        "inputs": {"type": "object", "properties": {"who": {"type": "string"}}},
        "nodes": [
            {"id": "list", "type": "script", "run": "true", "outputs": [{"name": "l", "path": "l.json"}]},
            {"id": "each", "type": "agent", "prompt": "做", "forEach": {"items": "l"}, "writes": ["src/**"],
             "outputs": [{"name": "e", "path": "e.md"}], "accept": [{"text": "测试过", "run": "make test || true"}]},
            {"id": "loose", "type": "agent", "prompt": "做", "accept": [{"text": "x", "run": "test -f x"}]}
        ]
    }));
    for want in [
        "（goal）",
        "（description）",
        "输入 who",
        "怎样都会通过",
        "写同一个文件",
        "可能互相覆盖",
        "loose 没写会产出什么",
    ] {
        assert!(o.contains(want), "{want}\n{o}");
    }
    let good = look(json!({
        "goal": "g", "description": "d",
        "nodes": [
            agent("a", json!({"accept": ["写得出根因"]})),
            {"id": "s", "type": "stage", "accept": [{"text": "能用", "run": "test -f b.txt"}],
             "nodes": [agent("b", json!({"rejectTo": ["a"], "accept": ["照根因改的"]}))]}
        ]
    }));
    assert!(!good.contains('?'), "{good}");
}

/// 环节里发现外面那一步的结论不成立，也退得回去。
#[test]
fn a_stage_can_send_work_back_outside() {
    let t = T::new();
    let r = t.go(
        json!([agent("a", json!({})), {"id": "s", "type": "stage", "accept": [{"text": "能用", "run": "test -f b.txt"}],
            "nodes": [agent("b", json!({"rejectTo": ["a"]}))]}]),
        json!(["a -> s"]),
    );
    ok(r.finish(&r.next().tasks[0], "1"));
    let b = r.next().tasks.remove(0);
    ok(r.submit(
        &b,
        &[
            "--outcome",
            "rework",
            "--issues",
            r#"[{"title": "不对", "detail": "实测和它说的相反"}]"#,
        ],
    ));
    let a = r.next().tasks.remove(0);
    assert_eq!(a, "a#2");
    ok(r.finish(&a, "2"));
    ok(r.finish(&r.next().tasks[0], "3"));
    assert_eq!(r.next().status, "ok");
}
