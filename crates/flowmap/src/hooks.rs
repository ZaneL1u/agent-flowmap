//! 宿主 hook：让"按图走"不只靠模型自觉。
//!
//! - `stop`：手里还有没交卷的任务就想结束这一轮时，拦下来并告诉它下一条命令；
//! - `substop`：子 Agent 没交卷就想结束时，同样拦下来；拦不住就把任务放回去重新派；
//! - `prompt`：用户在聊天里回复「批准 k7qm」，由宿主把原话交给引擎，不经过模型转述；
//! - `pretool`：不让子 Agent 记录用户的决定，也不让谁手改运行记录；
//! - `progress`：每走一步，把进度图直接显示给用户，不经过模型，也不花 token；
//! - `session`：压缩或恢复会话之后，提醒还有一条流程没走完。
//!
//! 全局和工作区都装了的话，有的宿主（Codex、Cursor）会把同一个 hook 同时跑两遍，
//! 所以每一种都要做到重复运行和只运行一次结果一样。
//!
//! 它们防的是走偏和偷懒，不是安全边界：同一台机器、同一个用户下，铁了心绕过总有办法。

use crate::engine::{Decision, WORDS, cmd, decide, dropped, graph_name, taken};
use crate::error::Result;
use crate::progress;
use crate::sched;
use crate::store::{DIR, Run, Status, all_runs, epoch, home, lock, slug, write};
use crate::turn::order;
use regex::Regex;
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::sync::LazyLock;

const MORE: &[(&str, &str)] = &[
    ("approve", "通过"),
    ("approve", "同意"),
    ("approve", "接受"),
    ("reject", "驳回"),
    ("answer", "回答"),
    ("stop", "停止"),
];
const MAX_BLOCKS: u64 = 3;
/// 隔这么短又来一次，是同一个 hook 装了两份，不是模型又试了一次。单位秒。
const TWICE: f64 = 1.0;

pub fn verb(w: &str) -> Option<&'static str> {
    let w = w.to_lowercase();
    WORDS
        .iter()
        .chain(MORE)
        .find(|(k, zh)| *k == w || *zh == w)
        .map(|(k, _)| *k)
}

