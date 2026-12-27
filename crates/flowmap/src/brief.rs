//! 任务书和给编排者看的文字。执行者只需要读任务书这一份：要做什么、做到什么程度算完、怎么交。

use crate::driver;
use crate::engine::{allowed, bin, cmd, ctx_of, graph_name, item_value, result, word, BLANK};
use crate::error::Result;
use crate::render::one_line;
use crate::sched;
use crate::spec::{By, Criterion, Node};
use crate::store::*;
use crate::tpl::render;
use crate::work::tail;
use serde_json::{json, Map, Value};
use std::time::{Duration, Instant};

fn size(n: u64) -> String {
    if n < 2048 {
        format!("{n} 字节")
    } else {
        format!("{} KB", n / 1024)
    }
}

pub fn who(by: By) -> &'static str {
    match by {
        By::Check => "引擎跑命令",
        By::Own => "执行者自证",
        By::Review => "独立评审",
        By::Human => "用户",
    }
}

/// 验收标准这一节。执行者开工前就看到全部标准，包括之后别人会拿来验它的那些。
fn accept(run: &Run, key: &str, node: &Node) -> Vec<String> {
    let mut l: Vec<String> = vec![];
    let line = |c: &Criterion| match &c.run {
        Some(r) => format!("- {}：`{r}`", c.text),
        None => format!("- [{}] {}", c.id, c.text),
    };
    let ran: Vec<String> = node.by(By::Check).map(line).collect();
    let own: Vec<String> = node.accept.iter().filter(|c| c.by != By::Check).map(line).collect();
    if node.verdict {
        l.extend(["".into(), "## 逐条验收".into(), "".into()]);
        l.extend(own);
        if !ran.is_empty() {
            l.extend(["".into(), "下面这些由引擎跑命令来验，不用你管：".into(), "".into()]);
            l.extend(ran);
        }
        return l;
    }
    let mut later: Vec<String> = vec![];
    for (n, c) in run.g().judged_later(key) {
        let x = match &c.run {
            Some(r) => format!("- {}（引擎跑 `{r}`）", c.text),
            None => format!("- {}（{}）", c.text, if n.kind == "human" { "用户" } else { "独立评审" }),
        };
        if !later.contains(&x) {
            later.push(x);
        }
    }
    l.extend(["".into(), "## 验收标准".into(), "".into(), "全部达到才算做完。先看完再动手。".into()]);
    for (title, v) in
        [("你要逐条核对并给出证据：", own), ("交卷时引擎会亲自跑：", ran), ("做完后别人会按这些来验，没达到会打回给你：", later)]
    {
        if !v.is_empty() {
            l.extend(["".into(), title.into(), "".into()]);
            l.extend(v);
        }
    }
    l
}

