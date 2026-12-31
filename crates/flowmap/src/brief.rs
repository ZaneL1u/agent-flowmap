//! 任务书。执行者只需要读这一份：要做什么、前面定了什么、做到什么程度算完、怎么交。

use crate::engine::{BLANK, allowed, cmd, ctx_of, graph_name, item_value};
use crate::error::Result;
use crate::render::one_line;
use crate::sched;
use crate::spec::{By, Criterion, Node};
use crate::store::{Feedback, Issue, Run, State, Status, dump};
use crate::tpl::{render, text};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

/// 一个输入在任务书里最多写这么多字。
const LONG: usize = 600;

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

/// 哪条流程、做完给谁用。只点名，不展开：它不需要知道别的步骤怎么做。
fn place(run: &Run, key: &str) -> String {
    let g = run.g();
    let (mut to, mut stack, mut seen) = (vec![], vec![key.to_string()], HashSet::new());
    while let Some(k) = stack.pop() {
        for e in g.out(&k).filter(|e| seen.insert(e.to.clone())) {
            let n = &g.nodes[&e.to];
            if matches!(n.kind.as_str(), "enter" | "leave") {
                stack.push(e.to.clone());
            } else {
                to.push(n.name.as_str());
            }
        }
    }
    let after = if to.is_empty() {
        "最后一步".into()
    } else {
        format!("做完交给：{}", to.join("、"))
    };
    format!("流程「{}」· {after}", graph_name(g))
}