static SAY: LazyLock<Regex> = LazyLock::new(|| {
    let v: Vec<&str> = WORDS
        .iter()
        .chain(MORE)
        .flat_map(|(k, zh)| [*k, *zh])
        .collect();
    Regex::new(&format!(
        r"(?si)^\s*({})\s*[「\[]?([a-z2-9]{{4}})($|[^a-z0-9].*$)",
        v.join("|")
    ))
    .unwrap()
});
static BANNED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\bflowmap['"]?\s+(hook|_drive)\b"#).unwrap());

static DECIDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\bflowmap['"]?\s+decide\b"#).unwrap());

/// 会推进流程的命令：运行它们之后，进度可能变了。
static MOVES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\bflowmap['"]?\s+(start|run|next|submit|decide|retry|resume)\b"#).unwrap()
});

/// 三种说法：Codex 和 Claude Code 一样；Cursor、Antigravity 各有各的字段。
/// 多写一个它不认识的字段，有的宿主会把整个回答丢掉，所以每家只说自己那一种。
#[derive(Clone, Copy, PartialEq)]
enum Say {
    Claude,
    Cursor,
    Antigravity,
}

/// 各家宿主给的字段名不一样，先统一。
struct In {
    say: Say,
    session: String,
    cwd: PathBuf,
    /// 在子 Agent 里触发的
    sub: bool,
    tool: String,
    command: String,
    file: String,
    /// 起子 Agent 时说的话
    order: String,
}

/// 把里面的文字都拼起来：各家起子 Agent 的参数名不同，要找的那句话是一样的。
fn words(v: &Value, out: &mut String) {
    match v {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(a) => a.iter().for_each(|x| words(x, out)),
        Value::Object(o) => o.values().for_each(|x| words(x, out)),
        _ => {}
    }
}

/// 这个工具是用来起子 Agent 的，取出派活的话。
fn order_in(tool: &str, args: &Value) -> String {
    let mut s = String::new();
    if matches!(tool, "Agent" | "Task" | "invoke_subagent" | "spawn_agent") {
        words(args, &mut s);
    }
    s
}

impl In {
    fn new(d: &Value) -> In {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let first = |v: &[&Value]| v.iter().map(|x| s(x)).find(|x| !x.is_empty());
        let inp = &d["tool_input"];
        if !d["conversationId"].is_null() {
            let (id, args) = (s(&d["conversationId"]), &d["toolCall"]["args"]);
            let root = first(&[&d["rootConversationId"]]).unwrap_or_else(|| id.clone());
            let path = |(k, v): (&String, &Value)| {
                let k = k.to_lowercase();
                (k.contains("file") || k.contains("path")).then(|| s(v))
            };
            return In {
                say: Say::Antigravity,
                sub: root != id,
                session: root,
                cwd: first(&[&d["cwd"], &d["workspacePaths"][0]])
                    .unwrap_or_else(|| ".".into())
                    .into(),
                tool: match s(&d["toolCall"]["name"]).as_str() {
                    "run_command" => "Bash".into(),
                    "write_file" | "edit_file" => "Write".into(),
                    x => x.into(),
                },
                command: s(&args["CommandLine"]),
                file: args
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(path)
                    .find(|p| record(p))
                    .unwrap_or_default(),
                order: order_in(&s(&d["toolCall"]["name"]), args),
            };
        }
        In {
            say: if d["cursor_version"].is_null() && d["conversation_id"].is_null() {
                Say::Claude
            } else {
                Say::Cursor
            },
            session: first(&[&d["conversation_id"], &d["session_id"]]).unwrap_or_default(),
            cwd: first(&[&d["cwd"], &d["workspace_roots"][0]])
                .unwrap_or_else(|| ".".into())
                .into(),
            sub: !s(&d["agent_id"]).is_empty(),
            tool: s(&d["tool_name"]),
            command: first(&[&inp["command"], &d["command"]]).unwrap_or_default(),
            file: s(&inp["file_path"]),
            order: order_in(&s(&d["tool_name"]), inp),
        }
    }

    fn shell(&self) -> bool {
        matches!(self.tool.as_str(), "" | "Bash" | "Shell")
    }

    fn runs(&self) -> impl Iterator<Item = Run> {
        all_runs(Some(&self.cwd))
            .into_iter()
            .filter_map(|p| Run::open(&p).ok())
    }

    /// 还没结束的运行里，归这个会话管的，或者还不知道归谁管的。
    fn mine(&self) -> Vec<Run> {
        self.runs()
            .filter(|r| r.state().is_ok_and(|s| s.status == Status::Running))
            .filter(|r| r.session().is_none_or(|s| s == self.session))
            .collect()
    }

    /// 确定归这个会话管的。别人的流程，不拦这边的对话。
    fn bound(&self) -> Vec<Run> {
        let mut v = self.mine();
        v.retain(|r| r.session().is_some());
        v
    }

    /// 拦住，不让它结束。
    fn block(&self, why: &str) -> Value {
        match self.say {
            Say::Claude => json!({"decision": "block", "reason": why}),
            Say::Cursor => json!({"followup_message": why}),
            Say::Antigravity => json!({"decision": "continue", "reason": why}),
        }
    }

    fn deny(&self, why: &str) -> Value {
        match self.say {
            Say::Claude => {
                json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": why}})
            }
            Say::Cursor => json!({"permission": "deny", "agent_message": why}),
            Say::Antigravity => json!({"decision": "deny", "reason": why}),
        }
    }

    fn context(&self, event: &str, text: &str, user: Option<&str>) -> Value {
        match self.say {
            Say::Claude => {}
            Say::Cursor => return json!({"additional_context": text}),
            Say::Antigravity => {
                return json!({"injectSteps": [{"systemMessage": {"systemMessage": text}}]});
            }
        }
        let mut v =
            json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}});
        if let Some(u) = user {
            v["systemMessage"] = json!(u);
        }
        v
    }
}