pub fn write_brief(run: &Run, st: &State, tid: &str) -> Result<String> {
    let t = &st.tasks[tid];
    let (g, key, item) = (run.g(), &t.node, t.item.as_deref());
    let node = &g.nodes[key];
    let ctx = ctx_of(run, node, item_value(run, key, item)?)?;
    let ns = &st.nodes[key];
    let slot = item.and_then(|i| ns.items.as_ref()?.get(i)).unwrap_or(ns);
    let mut l: Vec<String> = vec![
        format!("# {}{}", node.name, item.map_or(String::new(), |i| format!("（{i}）"))),
        "".into(),
        format!("任务 `{tid}` · 工作目录 `{}`", run.work().display()),
        "".into(),
        "你只负责这一个任务。做完交卷，流程由引擎推进，不要去做别的步骤。".into(),
    ];
    let mut sec = |title: &str, body: String| l.extend(["".into(), format!("## {title}"), "".into(), body]);
    if let Some(r) = &node.role {
        sec("你的角色", render(r, &ctx)?.trim().into());
    }
    let mut goals = vec![];
    if !node.auto {
        for (k, s) in &g.stages {
            if let Some(goal) = s.goal.as_ref().filter(|_| k.is_empty() || key.starts_with(&format!("{k}/"))) {
                goals.push(if k.is_empty() {
                    format!("- 整件事：{goal}")
                } else {
                    format!("- 这个环节（{}）：{goal}", s.name)
                });
            }
        }
    }
    if !goals.is_empty() {
        sec("目标", render(&goals.join("\n"), &ctx)?);
    }
    sec("要做的事", render(node.prompt.as_deref().unwrap_or(""), &ctx)?.trim().into());
    if let Some(i) = ctx.get("item") {
        sec("这一项", format!("```json\n{}\n```", dump(i)));
    }
    if let Some(f) = slot.feedback.as_ref().or(ns.feedback.as_ref()) {
        let mine = f.issues.iter().filter(|i| item.is_none() || i.item.is_none() || i.item.as_deref() == item);
        let list: Vec<String> = mine.map(Issue::line).collect();
        if !list.is_empty() {
            sec(
                &format!("这是返工（{}）", f.by),
                format!("上一轮的产物和代码都还在，在它们基础上改，先解决下面的问题：\n\n{}", list.join("\n")),
            );
        }
    }
    if let Some(a) = &slot.answer {
        sec("用户的答复", a.clone());
    }
    for x in accept(run, key, node) {
        l.push(render(&x, &ctx)?);
    }
    let up = g.ancestors(key);
    let arts: Vec<_> = st
        .artifacts
        .iter()
        .filter(|(n, a)| {
            let base = n.split([':', '[']).next().unwrap_or(n);
            up.contains(&a.node) && node.reads.as_ref().is_none_or(|r| r.iter().any(|x| x == base))
        })
        .collect();
    if !arts.is_empty() {
        l.extend(["".into(), "## 可以用的上游产物（需要时再打开）".into(), "".into()]);
        l.extend(
            arts.iter()
                .take(40)
                .map(|(n, a)| format!("- {n}：`{}`{}", a.path, a.bytes.map_or(String::new(), |b| format!("（{}）", size(b))))),
        );
        if arts.len() > 40 {
            l.push(format!("- 其余 {} 个见 `{}/state.json` 的 artifacts", arts.len() - 40, run.path()));
        }
    }
    if !node.outputs.is_empty() {
        l.extend(["".into(), "## 必须写出的文件（路径相对工作目录）".into(), "".into()]);
        for o in &node.outputs {
            let opt = if o.must() { "" } else { "（可选）" };
            let desc = o.desc.as_ref().map_or(String::new(), |d| format!("：{d}"));
            l.push(format!("- `{}`{opt}{desc}", render(&o.path, &ctx)?));
            if let Some(s) = &o.schema {
                l.extend(["".into(), "  JSON，要符合：".into(), "  ```json".into(), format!("  {s}"), "  ```".into()]);
            }
        }
    }
    if !node.tools.is_empty() {
        l.extend(["".into(), "## 可以调用的工具".into(), "".into()]);
        for x in &node.tools {
            l.push(format!(
                "- {}：`{}`{}",
                x.name,
                render(&x.usage, &ctx)?,
                x.desc.as_ref().map_or(String::new(), |d| format!("，{d}"))
            ));
        }
    }
    match allowed(node, &ctx)? {
        None => {}
        Some(v) if v.is_empty() => l.extend([
            "".into(),
            "## 不要改动工作目录里的任何文件".into(),
            "".into(),
            "交卷时引擎会比对。要写临时文件就写到系统临时目录。".into(),
        ]),
        Some(v) => {
            l.extend(["".into(), "## 只能改这些路径（交卷时引擎会比对）".into(), "".into()]);
            l.extend(v.iter().map(|x| format!("- `{x}`")));
        }
    }
    let dir = run.path();
    let ask: Vec<&Criterion> = node.accept.iter().filter(|c| c.by != By::Check).collect();
    let mut send = cmd(&["submit", &dir, tid, "--summary", "一句话说做了什么"]);
    if !ask.is_empty() {
        let tpl: Map<String, Value> = ask.iter().map(|c| (c.id.clone(), json!({"ok": true, "evidence": BLANK}))).collect();
        send = format!("{send} --accept - <<'JSON'\n{}\nJSON", dump(&tpl));
    }
    l.extend(["".into(), "## 交卷".into(), "".into(), format!("```bash\n{send}\n```"), "".into()]);
    let labs = sched::labels(g, key);
    if !labs.is_empty() {
        l.push(format!("- 这一步要选分支，在 --summary 后面加 `--route <标签>`，可选：{}。", labs.join("、")));
    }
    if node.verdict {
        l.push("- 没达到的写 `\"ok\": false`，evidence 写清怎么复现、怎么改。通过还是打回由引擎按你的逐条结论决定。".into());
        l.push(
            "- 标准以外、但确实影响使用的问题：加 `--issues '[{\"title\": \"问题\", \"detail\": \"证据和怎么改\"}]'`。".into(),
        );
        if node.reject_to.iter().any(|t| g.nodes[t].for_each.is_some()) {
            l.push("- 只有某几项没达到时，在那条结论里加 `\"items\": [\"项的 key\"]`，其余项就不用重做。".into());
        }
    }
    l.extend([
        "- 返回 REJECTED：按列出的问题改好，再交一次。".into(),
        format!(
            "- 缺信息、必须问用户才能继续：`{} \"要问的问题\"`，不要自己猜。",
            cmd(&["submit", &dir, tid, "--outcome", "human", "--summary"])
        ),
        "- 返回 ACCEPTED：立刻停下，最后只回复一行结论，不要复述过程。".into(),
    ]);
    Ok(l.join("\n") + "\n")
}

