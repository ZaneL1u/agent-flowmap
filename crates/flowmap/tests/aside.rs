//! 有疑问的几项先放在一边：其余的接着走，走不动了一次问完，答复后只补做那几项。
#![allow(clippy::needless_pass_by_value)]

mod common;
use common::*;
use serde_json::{Value, json};

const LIST: &str = r#"echo '[{"id":"a"},{"id":"b"},{"id":"c"}]' > l.json"#;

fn list() -> Value {
    sh(
        "list",
        LIST,
        json!({"outputs": [{"name": "l", "path": "l.json"}]}),
    )
}

fn each(id: &str, more: Value) -> Value {
    let mut m = json!({"forEach": {"items": "l", "parallel": 1}});
    m.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    sh(id, &format!("echo $FLOWMAP_ITEM_KEY >> {id}.log"), m)
}

/// 列单子 → 整批写 → 逐项登记（不能重复）→ 逐项通知 → 等人同意 → 发布
fn batch(t: &T) -> R<'_> {
    t.go(
        json!([
            list(),
            agent("write", json!({"accept": [{"text": "查得过", "run": "echo \"[$FLOWMAP_ASIDE]\" >> aside.log"}]})),
            each("reg", json!({"once": true})),
            each("tell", json!({})),
            json!({"id": "ok", "type": "human", "ask": "可以发布吗"}),
            sh("pub", "echo x >> pub.log", json!({})),
        ]),
        json!([
            "list -> write",
            "write -> reg",
            "reg -> tell",
            "tell -> ok",
            "ok -> pub"
        ]),
    )
}

fn aside(r: &R, tid: &str, v: Value) -> Result<String, String> {
    r.put("write.txt", "写好了");
    r.submit(tid, &["--aside", &v.to_string()])
}

/// 某一项的问题的代码。
fn code(r: &R, item: &str) -> String {
    let st = r.state();
    let w = st["waits"].as_object().unwrap();
    let (c, _) = w
        .iter()
        .find(|(_, w)| w["item"] == item)
        .unwrap_or_else(|| panic!("没有在问 {item}：{w:?}"));
    c.clone()
}

fn decide(r: &R, code: &str, what: &str, text: &str) {
    let o =
        r.t.run(&["decide", r.id(), code, what, "--text", text], None);
    assert_eq!(o.code, 0, "{}", o.err);
}

fn q(item: &str) -> Value {
    json!({"item": item, "question": format!("{item} 的结束日早于开始日，按哪个算")})
}

#[test]
fn the_rest_goes_on_and_only_the_answered_one_is_redone() {
    let t = T::new();
    let r = batch(&t);
    let w = r.next().tasks.remove(0);
    assert!(r.brief(&w).contains("--aside"));
    ok(aside(&r, &w, json!([q("b")])));
    let n = r.next();
    assert_eq!(n.status, "ask", "{}", n.text);
    assert!(n.text.contains("b 的结束日早于开始日"), "{}", n.text);
    assert!(!n.text.contains("可以发布吗"), "{}", n.text);
    // 问之前，其余两项已经走到底了；要整批一起做的还没动
    assert_eq!(r.read("reg.log"), "a\nc\n");
    assert_eq!(r.read("tell.log"), "a\nc\n");
    assert_eq!(r.state()["nodes"]["ok"]["status"], "pending");
    assert_eq!(r.read("aside.log"), "[b]\n");

    decide(&r, &code(&r, "b"), "答复", "按开始日往后一天");
    let n = r.next();
    assert_eq!(n.status, "do", "{}", n.text);
    let b = r.brief(&n.tasks[0]);
    assert!(
        b.contains("按开始日往后一天") && b.contains("别的项不要动"),
        "{b}"
    );
    ok(r.finish(&n.tasks[0], "改好了"));
    let n = r.next();
    assert!(n.text.contains("可以发布吗"), "{}", n.text);
    // 登记过的不再登记
    assert_eq!(r.read("reg.log"), "a\nc\nb\n");
    assert_eq!(r.read("tell.log"), "a\nc\nb\n");
    assert_eq!(r.read("pub.log"), "");
    decide(&r, &r.code(), "批准", "可以");
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("pub.log"), "x\n");
}