/// 宿主自己会在后台任务结束后叫醒主会话，这时让它停下来等是对的。
fn waiting_for_agent(d: &Value) -> bool {
    d["background_tasks"].as_array().is_some_and(|v| {
        v.iter().any(|t| {
            let on = t["status"].as_str().is_none_or(|s| s == "running");
            let ours = t["command"].as_str().is_some_and(|c| MOVES.is_match(c));
            on && (t["type"] == "subagent" || ours)
        })
    })
}

fn stop(d: &Value, i: &In) -> Result<Value> {
    if i.say == Say::Antigravity {
        // 只拦“它自己觉得说完了”。报错、用户取消、还有东西在后台跑，都不拦
        if d["terminationReason"] != "NO_TOOL_CALL" || d["fullyIdle"] == json!(false) {
            return Ok(Value::Null);
        }
        if i.sub {
            return substop(d, i);
        }
    }
    // 子 Agent 只管交卷，流程走没走完不归它；用户自己中断的也不拦
    if i.sub || waiting_for_agent(d) || d["status"].as_str().is_some_and(|s| s != "completed") {
        return Ok(Value::Null);
    }
    for r in i.bound() {
        let st = r.state()?;
        let todo = st.tasks.values().any(|t| t.open && t.kind == "agent");
        if r.meta.agent_cmd.is_some() || (!st.waits.is_empty() && !todo) {
            continue;
        }
        // 同一处进度最多拦几次：真做不下去时要放它停下来，不能死循环
        let _lk = lock(&r.dir.join("stop-hook.lock"), true)?;
        let mark = r.dir.join("stop-hook.json");
        let old: Value = std::fs::read_to_string(&mark)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let same = old["seq"] == json!(st.seq);
        if same && epoch() - old["at"].as_f64().unwrap_or(0.0) < TWICE {
            return Ok(Value::Null);
        }
        let n = if same {
            old["n"].as_u64().unwrap_or(0) + 1
        } else {
            1
        };
        write(
            &mark,
            &json!({"seq": st.seq, "n": n, "at": epoch()}).to_string(),
        )?;
        if n > MAX_BLOCKS {
            continue;
        }
        let why = format!(
            "流程「{}」还没走完，不能在这里结束。运行：{}（确实做不下去：把原因告诉用户，再运行 {}）",
            graph_name(r.g()),
            cmd(&["next", &r.path()]),
            cmd(&["stop", &r.path()])
        );
        return Ok(i.block(&why));
    }
    Ok(Value::Null)
}

/// 从开头读一段就够：派活的那句话在最前面，会话记录本身可能有几十 MB。
fn head(path: &str) -> String {
    let mut b = vec![];
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(512 * 1024).read_to_end(&mut b);
    }
    String::from_utf8_lossy(&b).into_owned()
}

/// 子 Agent 没交卷就想结束：提醒它；提醒过还是走了，就把任务放回去，主会话运行 `next` 时会重新派。
fn substop(d: &Value, i: &In) -> Result<Value> {
    if waiting_for_agent(d) {
        return Ok(Value::Null);
    }
    let s = |k: &str| d[k].as_str().unwrap_or("");
    let said = match i.say {
        Say::Claude => head(s("agent_transcript_path")),
        Say::Cursor => format!("{}\n{}", s("task"), head(s("agent_transcript_path"))),
        Say::Antigravity => head(s("transcriptPath")),
    };
    let who = ["agent_id", "conversationId", "agent_transcript_path"];
    let who = who.iter().map(|k| s(k)).find(|x| !x.is_empty());
    // 自己带着流程走的子 Agent 也会写出派活的那句话，但它在那之前先运行过 flowmap
    let lead = MOVES.find(&said).map_or(said.len(), |m| m.start());
    for r in i.runs() {
        let st = r.state()?;
        if st.status != Status::Running || r.meta.agent_cmd.is_some() {
            continue;
        }
        let Some((tid, _)) = st
            .tasks
            .iter()
            .filter(|(_, t)| t.open && t.kind == "agent")
            .find(|(tid, _)| said.find(&order(&r, tid)).is_some_and(|p| p < lead))
        else {
            continue;
        };
        let mark = r
            .task_dir(tid)
            .join(format!("stop-{}.json", slug(who.unwrap_or("x"))));
        let _lk = lock(&r.dir.join("stop-hook.lock"), true)?;
        let old: Value = std::fs::read_to_string(&mark)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if epoch() - old["at"].as_f64().unwrap_or(0.0) < TWICE {
            return Ok(Value::Null);
        }
        let n = old["n"].as_u64().unwrap_or(0) + 1;
        write(&mark, &json!({"n": n, "at": epoch()}).to_string())?;
        if n >= MAX_BLOCKS {
            dropped(&r, tid)?;
            return Ok(Value::Null);
        }
        let brief = r.task_dir(tid).join("brief.md");
        let why = format!(
            "你领的任务还没有交卷，现在结束等于没做。打开 {}，照末尾「交卷」一节运行那条命令；做不下去，也用那里的提问命令交上来",
            brief.display()
        );
        return Ok(i.block(&why));
    }
    Ok(Value::Null)
}