/// 停下来请用户验收时，附上标准和前面已经验过的结果。
pub fn for_human(run: &Run, st: &State, node: &Node) -> String {
    let mut s = String::new();
    let mine: Vec<String> = node.by(By::Human).map(|c| format!("- {}", c.text)).collect();
    if !mine.is_empty() {
        s += &format!("\n要你判断的：\n{}", mine.join("\n"));
    }
    let done: Vec<String> = run
        .g()
        .nodes
        .iter()
        .filter(|(_, n)| node.auto && n.auto && n.level == node.level)
        .flat_map(|(k, n)| n.accept.iter().filter_map(move |c| st.accept.get(k)?.get(&c.id).map(|p| (c, p))))
        .map(|(c, p)| format!("- {} {}（{}：{}）", if p.ok { "✓" } else { "✗" }, c.text, who(p.by), one_line(&p.evidence, 160)))
        .collect();
    if !done.is_empty() {
        s += &format!("\n已经验过的：\n{}", done.join("\n"));
    }
    s
}

// ---------------------------------------------------------------------------
// next：告诉当前 Agent 现在该做什么。可以反复运行，不会推进，也不会重复派活
// ---------------------------------------------------------------------------

/// 按"谁验的"数一数。返回 (达到, 没达到, 各类数量的说法)。
pub fn tally(run: &Run, st: &State) -> (usize, usize, String) {
    let all: Vec<&Proof> = st.accept.values().flat_map(|m| m.values()).collect();
    let _ = run;
    let ok = all.iter().filter(|p| p.ok).count();
    let part = |b: By| match all.iter().filter(|p| p.ok && p.by == b).count() {
        0 => None,
        n => Some(format!("{} {n}", who(b))),
    };
    let parts: Vec<String> = [By::Check, By::Review, By::Human, By::Own].into_iter().filter_map(part).collect();
    (ok, all.len() - ok, parts.join("、"))
}

fn bar(run: &Run, st: &State) -> String {
    let (mut all, mut done) = (0, 0);
    for k in run.g().real() {
        all += 1;
        done += matches!(st.nodes[k].status, Status::Ok | Status::Skipped) as usize;
    }
    format!("{} · {} · {done}/{all}", graph_name(run.g()), run.id())
}

fn handout(run: &Run, st: &State, tid: &str) -> String {
    let n = &run.g().nodes[&st.tasks[tid].node];
    let m = n.model.as_ref().map_or(String::new(), |m| format!("（模型 {m}）"));
    format!("- {}{m}：`读 {}/brief.md，照它做完并交卷。`", n.name, run.task_dir(tid).display())
}

pub fn asks(run: &Run, st: &State) -> String {
    let mut l = vec!["".into(), "需要用户决定（你不能代答；把下面内容告诉用户，然后结束这一轮回复）：".to_string()];
    for (c, w) in &st.waits {
        l.push(format!("[{c}] {}{}", run.g().nodes[&w.node].name, w.item.as_ref().map_or(String::new(), |i| format!("（{i}）"))));
        l.push(tail(&w.reason, 2400));
        l.extend(
            w.show
                .iter()
                .filter_map(|n| st.artifacts.get(n))
                .map(|a| format!("  要看的：{}", run.work().join(&a.path).display())),
        );
        let labs = sched::labels(run.g(), &w.node);
        if !labs.is_empty() {
            l.push(format!("  批准时要选分支：{}", labs.join(" / ")));
        }
        let say = w.actions.iter().map(|a| {
            let need = match a.as_str() {
                "reject" => " 原因",
                "answer" => " 内容",
                _ => "",
            };
            format!("「{} {c}{need}」", word(a))
        });
        l.push(format!("  回复：{}", say.collect::<Vec<_>>().join("　")));
    }
    l.push(format!("没装聊天 hook 时，请用户自己在终端运行：{}", cmd(&["decide", &run.path()])));
    l.join("\n")
}

