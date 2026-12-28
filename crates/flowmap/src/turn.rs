//! `next` 的回答：告诉带流程的那个 Agent 现在该做什么。可以反复运行，不会推进流程，也不会重复派活。

use crate::brief::who;
use crate::driver;
use crate::engine::{cmd, result, word};
use crate::error::Result;
use crate::host;
use crate::progress;
use crate::sched;
use crate::spec::By;
use crate::store::{Proof, Run, State, Status, epoch, now};
use crate::work::tail;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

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
pub fn order(run: &Run, tid: &str) -> String {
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
    let begun = Instant::now();
    let end = begun + Duration::from_secs_f64(wait);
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
        // 派出去的子 Agent 还没交卷：可能还在后台跑，先等，不要马上又说一遍把它派出去
        let out = host::delegates()
            && !opened.is_empty()
            && opened
                .iter()
                .all(|t| !run.g().nodes[&st.tasks[t].node].inline);
        if over
            || !fresh.is_empty()
            || !news.is_empty()
            || (quiet && !out && (!opened.is_empty() || !st.waits.is_empty()))
        {
            break (st, opened, fresh, news);
        }
        // hook 在工作却没看见子 Agent 起来，多半是上次的输出没被看到，不用等满
        let lost = begun.elapsed().as_secs_f64() > GRACE
            && host::hooked(run)
            && opened.iter().any(|t| !st.tasks[t].taken);
        if (Instant::now() > end || lost) && quiet && out {
            return Ok(pending(run, &st, &opened, again));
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
        if !(busy || quiet && out) {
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
    if !old && opened.len() > fresh.len() {
        l.push(format!(
            "之前派出去的 {} 个还在做，不用重新派。",
            opened.len() - fresh.len()
        ));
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
    t.tasks = todo.iter().map(|tid| job(run, &st, tid, old)).collect();
    Ok(t)
}

fn job(run: &Run, st: &State, tid: &str, old: bool) -> Value {
    let n = &run.g().nodes[&st.tasks[tid].node];
    json!({
        "id": tid, "name": n.name, "by": if n.inline { "self" } else { "subagent" },
        "model": n.model, "prompt": order(run, tid), "handedOut": old,
    })
}

/// 起子 Agent 到 hook 看见它，中间最多隔这么久（秒）。
const GRACE: f64 = 3.0;

/// 只剩派出去的子 Agent 在做。等过了还没交卷，就请主会话看一眼它是还在跑，还是已经没了。
fn pending(run: &Run, st: &State, opened: &[String], again: String) -> Turn {
    let (on, off): (Vec<&String>, Vec<&String>) =
        opened.iter().partition(|t| st.tasks[t.as_str()].taken);
    let mut l = vec![];
    if !on.is_empty() {
        l.push("子 Agent 正在做，还没交卷：".to_string());
        l.extend(on.iter().map(|t| {
            let min = ((epoch() - st.tasks[t.as_str()].issued) / 60.0).floor();
            format!("{}（开始 {min} 分钟了）", handout(run, st, t))
        }));
    }
    // 引擎只知道提示词给过，不知道有没有人接。断言“还在做”，漏看了的主会话就会一直等下去
    if !off.is_empty() {
        l.push(format!(
            "现在做：下面的任务还没看到有子 Agent 接手，引擎不会替你起。你还没有为它起过子 Agent，就现在起，{}，提示词原样照抄；已经起过、还在跑的，不要重复起：",
            host::subagent()
        ));
        l.extend(off.iter().map(|t| handout(run, st, t)));
    }
    let say = if off.is_empty() {
        format!(
            "它还在跑，就{}，不要另起一个；它已经结束却没交卷，先用上面的提示词重新起一个，再运行：",
            host::linger()
        )
    } else {
        "起好以后，等它交卷，再运行：".into()
    };
    if !st.waits.is_empty() {
        l.extend([String::new(), asks(run, st, host::hooked(run))]);
    }
    Turn {
        status: if off.is_empty() { "working" } else { "do" },
        strip: strip(run, st),
        body: l.join("\n"),
        then: (say, Some(again)),
        tasks: off.iter().map(|t| job(run, st, t, true)).collect(),
    }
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