#[test]
fn approving_as_is_does_not_redo_the_work() {
    let t = T::new();
    let r = batch(&t);
    let w = r.next().tasks.remove(0);
    ok(aside(&r, &w, json!([q("b")])));
    assert_eq!(r.next().status, "ask");
    decide(&r, &code(&r, "b"), "批准", "就这样");
    let n = r.next();
    assert!(n.text.contains("可以发布吗"), "{}", n.text);
    assert_eq!(r.read("reg.log"), "a\nc\nb\n");
    assert_eq!(r.state()["count"]["write"], 1);
}

/// 产物是一批文件时，补做和打回都只要动该动的那几个。
#[test]
fn untouched_files_of_a_batch_still_count() {
    let t = T::new();
    let gate = r#"[ -f once ] && exit 0; touch once; echo '{"outcome":"rework","issues":[{"title":"c 写错了"}]}' > "$FLOWMAP_RESULT_FILE""#;
    let r = t.go(
        json!([
            list(),
            agent(
                "write",
                json!({"outputs": [{"name": "all", "path": "out/*.txt"}]})
            ),
            each("reg", json!({"once": true})),
            sh("gate", gate, json!({"rejectTo": ["write"]})),
        ]),
        json!(["list -> write", "write -> reg", "reg -> gate"]),
    );
    let old = |f: &str, ago: u64| {
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(ago);
        let f = std::fs::File::options()
            .write(true)
            .open(r.work.join(f))
            .unwrap();
        f.set_modified(at).unwrap();
    };
    let w = r.next().tasks.remove(0);
    for f in ["a", "b", "c"] {
        r.put(&format!("out/{f}.txt"), f);
    }
    // 第一次派出去，以前留下的一个都不能混进来，并且说得出是哪个
    old("out/b.txt", 3600);
    let b = json!([q("b")]).to_string();
    refused(r.submit(&w, &["--aside", &b]), "out/b.txt 是接到任务之前");
    r.put("out/b.txt", "b");
    ok(r.submit(&w, &["--aside", &b]));
    assert_eq!(r.next().status, "ask");
    // 等到这一轮写的也比下一个任务旧
    std::thread::sleep(std::time::Duration::from_millis(1500));
    decide(&r, &code(&r, "b"), "答复", "照现在的");
    let w = r.next().tasks.remove(0);
    ok(r.submit(&w, &[]));
    // 走到检查，被打回：一个都不改不行，改一个就行
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let w = r.next().tasks.remove(0);
    assert!(r.brief(&w).contains("c 写错了"));
    refused(r.submit(&w, &[]), "一个都没有更新");
    r.put("out/c.txt", "c2");
    ok(r.submit(&w, &[]));
    assert_eq!(r.next().status, "ok");
}

#[test]
fn all_are_asked_at_once_and_picked_up_together() {
    let t = T::new();
    let r = batch(&t);
    let w = r.next().tasks.remove(0);
    ok(aside(&r, &w, json!([q("a"), q("c")])));
    let n = r.next();
    assert!(
        n.text.contains("a 的结束日") && n.text.contains("c 的结束日"),
        "{}",
        n.text
    );
    decide(&r, &code(&r, "a"), "答复", "答复甲");
    let n = r.next(); // 还有一项没答，不急着重做
    assert_eq!(n.status, "ask", "{}", n.text);
    assert!(!n.text.contains("a 的结束日"), "{}", n.text);
    decide(&r, &code(&r, "c"), "答复", "答复丙");
    let n = r.next();
    let b = r.brief(&n.tasks[0]);
    assert!(b.contains("答复甲") && b.contains("答复丙"), "{b}");
    ok(r.finish(&n.tasks[0], "改好了"));
    r.next();
    assert_eq!(r.read("reg.log"), "b\na\nc\n");
}

