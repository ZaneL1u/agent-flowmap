//! 任务书和给编排者看的文字。执行者只需要读任务书这一份：要做什么、做到什么程度算完、怎么交。

use crate::driver;
use crate::engine::{BLANK, allowed, cmd, ctx_of, item_value, result, word};
use crate::error::Result;
use crate::host;
use crate::progress;
use crate::render::one_line;
use crate::sched;
use crate::spec::{By, Criterion, Node};
use crate::store::{Issue, Proof, Run, State, Status, dump, now};
use crate::tpl::render;
use crate::work::tail;
use serde_json::{Map, Value, json};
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

/// 这一步现在是谁在做。
pub fn who_works(n: &Node) -> &'static str {
    match n.kind.as_str() {
        "agent" => "Agent 在做",
        _ => "引擎在跑",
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
    let own: Vec<String> = node
        .accept
        .iter()
        .filter(|c| c.by != By::Check)
        .map(line)
        .collect();
    if node.verdict {
        l.extend([String::new(), "## 逐条验收".into(), String::new()]);
        l.extend(own);
        if !ran.is_empty() {
            l.extend([
                String::new(),
                "下面这些由引擎跑命令来验，不用你管：".into(),
                String::new(),
            ]);
            l.extend(ran);
        }
        return l;
    }
    let mut later: Vec<String> = vec![];
    for (n, c) in run.g().judged_later(key) {
        let x = match &c.run {
            Some(r) => format!("- {}（引擎跑 `{r}`）", c.text),
            None => format!(
                "- {}（{}）",
                c.text,
                if n.kind == "human" {
                    "用户"
                } else {
                    "独立评审"
                }
            ),
        };
        if !later.contains(&x) {
            later.push(x);
        }
    }
    l.extend([
        String::new(),
        "## 验收标准".into(),
        String::new(),
        "全部达到才算做完。先看完再动手。".into(),
    ]);
    for (title, v) in [
        ("你要逐条核对并给出证据：", own),
        ("交卷时引擎会亲自跑：", ran),
        ("做完后别人会按这些来验，没达到会打回给你：", later),
    ] {
        if !v.is_empty() {
            l.extend([String::new(), title.into(), String::new()]);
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
        format!(
            "# {}{}",
            node.name,
            item.map_or(String::new(), |i| format!("（{i}）"))
        ),
        String::new(),
        format!("任务 `{tid}` · 工作目录 `{}`", run.work().display()),
        String::new(),
        "你只负责这一个任务。做完交卷，流程由引擎推进，不要去做别的步骤。不要运行 `flowmap next`，也不用看 agent-flowmap 的技能说明，那是给主会话的。".into(),
    ];
    let mut sec = |title: &str, body: String| {
        l.extend([String::new(), format!("## {title}"), String::new(), body]);
    };
    if let Some(r) = &node.role {
        sec("你的角色", render(r, &ctx)?.trim().into());
    }
    let mut goals = vec![];
    if !node.auto {
        for (k, s) in &g.stages {
            if let Some(goal) = s
                .goal
                .as_ref()
                .filter(|_| k.is_empty() || key.starts_with(&format!("{k}/")))
            {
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
    sec(
        "要做的事",
        render(node.prompt.as_deref().unwrap_or(""), &ctx)?
            .trim()
            .into(),
    );
    if let Some(i) = ctx.get("item") {
        sec("这一项", format!("```json\n{}\n```", dump(i)));
    }
    if let Some(f) = slot.feedback.as_ref().or(ns.feedback.as_ref()) {
        let mine = f
            .issues
            .iter()
            .filter(|i| item.is_none() || i.item.is_none() || i.item.as_deref() == item);
        let list: Vec<String> = mine.map(Issue::line).collect();
        if !list.is_empty() {
            sec(
                &format!("这是返工（{}）", f.by),
                format!(
                    "上一轮的产物和代码都还在，在它们基础上改，先解决下面的问题：\n\n{}",
                    list.join("\n")
                ),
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
            up.contains(&a.node)
                && node
                    .reads
                    .as_ref()
                    .is_none_or(|r| r.iter().any(|x| x == base))
        })
        .collect();
    if !arts.is_empty() {
        l.extend([
            String::new(),
            "## 可以用的上游产物（需要时再打开）".into(),
            String::new(),
        ]);
        l.extend(arts.iter().take(40).map(|(n, a)| {
            format!(
                "- {n}：`{}`{}",
                a.path,
                a.bytes
                    .map_or(String::new(), |b| format!("（{}）", size(b)))
            )
        }));
        if arts.len() > 40 {
            l.push(format!(
                "- 其余 {} 个见 `{}/state.json` 的 artifacts",
                arts.len() - 40,
                run.path()
            ));
        }
    }
    if !node.outputs.is_empty() {
        l.extend([
            String::new(),
            "## 必须写出的文件（路径相对工作目录）".into(),
            String::new(),
        ]);
        for o in &node.outputs {
            let opt = if o.must() { "" } else { "（可选）" };
            let desc = o.desc.as_ref().map_or(String::new(), |d| format!("：{d}"));
            l.push(format!("- `{}`{opt}{desc}", render(&o.path, &ctx)?));
            if let Some(s) = &o.schema {
                l.extend([
                    String::new(),
                    "  JSON，要符合：".into(),
                    "  ```json".into(),
                    format!("  {s}"),
                    "  ```".into(),
                ]);
            }
        }
    }
    if !node.tools.is_empty() {
        l.extend([String::new(), "## 可以调用的工具".into(), String::new()]);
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
            String::new(),
            "## 不要改动工作目录里的任何文件".into(),
            String::new(),
            "交卷时引擎会比对。要写临时文件就写到系统临时目录。".into(),
        ]),
        Some(v) => {
            l.extend([
                String::new(),
                "## 只能改这些路径（交卷时引擎会比对）".into(),
                String::new(),
            ]);
            l.extend(v.iter().map(|x| format!("- `{x}`")));
        }
    }
    let dir = run.path();
    let ask: Vec<&Criterion> = node.accept.iter().filter(|c| c.by != By::Check).collect();
    let mut send = cmd(&["submit", &dir, tid, "--summary", "一句话说做了什么"]);
    if !ask.is_empty() {
        let tpl: Map<String, Value> = ask
            .iter()
            .map(|c| (c.id.clone(), json!({"ok": true, "evidence": BLANK})))
            .collect();
        send = format!("{send} --accept - <<'JSON'\n{}\nJSON", dump(&tpl));
    }
    l.extend([
        String::new(),
        "## 交卷".into(),
        String::new(),
        format!("```bash\n{send}\n```"),
        String::new(),
    ]);
    let labs = sched::labels(g, key);
    if !labs.is_empty() {
        l.push(format!(
            "- 这一步要选分支，在 --summary 后面加 `--route <标签>`，可选：{}。",
            labs.join("、")
        ));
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
    let mine: Vec<String> = node
        .by(By::Human)
        .map(|c| format!("- {}", c.text))
        .collect();
    if !mine.is_empty() {
        s += &format!("\n要你判断的：\n{}", mine.join("\n"));
    }
    let done: Vec<String> = run
        .g()
        .nodes
        .iter()
        .filter(|(_, n)| node.auto && n.auto && n.level == node.level)
        .flat_map(|(k, n)| {
            n.accept
                .iter()
                .filter_map(move |c| st.accept.get(k)?.get(&c.id).map(|p| (c, p)))
        })
        .map(|(c, p)| {
            format!(
                "- {} {}（{}：{}）",
                if p.ok { "✓" } else { "✗" },
                c.text,
                who(p.by),
                one_line(&p.evidence, 160)
            )
        })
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
fn tally(st: &State) -> (usize, usize, String) {
    let all: Vec<&Proof> = st.accept.values().flat_map(|m| m.values()).collect();
    let ok = all.iter().filter(|p| p.ok).count();
    let part = |b: By| match all.iter().filter(|p| p.ok && p.by == b).count() {
        0 => None,
        n => Some(format!("{} {n}", who(b))),
    };
    let parts: Vec<String> = [By::Check, By::Review, By::Human, By::Own]
        .into_iter()
        .filter_map(part)
        .collect();
    (ok, all.len() - ok, parts.join("、"))
}

fn handout(run: &Run, st: &State, tid: &str) -> String {
    let n = &run.g().nodes[&st.tasks[tid].node];
    let m = n
        .model
        .as_ref()
        .map_or(String::new(), |m| format!("（模型 {m}）"));
    format!("- {}{m}：`{}`", n.name, order(run, tid))
}

/// 给执行者的提示词。只有一句：其余的都在任务书里。
fn order(run: &Run, tid: &str) -> String {
    format!(
        "读 {}/brief.md，照它做完并交卷。",
        run.task_dir(tid).display()
    )
}

/// 停下等人时要转告用户的内容。`chat`：装了 hook，用户在聊天里回复就行。
pub fn asks(run: &Run, st: &State, chat: bool) -> String {
    let mut l = vec!["需要用户决定（你不能代答）。把下面的内容原样告诉用户：".to_string()];
    for (c, w) in &st.waits {
        l.push(String::new());
        l.push(format!(
            "[{c}] {}{}",
            run.g().nodes[&w.node].name,
            w.item
                .as_ref()
                .map_or(String::new(), |i| format!("（{i}）"))
        ));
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
        if chat {
            let say = w.actions.iter().map(|a| {
                let need = match a.as_str() {
                    "reject" => " 原因",
                    "answer" => " 内容",
                    _ => "",
                };
                format!("「{} {c}{need}」", word(a))
            });
            l.push(format!(
                "  请在聊天里回复其中一句：{}",
                say.collect::<Vec<_>>().join("　")
            ));
        } else {
            let can: Vec<&str> = w.actions.iter().map(|a| word(a)).collect();
            l.push(format!(
                "  请用户自己打开终端运行下面这条命令，按提示选 {}（在聊天里回复没有用）：\n  {}",
                can.join(" / "),
                cmd(&["decide", &run.path(), c])
            ));
        }
    }
    l.join("\n")
}

/// `next` 的一次回答。文字版和 JSON 版说的是同一件事。
pub struct Turn {
    /// do / ask / working / ok / failed / stopped
    pub status: &'static str,
    pub strip: String,
    pub body: String,
    /// 然后做什么：一句话，外加至多一条可以原样运行的命令
    pub then: (String, Option<String>),
    pub tasks: Vec<Value>,
}

impl Turn {
    pub fn word(&self) -> &'static str {
        match self.status {
            "do" => "DO",
            "ask" => "ASK",
            "working" => "WORKING",
            "ok" => "DONE",
            "failed" => "FAILED",
            _ => "STOPPED",
        }
    }

    /// 形状永远一样：第一行是状态，最后一段是下一个动作。能力弱的模型只看头尾也不会走错。
    pub fn text(&self) -> String {
        let (say, run) = &self.then;
        let run = run.as_ref().map_or(String::new(), |c| format!("\n{c}"));
        format!(
            "状态：{}\n{}\n\n{}\n\n然后：{say}{run}",
            self.word(),
            self.strip,
            self.body
        )
    }
}

/// 现在该做什么。可以反复运行，不会推进流程，也不会重复派活。
pub fn next(run: &Run, wait: f64) -> Result<Turn> {
    let end = Instant::now() + Duration::from_secs_f64(wait);
    let again = cmd(&["next", &run.path()]);
    if host::worker() == Some(true) && run.leader().is_some_and(|l| Some(l) != host::thread()) {
        let st = run.state()?;
        return Ok(Turn {
            status: "do",
            strip: strip(run, &st),
            body: "你是被派来做一个任务的子 Agent。流程由主会话推进，这里没有你要做的事。".into(),
            then: (
                "照你手里的任务书做完并交卷；已经交过了就停下，只回复一行结论。".into(),
                None,
            ),
            tasks: vec![],
        });
    }
    if let Some(s) = host::session() {
        run.bind(&s)?;
    }
    if let Some(t) = host::thread() {
        run.lead(&t)?;
    }
    if run.state()?.status == Status::Running && !driver::alive(run)? {
        driver::spawn(run)?;
        std::thread::sleep(Duration::from_millis(80));
    }
    let own = run.meta.agent_cmd.is_some();
    let (st, opened, fresh, news) = loop {
        let busy = driver::alive(run)?;
        let st = run.state()?;
        let opened: Vec<String> = st
            .tasks
            .iter()
            .filter(|(_, t)| !own && t.open && t.kind == "agent")
            .map(|(k, _)| k.clone())
            .collect();
        let fresh: Vec<String> = opened
            .iter()
            .filter(|t| st.tasks[*t].handed.is_none() && run.task_dir(t).join("brief.md").is_file())
            .cloned()
            .collect();
        let news: Vec<String> = st
            .waits
            .iter()
            .filter(|(_, w)| !w.shown)
            .map(|(c, _)| c.clone())
            .collect();
        let ready = !sched::ready(run.g(), &st).is_empty();
        let quiet = !busy && !ready;
        let over = st.status != Status::Running;
        if over
            || !fresh.is_empty()
            || !news.is_empty()
            || (quiet && (!opened.is_empty() || !st.waits.is_empty()))
        {
            break (st, opened, fresh, news);
        }
        if Instant::now() > end {
            let at: Vec<&str> = st
                .tasks
                .values()
                .filter(|t| t.open)
                .map(|t| t.node.as_str())
                .collect();
            return Ok(Turn {
                status: "working",
                strip: strip(run, &st),
                body: format!("引擎还在跑：{}。没有出错，也不用你做什么。", at.join("、")),
                then: ("再运行一次，继续等：".into(), Some(again)),
                tasks: vec![],
            });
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
            let mine: Vec<String> = fresh
                .into_iter()
                .filter(|t| s.tasks[t].handed.is_none())
                .collect();
            for t in &mine {
                s.tasks[t].handed = Some(now());
            }
            s.waits
                .iter_mut()
                .filter(|(c, _)| news.contains(c))
                .for_each(|(_, w)| w.shown = true);
            Ok(mine)
        })?
    };
    let turn = |status, body: Vec<String>, say: &str, run_: Option<String>| Turn {
        status,
        strip: strip(run, &st),
        body: body.join("\n"),
        then: (say.into(), run_),
        tasks: vec![],
    };
    if st.status != Status::Running {
        let (status, body, say, c) = over(run, &st);
        return Ok(turn(status, body, &say, c));
    }
    if opened.is_empty() {
        return Ok(turn(
            "ask",
            vec![asks(run, &st, host::hooked(run))],
            "结束这一轮，等用户回复。用户决定之后再运行：",
            Some(again),
        ));
    }
    let mut l = vec![];
    let old = fresh.is_empty();
    let todo = if old { &opened } else { &fresh };
    let (solo, subs): (Vec<&String>, Vec<&String>) = todo
        .iter()
        .partition(|t| run.g().nodes[&st.tasks[*t].node].inline);
    if old && !subs.is_empty() {
        l.push("下面的任务之前派出去了，还没交卷。对应的子 Agent 还在跑就等它；已经结束了，就用同样的提示词重新起一个：".into());
    } else if !subs.is_empty() {
        let par = if subs.len() > 1 {
            "（可以同时跑）"
        } else {
            ""
        };
        l.push(format!(
            "现在做：起 {} 个**新的**子 Agent{par}，{}。提示词原样照抄，不要补充，也不要自己先读任务书：",
            subs.len(),
            host::subagent()
        ));
    }
    l.extend(subs.iter().map(|t| handout(run, &st, t)));
    if !solo.is_empty() {
        l.push("现在做：由你自己在当前对话里完成，不要派给子 Agent：".into());
        l.extend(solo.iter().map(|t| handout(run, &st, t)));
    }
    if !st.waits.is_empty() {
        l.extend([String::new(), asks(run, &st, host::hooked(run))]);
    }
    l.extend([
        String::new(),
        "流程还没走完，不要在这里结束。有疑问要问用户，用任务书末尾的提问命令交上来，不要直接在聊天里问：那样流程不知道你在等人。".into(),
    ]);
    let mut t = turn(
        "do",
        l,
        "上面的做完（交卷返回 ACCEPTED）之后，马上运行：",
        Some(again),
    );
    t.tasks = todo
        .iter()
        .map(|tid| {
            let n = &run.g().nodes[&st.tasks[tid.as_str()].node];
            json!({
                "id": tid, "name": n.name, "by": if n.inline { "self" } else { "subagent" },
                "model": n.model, "prompt": order(run, tid), "handedOut": old,
            })
        })
        .collect();
    Ok(t)
}

fn strip(run: &Run, st: &State) -> String {
    progress::strip(run, st, progress::Style::default())
}

/// 已经不在跑了：走完、停止或失败。
fn over(run: &Run, st: &State) -> (&'static str, Vec<String>, String, Option<String>) {
    let r = result(run, st);
    let list = |k: &str| -> Vec<(String, String)> {
        r[k].as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
            .collect()
    };
    let mut l = vec![];
    match st.status {
        Status::Ok => {
            let last = st.notices.len().saturating_sub(3);
            l.extend(st.notices[last..].iter().map(|n| format!("通知：{n}")));
            let (ok, no, parts) = tally(st);
            l.push("流程已完成。".into());
            if ok + no > 0 {
                let left = if no > 0 {
                    format!("，另有 {no} 条没达到、由用户决定接受")
                } else {
                    String::new()
                };
                l.push(format!("验收标准达到 {ok} 条（{parts}）{left}。"));
            }
            let out = list("outputs");
            if !out.is_empty() {
                l.push("产物：".into());
            }
            l.extend(out.iter().take(12).map(|(n, p)| format!("- {n}：{p}")));
            (
                "ok",
                l,
                "用几句话把结果和产物告诉用户，流程到此结束。想看每条标准的证据：".into(),
                Some(cmd(&["report", &run.path()])),
            )
        }
        Status::Stopped => {
            l.push("这次运行已经停止。".into());
            (
                "stopped",
                l,
                "告诉用户已停止。用户要求继续时才运行：".into(),
                Some(cmd(&["resume", &run.path()])),
            )
        }
        _ => {
            if let Some(e) = &st.engine_error {
                l.push(format!("引擎出错：{e}（详情 {}/driver.log）", run.path()));
            }
            l.push("流程失败：".into());
            let failed = list("failed");
            l.extend(
                failed
                    .iter()
                    .map(|(k, e)| format!("- {k}：{}", tail(e, 500))),
            );
            let at = failed.first().map_or("<步骤>", |x| x.0.as_str());
            (
                "failed",
                l,
                "把失败原因告诉用户，不要自己绕过这一步。原因排除后从失败处重跑：".into(),
                Some(cmd(&["retry", &run.path(), at])),
            )
        }
    }
}