/// 子 Agent 真的起来了，记到它领的任务上。
fn seen(i: &In, said: &str) -> Result<()> {
    if !said.contains("brief.md") {
        return Ok(());
    }
    i.runs().try_for_each(|r| taken(&r, said))
}

fn prompt(d: &Value, i: &In) -> Result<Value> {
    // Codex 给子 Agent 派活时也会触发这个 hook。那句话是主 Agent 写的，不是用户说的
    let words = [&d["prompt"], &d["lastUserInput"]];
    let words = words.iter().find_map(|x| x.as_str()).unwrap_or("");
    if i.sub {
        return seen(i, words).map(|()| Value::Null);
    }
    // Antigravity 每次调用模型前都会触发，只在用户刚说完话的那一次看
    if i.say == Say::Antigravity && d["invocationNum"].as_u64().unwrap_or(0) > 0 {
        return Ok(Value::Null);
    }
    let Some(c) = SAY.captures(words) else {
        return Ok(Value::Null);
    };
    let (Some(act), code) = (verb(&c[1]), c[2].to_lowercase()) else {
        return Ok(Value::Null);
    };
    let mut text = c[3]
        .trim_start_matches(|x: char| x.is_whitespace() || "」]:：,，".contains(x))
        .trim_end();
    for r in i.mine() {
        let st = r.state()?;
        let Some(w) = st.waits.get(&code) else {
            continue;
        };
        let mut route = None;
        let (first, rest) = text.split_once(' ').unwrap_or((text, ""));
        if act == "approve" && sched::labels(r.g(), &w.node).iter().any(|l| l == first) {
            route = Some(first.to_string());
            text = rest;
        }
        let (good, user, msg) = match decide(
            &r,
            &code,
            &Decision {
                action: act,
                text,
                via: "chat",
                route,
                target: None,
            },
        ) {
            Ok(m) => {
                let go = cmd(&["next", &r.path()]);
                (true, m.clone(), format!("{m}。接着运行 {go}"))
            }
            // 另一份 hook 抢先记下了同一句话
            Err(_) if !r.state()?.waits.contains_key(&code) => return Ok(Value::Null),
            Err(e) => (
                false,
                format!("没记上：{e}"),
                format!("没记上：{e}。请把这句话告诉用户"),
            ),
        };
        // Cursor 在这里只有放行和拦下两种，拦下时能给用户看一句话
        if i.say == Say::Cursor {
            return Ok(if good {
                json!({"continue": true})
            } else {
                json!({"continue": false, "user_message": format!("[flowmap] {user}")})
            });
        }
        return Ok(i.context(
            "UserPromptSubmit",
            &format!("[flowmap] {msg}"),
            Some(&format!("[flowmap] {user}")),
        ));
    }
    Ok(Value::Null)
}

/// 这个路径是不是引擎自己维护的记录（产物目录 `work/` 除外）。
fn record(path: &str) -> bool {
    path.split_once(&format!("{DIR}/runs/"))
        .and_then(|(_, r)| r.split_once('/'))
        .is_some_and(|(_, r)| !r.starts_with("work/"))
}