/// 流程的输入里，正文没有提到的那些。正文写了 `{{inputs.x}}` 的已经在上下文里，不重复。
fn given(run: &Run, node: &Node, ctx: &Value) -> Vec<String> {
    let raw = format!(
        "{}{}",
        node.prompt.as_deref().unwrap_or(""),
        node.role.as_deref().unwrap_or("")
    );
    let desc = |k: &str| {
        run.g().top.inputs.as_ref()?["properties"][k]["description"]
            .as_str()
            .map(|d| format!("（{d}）"))
    };
    ctx["inputs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| !raw.contains(&format!("inputs.{k}")) && !v.is_null() && *v != "")
        .map(|(k, v)| {
            let t = text(v);
            let cut = if t.chars().count() > LONG {
                format!(
                    "…（后面还有，完整的在 `{}/run.json` 的 inputs 里）",
                    run.path()
                )
            } else {
                String::new()
            };
            let t: String = t.chars().take(LONG).collect();
            format!("- {k}{}：{t}{cut}", desc(k).unwrap_or_default())
        })
        .collect()
}

/// 前面的步骤得出了什么，用户说过什么。产物是详情，这里是一眼能看完的结论。
/// 评审只看用户说过的：执行者怎么评价自己，不该影响它的判断。
fn known(run: &Run, st: &State, key: &str, node: &Node) -> Vec<String> {
    let g = run.g();
    let up = g.ancestors(key);
    let mut l = vec![];
    for k in g.real().filter(|k| up.contains(*k)) {
        let (n, s) = (&g.nodes[k], &st.nodes[k]);
        if s.status != Status::Ok {
            continue;
        }
        if let Some(x) = s.summary.as_ref().filter(|_| {
            (n.kind == "agent" && !n.auto && !node.verdict && n.for_each.is_none())
                || (n.kind == "human" && !n.notify)
        }) {
            // 用户的原话是要照着做的，多留一些
            let most = if n.kind == "human" { 800 } else { 200 };
            l.push(format!("- {}：{}", n.name, one_line(x, most)));
        }
        let items = s.items.iter().flatten();
        for (at, a) in std::iter::once((None, &s.answer))
            .chain(items.map(|(i, x)| (Some(i), &x.answer)))
            .filter_map(|(i, a)| Some((i, a.as_ref()?)))
        {
            let at = at.map_or(String::new(), |i| format!("（{i}）"));
            l.push(format!(
                "- 用户在「{}」{at}说过：{}",
                n.name,
                one_line(a, 400)
            ));
        }
    }
    l.split_off(l.len().saturating_sub(12))
}

fn mine(f: &Feedback, item: Option<&str>) -> Vec<Issue> {
    f.issues
        .iter()
        .filter(|i| item.is_none() || i.item.is_none() || i.item.as_deref() == item)
        .cloned()
        .collect()
}

/// 返工要交代三件事：这次要改什么，哪条是反复没过的，以前改好的别再弄坏。
fn again(now: &Feedback, past: &[Feedback], item: Option<&str>) -> Option<String> {
    let list = mine(now, item);
    if list.is_empty() {
        return None;
    }
    let old: Vec<Vec<Issue>> = past.iter().rev().skip(1).map(|f| mine(f, item)).collect();
    let times = |i: &Issue| {
        old.iter()
            .take_while(|v| v.iter().any(|o| o.same(i)))
            .count()
            + 1
    };
    let mut stuck = false;
    let lines: Vec<String> = list
        .iter()
        .map(|i| match times(i) {
            1 => i.line(),
            n => {
                stuck = true;
                format!("{}\n  **这一条已经连续 {n} 次没过。**", i.line())
            }
        })
        .collect();
    let mut s = format!(
        "上一轮的产物和代码都还在，在它们基础上改，先解决下面的问题：\n\n{}",
        lines.join("\n")
    );
    if stuck {
        s += "\n\n反复没过，说明上次的改法没有碰到原因。先复现，弄清为什么没过，再换一种改法；判断是标准本身有问题，就按「交卷」里的写法问用户。";
    }
    let mut fixed: Vec<&Issue> = vec![];
    for o in old.iter().flatten() {
        if !list.iter().chain(fixed.iter().copied()).any(|i| i.same(o)) {
            fixed.push(o);
        }
    }
    if !fixed.is_empty() {
        let l: Vec<String> = fixed
            .iter()
            .take(8)
            .map(|i| format!("- {}", one_line(&i.title, 160)))
            .collect();
        s += &format!("\n\n更早指出过、已经改好的，别再弄坏：\n\n{}", l.join("\n"));
    }
    Some(s)
}

/// 评审每次都是新的 Agent。把它的前任上一轮提的问题带上，先核对改没改好，免得每轮换一套说法。
fn asked_before(st: &State, key: &str, node: &Node) -> Vec<String> {
    if !node.verdict {
        return vec![];
    }
    let mut l: Vec<String> = node
        .reject_to
        .iter()
        .filter_map(|t| {
            st.nodes[t]
                .past
                .iter()
                .rev()
                .find(|f| f.from.split(' ').any(|x| x == key))
        })
        .flat_map(|f| f.issues.iter().map(Issue::line))
        .collect();
    l.dedup();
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
        place(run, key),
        String::new(),
        "你只负责这一个任务。做完交卷，流程由引擎推进，不要去做别的步骤。不要运行 `flowmap next`，也不用看 run-flowmap-workflow 技能，那是给主会话的。".into(),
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
    let have = given(run, node, &ctx);
    if !have.is_empty() {
        sec("流程的输入", have.join("\n"));
    }
    if let Some(i) = ctx.get("item") {
        sec("这一项", format!("```json\n{}\n```", dump(i)));
    }
    if let Some(f) = slot.feedback.as_ref().or(ns.feedback.as_ref()) {
        if let Some(t) = again(f, &ns.past, item) {
            sec(&format!("这是返工（{}）", f.by), t);
        }
    }
    let wait: Vec<String> = st
        .waits
        .values()
        .filter(|w| w.kind == sched::ASIDE && w.node == *key && item.is_none())
        .map(|w| {
            let i = w.item.as_deref().unwrap_or("");
            format!("- {i}：{}", one_line(&w.reason, 300))
        })
        .collect();
    if !wait.is_empty() {
        sec(
            "先放在一边的几项",
            format!(
                "已经记下要问用户，这一轮不用管，也不用再提：\n\n{}",
                wait.join("\n")
            ),
        );
    }
    let mut stuck: Vec<String> = vec![];
    if t.dropped > 0 {
        stuck.push(
            "上一个接手的没有交卷就结束了，工作目录里可能有它的半成品。先看看改了什么，再接着做。"
                .into(),
        );
    }
    if !t.problems.is_empty() {
        let l: Vec<String> = t.problems.iter().map(|p| format!("- {p}")).collect();
        stuck.push(format!("最近一次交卷被退回的原因：\n\n{}", l.join("\n")));
    } else if let Some(x) = &slot.trouble {
        stuck.push(format!("上次没做成的原因：\n\n{x}"));
    }
    if !stuck.is_empty() {
        sec("这个任务之前做过一次", stuck.join("\n\n"));
    }
    let before = asked_before(st, key, node);
    if !before.is_empty() {
        sec(
            "上一轮评审提过的问题",
            format!(
                "先逐条核对改好了没有，再按标准从头验一遍：\n\n{}",
                before.join("\n")
            ),
        );
    }
    let facts = known(run, st, key, node);
    if !facts.is_empty() {
        sec("前面已经确定的", facts.join("\n"));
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
            let base = n.split([':', '[']).next().unwrap_or(n);
            let what = g.nodes[&a.node]
                .outputs
                .iter()
                .find(|o| o.name == base)
                .and_then(|o| o.desc.as_ref())
                .map_or(String::new(), |d| format!("，{d}"));
            format!(
                "- {n}：`{}`{}{what}",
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
            "- 标准以外、但确实影响使用的问题：加 `--issues '[{\"title\": \"问题\", \"detail\": \"证据和怎么改\"}]'`。**附了就会打回重做**，哪怕标准都达到了，所以只写上一步改得了、这一轮非改不可的；其余的写进 --summary，不会丢。".into(),
        );
        if node.reject_to.iter().any(|t| g.nodes[t].for_each.is_some()) {
            l.push("- 只有某几项没达到时，在那条结论里加 `\"items\": [\"项的 key\"]`，其余项就不用重做。".into());
        }
    }
    if !node.verdict && !node.reject_to.is_empty() {
        let to: Vec<&str> = node
            .reject_to
            .iter()
            .map(|k| g.nodes[k].name.as_str())
            .collect();
        l.push(format!(
            "- 动手后发现前面「{}」给的结论不成立，不要将就着做，也不要自己去改它：`{} --issues '[{{\"title\": \"哪里不成立\", \"detail\": \"证据\"}}]'`，引擎会退回去重做。",
            to.join("」「"),
            cmd(&["submit", &dir, tid, "--outcome", "rework", "--summary", "一句话原因"])
        ));
    }
    if !node.verdict && item.is_none() {
        l.push(
            "- **只有其中几项拿不准**（材料自相矛盾、缺信息）：别停下，也不要替用户定。把其余的都做完，这几项先按最说得通的写，交卷时加 `--aside '[{\"item\": \"哪一项\", \"question\": \"哪里拿不准、有哪几种选法\"}]'`。其余的会接着往下走，这几项由引擎去问用户。只写在 --summary 里没有用，没人会去问。".into(),
        );
    }
    l.extend([
        "- 返回 REJECTED：按列出的问题改好，再交一次。".into(),
        format!(
            "- {}：`{} \"要问的问题\"`，不要自己猜。",
            if item.is_none() && !node.verdict {
                "整件事都缺信息、不问用户就没法往下做"
            } else {
                "缺信息、必须问用户才能继续"
            },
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