#[test]
fn a_wrong_name_or_a_bare_question_is_refused() {
    let t = T::new();
    let r = batch(&t);
    let w = r.next().tasks.remove(0);
    refused(aside(&r, &w, json!([q("B-2")])), "没有叫 B-2 的项");
    refused(
        aside(&r, &w, json!([{"item": "b", "question": "？"}])),
        "要用户定什么",
    );
    r.put("write.txt", "x");
    let v = json!([q("b")]).to_string();
    let how = [
        "--outcome",
        "human",
        "--summary",
        "全都定不了",
        "--aside",
        &v,
    ];
    refused(r.submit(&w, &how), "一起用");
    // 整件事都做不下去，还是老办法：停下来问
    ok(r.submit(&w, &["--outcome", "human", "--summary", "全都定不了"]));
    assert_eq!(r.next().status, "ask");
    assert_eq!(r.read("reg.log"), "");
}

/// 逐项派 Agent 时，一项在等人，别的项照样往下走。
#[test]
fn one_waiting_item_does_not_hold_back_the_others() {
    let t = T::new();
    let r = t.go(
        json!([
            list(),
            agent("e", json!({"forEach": {"items": "l"}, "outputs": [{"name": "o", "path": "{{item.id}}.txt"}]})),
            each("reg", json!({"once": true})),
            sh("sum", "cat reg.log > sum.log", json!({})),
        ]),
        json!(["list -> e", "e -> reg", "reg -> sum"]),
    );
    for x in r.next().tasks {
        if x.contains("[b]") {
            ok(r.submit(&x, &["--outcome", "human", "--summary", "b 用哪个日期"]));
        } else {
            r.put(if x.contains("[a]") { "a.txt" } else { "c.txt" }, "1");
            ok(r.submit(&x, &[]));
        }
    }
    wait_for("其余两项登记", || {
        r.read("reg.log").lines().count() == 2
    });
    let n = r.next();
    assert_eq!(n.status, "ask", "{}", n.text);
    assert_eq!(r.read("reg.log"), "a\nc\n");
    assert_eq!(r.read("sum.log"), "");
    decide(&r, &code(&r, "b"), "答复", "用后面那个");
    let n = r.next();
    assert_eq!(n.tasks.len(), 1, "{}", n.text);
    assert!(n.tasks[0].contains("[b]") && r.brief(&n.tasks[0]).contains("用后面那个"));
    refused(
        r.submit(&n.tasks[0], &["--aside", &json!([q("b")]).to_string()]),
        "--outcome human",
    );
    r.put("b.txt", "1");
    ok(r.submit(&n.tasks[0], &[]));
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("sum.log"), "a\nc\nb\n");
    let arts = r.state()["artifacts"].as_object().unwrap().len();
    assert_eq!(arts, 4, "做完的几项，产物还在：{}", r.state()["artifacts"]);
}

/// 后面的单子和放着的项对不上号，分不清哪几项能先做，就都等。
#[test]
fn an_unrelated_list_waits_as_a_whole() {
    let t = T::new();
    let r = t.go(
        json!([
            sh(
                "other",
                r#"echo '["x","y"]' > o.json"#,
                json!({"outputs": [{"name": "o", "path": "o.json"}]})
            ),
            agent("write", json!({})),
            sh(
                "reg",
                "echo $FLOWMAP_ITEM_KEY >> reg.log",
                json!({"forEach": {"items": "o", "parallel": 1}})
            ),
            sh(
                "late",
                r#"echo '["b","y"]' > p.json"#,
                json!({"outputs": [{"name": "p", "path": "p.json"}]})
            ),
            sh(
                "far",
                "echo $FLOWMAP_ITEM_KEY >> far.log",
                json!({"forEach": {"items": "p", "parallel": 1}})
            ),
        ]),
        json!([
            "other -> write",
            "write -> reg",
            "other -> late",
            "late -> far",
            "reg -> far"
        ]),
    );
    let w = r.next().tasks.remove(0);
    wait_for("另一张单子", || {
        r.state()["nodes"]["late"]["status"] == "ok"
    });
    ok(aside(&r, &w, json!([q("b")])));
    assert_eq!(r.next().status, "ask");
    assert_eq!(r.read("reg.log"), "");
    assert_eq!(r.read("far.log"), "y\n");
    decide(&r, &code(&r, "b"), "批准", "就这样");
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("reg.log"), "x\ny\n");
    assert_eq!(r.read("far.log"), "y\nb\n");
}