/// 返回 (do / ask / working / ok / failed / stopped, 要显示的文字)。
pub fn next(run: &Run, wait: f64) -> Result<(&'static str, String)> {
    let end = Instant::now() + Duration::from_secs_f64(wait);
    let again = cmd(&["next", &run.path()]);
    if run.state()?.status == Status::Running && !driver::alive(run)? {
        driver::spawn(run)?;
        std::thread::sleep(Duration::from_millis(80));
    }
    let own = run.meta.agent_cmd.is_some();
    let (st, opened, fresh, news) = loop {
        let busy = driver::alive(run)?;
        let st = run.state()?;
        let opened: Vec<String> =
            st.tasks.iter().filter(|(_, t)| !own && t.open && t.kind == "agent").map(|(k, _)| k.clone()).collect();
        let fresh: Vec<String> = opened
            .iter()
            .filter(|t| st.tasks[*t].handed.is_none() && run.task_dir(t).join("brief.md").is_file())
            .cloned()
            .collect();
        let news: Vec<String> = st.waits.iter().filter(|(_, w)| !w.shown).map(|(c, _)| c.clone()).collect();
        let ready = !sched::ready(run.g(), &st).is_empty();
        let quiet = !busy && !ready;
        let over = st.status != Status::Running;
        if over || !fresh.is_empty() || !news.is_empty() || (quiet && (!opened.is_empty() || !st.waits.is_empty())) {
            break (st, opened, fresh, news);
        }
        if Instant::now() > end {
            let at: Vec<&str> = st.tasks.values().filter(|t| t.open).map(|t| t.node.as_str()).collect();
            return Ok(("working", format!("{}\n引擎还在跑：{}\n再运行一次：{again}", bar(run, &st), at.join("、"))));
        }
        if !busy {
            driver::spawn(run)?;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // 派发要登记，这样重复运行 next 时能分清"新任务"和"已经派出去的"
    let fresh = if fresh.is_empty() && news.is_empty() {
        fresh
    } else {
        run.tx(|s| {
            let mine: Vec<String> = fresh.into_iter().filter(|t| s.tasks[t].handed.is_none()).collect();
            mine.iter().for_each(|t| s.tasks[t].handed = Some(now()));
            s.waits.iter_mut().filter(|(c, _)| news.contains(c)).for_each(|(_, w)| w.shown = true);
            Ok(mine)
        })?
    };
    let mut l = vec![bar(run, &st)];
    let r = result(run, &st);
    let list = |k: &str| -> Vec<(String, String)> {
        r[k].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect()
    };
    match st.status {
        Status::Ok => {
            l.extend(st.notices.iter().rev().take(3).rev().map(|n| format!("通知：{n}")));
            let (ok, no, parts) = tally(run, &st);
            l.push("流程已完成。".into());
            if ok + no > 0 {
                let left = if no > 0 { format!("，另有 {no} 条没达到、由用户决定接受") } else { "".into() };
                l.push(format!("验收标准达到 {ok} 条（{parts}）{left}。逐条证据：{}", cmd(&["report", &run.path()])));
            }
            l.push("产物：".into());
            l.extend(list("outputs").into_iter().take(12).map(|(n, p)| format!("- {n}：{p}")));
            return Ok(("ok", l.join("\n")));
        }
        Status::Stopped => {
            l.push(format!("已停止。继续用 {}", cmd(&["resume", &run.path()])));
            return Ok(("stopped", l.join("\n")));
        }
        Status::Failed => {
            if let Some(e) = &st.engine_error {
                l.push(format!("引擎出错：{e}（详情 {}/driver.log）", run.path()));
            }
            l.push("流程失败：".into());
            l.extend(list("failed").into_iter().map(|(k, e)| format!("- {k}：{}", tail(&e, 500))));
            l.push(format!("把失败原因告诉用户。原因排除后可以从失败处重跑：{} <节点>", cmd(&["retry", &run.path()])));
            return Ok(("failed", l.join("\n")));
        }
        _ => {}
    }
    if !fresh.is_empty() {
        let (solo, subs): (Vec<&String>, Vec<&String>) = fresh.iter().partition(|t| run.g().nodes[&st.tasks[*t].node].inline);
        if !subs.is_empty() {
            let par = if subs.len() > 1 { "（可以同时跑）" } else { "" };
            l.push(format!(
                "现在做：起 {} 个**新的**子 Agent{par}，提示词原样照抄，不要补充，也不要自己先读任务书：",
                subs.len()
            ));
            l.extend(subs.iter().map(|t| handout(run, &st, t)));
        }
        if !solo.is_empty() {
            l.push("现在做：由你自己在当前对话里完成，不要派给子 Agent：".into());
            l.extend(solo.iter().map(|t| handout(run, &st, t)));
        }
        l.push(format!("做完后运行：{again}"));
    } else if !opened.is_empty() {
        l.push("这些任务已经派出，还没交卷。对应的子 Agent 还在跑就等它；已经结束了就用同样的提示词重新起一个：".into());
        l.extend(opened.iter().map(|t| handout(run, &st, t)));
        l.push(format!("做完后运行：{again}"));
    }
    if !st.waits.is_empty() {
        l.push(asks(run, &st));
    }
    let _ = bin;
    Ok((if opened.is_empty() { "ask" } else { "do" }, l.join("\n")))
}