fn pretool(i: &In) -> Result<Value> {
    seen(i, &i.order)?;
    if i.shell() && MOVES.is_match(&i.command) && !i.session.is_empty() {
        // 留个记号：这个会话的 hook 在工作，停下等人时能不能指望它
        write(&home(Some(&i.cwd)).join("hooks").join(slug(&i.session)), "")?;
    }
    let edits = match i.tool.as_str() {
        "Edit" | "Write" | "NotebookEdit" => record(&i.file),
        "apply_patch" => i
            .command
            .lines()
            .any(|l| l.starts_with("*** ") && record(l)),
        _ => false,
    };
    let why = if i.shell() && BANNED.is_match(&i.command) {
        "这是引擎和宿主自己用的命令"
    } else if i.sub && i.shell() && DECIDE.is_match(&i.command) {
        "决定由主会话去问用户。你有要问的，用任务书末尾的提问命令交上来"
    } else if edits {
        "运行记录由引擎维护，不能手改。产物写到任务书里说的工作目录"
    } else {
        return Ok(Value::Null);
    };
    Ok(i.deny(why))
}

/// 进度有变化就给用户看一眼。同一处进度只显示一次。
fn moved(i: &In) -> Result<Value> {
    if i.sub || !i.shell() || !MOVES.is_match(&i.command) || i.session.is_empty() {
        return Ok(Value::Null);
    }
    let mut out = vec![];
    for r in i.runs().filter(|r| r.meta.agent_cmd.is_none()) {
        match r.session() {
            Some(s) if s != i.session => continue,
            // 有的宿主不把会话号放进命令的环境变量，在这里补上
            None => r.bind(&i.session)?,
            _ => {}
        }
        let st = r.state()?;
        let _lk = lock(&r.dir.join("shown.lock"), true)?;
        let f = r.dir.join("shown");
        let now = st.seq.to_string();
        if std::fs::read_to_string(&f).is_ok_and(|x| x == now) {
            continue;
        }
        write(&f, &now)?;
        out.push(progress::map(&r, &st, progress::Style::default()));
    }
    // 别家没有只给用户看的出口
    if out.is_empty() || i.say != Say::Claude {
        return Ok(Value::Null);
    }
    Ok(json!({"systemMessage": format!("\n{}", out.join("\n\n"))}))
}

fn session(i: &In) -> Value {
    // 有的宿主给子 Agent 也触发一次。推进流程不是它的事，不能提醒它
    if i.sub {
        return Value::Null;
    }
    let l: Vec<String> = i
        .bound()
        .iter()
        .map(|r| {
            format!(
                "流程「{}」还在进行，进度在磁盘上，不用回忆。运行：{}",
                graph_name(r.g()),
                cmd(&["next", &r.path()])
            )
        })
        .collect();
    if l.is_empty() {
        Value::Null
    } else {
        i.context("SessionStart", &l.join("\n"), None)
    }
}

/// hook 自己出错时必须放行，不能因为它把用户的会话卡住。
pub fn main(kind: &str) {
    let mut say = Say::Claude;
    let r = std::io::read_to_string(std::io::stdin())
        .map_err(Into::into)
        .and_then(|s| {
            let d: Value = serde_json::from_str(&s)?;
            let i = In::new(&d);
            say = i.say;
            match kind {
                "stop" => stop(&d, &i),
                "substop" => substop(&d, &i),
                "prompt" => prompt(&d, &i),
                "pretool" => pretool(&i),
                "progress" => moved(&i),
                "session" => Ok(session(&i)),
                _ => Ok(Value::Null),
            }
        });
    match r {
        // Antigravity 要求每次都回一个 JSON
        Ok(Value::Null) if say == Say::Antigravity => println!("{{}}"),
        Ok(Value::Null) => {}
        Ok(v) => println!("{v}"),
        Err(e) => eprintln!("flowmap hook {kind}: {e}"),
    }
}

/// Claude Code 状态栏：手里有流程时显示一行进度，没有就什么都不显示。
pub fn statusline() -> Result<String> {
    let d: Value = serde_json::from_str(&std::io::read_to_string(std::io::stdin())?)?;
    let l: Vec<String> = In::new(&d)
        .bound()
        .iter()
        .filter_map(|r| {
            let style = progress::Style {
                color: true,
                full: false,
            };
            Some(progress::strip(r, &r.state().ok()?, style))
        })
        .collect();
    Ok(l.join("\n"))
}