/// 放着的时候又被别的检查打回：问题不丢，也不用重提。
#[test]
fn rework_in_between_keeps_the_question() {
    let t = T::new();
    let gate = r#"[ "$FLOWMAP_ITEM_KEY" != c ] || [ -f once ] && exit 0; touch once; echo '{"outcome":"rework","issues":[{"title":"c 写错了"}]}' > "$FLOWMAP_RESULT_FILE""#;
    let r = t.go(
        json!([
            list(),
            agent("write", json!({})),
            sh(
                "gate",
                gate,
                json!({"forEach": {"items": "l", "parallel": 1}, "rejectTo": ["write"]})
            ),
            each("reg", json!({"once": true})),
        ]),
        json!(["list -> write", "write -> gate", "gate -> reg"]),
    );
    let w = r.next().tasks.remove(0);
    ok(aside(&r, &w, json!([q("b")])));
    let n = r.next();
    assert_eq!(n.status, "do", "{}", n.text);
    let b = r.brief(&n.tasks[0]);
    assert!(
        b.contains("c 写错了") && b.contains("先放在一边的几项"),
        "{b}"
    );
    ok(r.finish(&n.tasks[0], "改好了"));
    let n = r.next();
    assert!(n.text.contains("b 的结束日"), "{}", n.text);
    assert_eq!(r.read("reg.log"), "a\nc\n");
    decide(&r, &code(&r, "b"), "批准", "就这样");
    assert_eq!(r.next().status, "ok");
    assert_eq!(r.read("reg.log"), "a\nc\nb\n");
}

#[test]
fn stop_ends_it_and_a_failure_is_not_hidden_behind_a_question() {
    let t = T::new();
    let r = batch(&t);
    let w = r.next().tasks.remove(0);
    ok(aside(&r, &w, json!([q("a"), q("b")])));
    r.next();
    decide(&r, &code(&r, "a"), "终止", "不做了");
    let n = r.next();
    assert_eq!(n.status, "failed", "{}", n.text);
    assert!(n.text.contains("用户终止"), "{}", n.text);
    assert_eq!(r.state()["nodes"]["ok"]["status"], "pending");
    assert_eq!(r.read("pub.log"), "");

    let t = T::new();
    let r = t.go(
        json!([
            list(),
            agent("write", json!({})),
            sh("reg", "[ $FLOWMAP_ITEM_KEY = a ] && [ ! -f fixed ] && exit 1; echo $FLOWMAP_ITEM_KEY >> reg.log", json!({"forEach": {"items": "l", "parallel": 1}})),
        ]),
        json!(["list -> write", "write -> reg"]),
    );
    let w = r.next().tasks.remove(0);
    ok(aside(&r, &w, json!([q("b")])));
    let n = r.next();
    assert_eq!(n.status, "failed", "{}", n.text);
    // 修好重跑以后，问题还在
    r.put("fixed", "");
    assert_eq!(t.run(&["retry", r.id(), "reg"], None).code, 0);
    let n = r.next();
    assert_eq!(n.status, "ask", "{}", n.text);
    decide(&r, &code(&r, "b"), "批准", "就这样");
    assert_eq!(r.next().status, "ok");
}

/// 没有逐项的步骤时，问题在整批一起做的下一步之前问，不会埋在结论里。
#[test]
fn without_items_it_is_asked_before_the_next_step() {
    let t = T::new();
    let r = t.go(
        json!([
            agent("write", json!({})),
            sh("pub", "echo x > pub.log", json!({}))
        ]),
        json!(["write -> pub"]),
    );
    let w = r.next().tasks.remove(0);
    ok(aside(&r, &w, json!([q("第 3 段")])));
    let n = r.next();
    assert_eq!(n.status, "ask", "{}", n.text);
    assert_eq!(r.read("pub.log"), "");
    decide(&r, &code(&r, "第 3 段"), "批准", "就这样");
    assert_eq!(r.next().status, "ok");
}
