use clap::{Args, Parser, Subcommand, ValueEnum};
use flowmap::engine::{self, Decision, Start, Submit};
use flowmap::error::{refuse, Error, Result};
use flowmap::store::{all_runs, dump, find, latest, Issue, Run};
use flowmap::{brief, driver, hooks, render, spec};
use serde_json::{json, Map, Value};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// 给 Agent 一张流程图：引擎决定走到哪，Agent 一次只做一步，每一步都有验收标准。
#[derive(Parser)]
#[command(name = "flowmap", version)]
struct Cli {
    #[command(subcommand)]
    c: Cmd,
}

#[derive(Args)]
struct StartArgs {
    map: PathBuf,
    /// 一个输入，值能当 JSON 读就按 JSON
    #[arg(short, long, value_name = "K=V")]
    input: Vec<String>,
    /// JSON 输入文件，- 表示标准输入
    #[arg(long, value_name = "FILE|-")]
    inputs: Option<String>,
    /// 工作目录（缺省在运行目录里新建）
    #[arg(short, long)]
    workspace: Option<String>,
    #[arg(long)]
    name: Option<String>,
    /// 无人值守：用这条命令做 agent 节点，任务书从标准输入给它
    #[arg(long)]
    agent_cmd: Option<String>,
    #[arg(long, default_value_t = 540.0)]
    wait: f64,
    #[arg(long)]
    no_wait: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Html,
    Mermaid,
}

#[derive(Subcommand)]
enum Cmd {
    /// 检查流程图，一次列出全部问题
    Check {
        map: PathBuf,
        /// 有提醒也算不通过
        #[arg(long)]
        strict: bool,
    },
    /// 打印流程的输入 schema
    Schema { map: PathBuf },
    /// 开始一次运行，跑到需要 Agent、需要人或结束为止
    #[command(visible_alias = "run")]
    Start(StartArgs),
    /// 现在该做什么（可反复运行，不会推进流程）
    Next {
        run: Option<String>,
        #[arg(long, default_value_t = 540.0)]
        wait: f64,
        #[arg(long)]
        json: bool,
    },
    /// 交卷
    Submit {
        run: String,
        task: String,
        #[arg(long, default_value = "")]
        summary: String,
        /// pass / rework / human
        #[arg(long, default_value = "pass")]
        outcome: String,
        #[arg(long)]
        route: Vec<String>,
        /// 逐条验收结论：{"标准 id": {"ok": true, "evidence": "…"}}；文件、- 或 JSON 本身
        #[arg(long)]
        accept: Option<String>,
        /// 标准以外的问题：[{"title": "…", "detail": "…"}]；文件、- 或 JSON 本身
        #[arg(long)]
        issues: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    /// 人工决定（只能在终端里由人运行）
    Decide {
        run: String,
        code: Option<String>,
        action: Option<String>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        route: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    /// 看进度；不带参数列出全部运行
    Status {
        run: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// 验收单：每条标准谁验的、凭什么
    Report { run: String },
    /// 从某个节点重跑它和下游
    Retry { run: String, node: String },
    /// 停止
    Stop { run: String },
    /// 恢复
    Resume { run: String },
    /// 把流程图或一次运行画成网页 / mermaid
    Render {
        /// 流程 JSON，或运行名
        target: String,
        #[arg(short, long)]
        output: Option<String>,
        #[arg(short, long, value_enum, default_value = "html")]
        format: Format,
    },
    /// 本机网页，实时看一次运行
    View {
        run: String,
        #[arg(long, default_value_t = 8790)]
        port: u16,
    },
    /// 打印 Claude Code hook 配置
    Hooks,
    #[command(hide = true)]
    Hook { kind: String },
    #[command(name = "_drive", hide = true)]
    Drive { run: String },
    #[command(name = "_sched", hide = true)]
    Sched { map: PathBuf },
}

fn slurp(s: &str) -> Result<Value> {
    let t = match s {
        "-" => std::io::read_to_string(std::io::stdin())?,
        s if s.trim_start().starts_with(['{', '[']) => s.into(),
        f => std::fs::read_to_string(f)?,
    };
    serde_json::from_str(&t).map_err(|e| Error::Refused(format!("REJECTED：读不出 JSON：{e}")))
}

fn inputs(a: &StartArgs) -> Result<Map<String, Value>> {
    let mut d = match a.inputs.as_deref().map(slurp).transpose()? {
        Some(Value::Object(o)) => o,
        None => Map::new(),
        _ => return refuse("--inputs 要是一个 JSON 对象"),
    };
    for kv in &a.input {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        d.insert(k.into(), serde_json::from_str(v).unwrap_or_else(|_| json!(v)));
    }
    Ok(d)
}

fn show(run: &Run, wait: f64, as_json: bool) -> Result<u8> {
    let (status, text) = brief::next(run, wait)?;
    if as_json {
        let mut o = render::slim(run)?;
        o.insert("status".into(), json!(status));
        o.insert("text".into(), json!(text));
        println!("{}", dump(&o));
    } else {
        println!("{text}");
    }
    Ok((status == "failed") as u8)
}

fn ask(q: &str) -> Result<String> {
    print!("{q}");
    std::io::stdout().flush()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s)?;
    Ok(s.trim().into())
}

fn say(r: Result<String>) -> Result<u8> {
    println!("{}", r?);
    Ok(0)
}

fn go(c: Cmd) -> Result<u8> {
    match c {
        Cmd::Check { map, strict } => {
            let g = spec::load(&map)?;
            let n = g.nodes.values().map(|n| n.accept.len()).sum::<usize>();
            println!("✓ {}：{} 个节点、{} 条边、{n} 条验收标准", engine::graph_name(&g), g.real().count(), g.edges.len());
            g.unbound().iter().for_each(|(k, v)| println!("! {k} 依赖 {v}，运行前要接上"));
            let w = spec::lint(&g);
            w.iter().for_each(|x| println!("? {x}"));
            Ok((strict && !w.is_empty()) as u8)
        }
        Cmd::Schema { map } => {
            println!("{}", dump(&spec::load(&map)?.top.inputs.unwrap_or(json!({"type": "object"}))));
            Ok(0)
        }
        Cmd::Start(a) => {
            let s = Start {
                inputs: inputs(&a)?,
                workspace: a.workspace.as_deref(),
                name: a.name.as_deref(),
                agent_cmd: a.agent_cmd.clone(),
            };
            let run = engine::start(&a.map, s)?;
            if a.no_wait {
                println!("{}", run.path());
                return Ok(0);
            }
            show(&run, a.wait, a.json)
        }
        Cmd::Next { run, wait, json } => show(&run.map_or_else(latest, |r| find(&r))?, wait, json),
        Cmd::Submit { run, task, summary, outcome, route, accept, issues, target } => {
            if accept.as_deref() == Some("-") && issues.as_deref() == Some("-") {
                return refuse("REJECTED：--accept 和 --issues 只能有一个从标准输入读");
            }
            let issues: Vec<Issue> = match issues.as_deref().map(slurp).transpose()? {
                None => vec![],
                Some(v) => serde_json::from_value(v)
                    .map_err(|e| Error::Refused(format!("REJECTED：--issues 要是 [{{\"title\": …, \"detail\": …}}]：{e}")))?,
            };
            let accept = accept.as_deref().map(slurp).transpose()?;
            say(engine::submit(&find(&run)?, &task, Submit { outcome, summary, routes: route, accept, issues, target }))
        }
        Cmd::Decide { run, code, action, text, route, target } => {
            if !std::io::stdin().is_terminal() {
                return refuse("这个决定只能由用户做：请用户在终端里运行，或在聊天里回复「批准 <代码>」");
            }
            let run = find(&run)?;
            println!("{}", brief::asks(&run, &run.state()?));
            let code = code.map_or_else(|| ask("代码："), Ok)?;
            let word = action.map_or_else(|| ask("决定（批准/打回/继续/答复/重试/终止）："), Ok)?;
            let Some(action) = hooks::verb(&word) else { return refuse(format!("不认识的决定 {word}")) };
            let text = text.map_or_else(|| ask("说明（可空）："), Ok)?;
            say(engine::decide(&run, &code, Decision { action, text: &text, via: "terminal", route, target }))
        }
        Cmd::Status { run: None, .. } => {
            for d in all_runs(None) {
                let r = Run::open(&d)?;
                println!("{:8} {}  {}", r.state()?.status.word(), r.id(), engine::graph_name(r.g()));
            }
            Ok(0)
        }
        Cmd::Status { run: Some(r), json } => {
            let run = find(&r)?;
            println!("{}", if json { dump(&run.state()?) } else { render::terminal(&run)? });
            Ok(0)
        }
        Cmd::Report { run } => {
            print!("{}", render::report(&find(&run)?)?);
            Ok(0)
        }
        Cmd::Retry { run, node } => say(engine::retry(&find(&run)?, &node)),
        Cmd::Stop { run } => say(engine::stop(&find(&run)?)),
        Cmd::Resume { run } => say(engine::resume(&find(&run)?)),
        Cmd::Render { target, output, format } => {
            let src = Path::new(&target);
            let run = if src.is_file() { None } else { Some(find(&target)?) };
            let g = if run.is_none() { spec::load(src)? } else { Default::default() };
            let (id, ext, text) = match (format, &run) {
                (Format::Mermaid, r) => {
                    let g = r.as_ref().map_or(&g, |r| r.g());
                    (g.top.id.clone(), "mmd", render::mermaid(g))
                }
                (Format::Html, Some(r)) => (r.id(), "html", render::html(&render::from_run(r)?, false)),
                (Format::Html, None) => (g.top.id.clone(), "html", render::html(&render::from_map(&g), false)),
            };
            if output.as_deref() == Some("-") {
                println!("{text}");
                return Ok(0);
            }
            let out = output.map_or_else(|| PathBuf::from(format!("{id}.{ext}")), PathBuf::from);
            std::fs::write(&out, text)?;
            println!("{}", out.canonicalize()?.display());
            Ok(0)
        }
        Cmd::View { run, port } => render::serve(&find(&run)?, port).map(|()| 0),
        Cmd::Hooks => {
            println!("{}", dump(&hooks::settings()));
            Ok(0)
        }
        Cmd::Hook { kind } => {
            hooks::main(&kind);
            Ok(0)
        }
        Cmd::Drive { run } => driver::drive(&find(&run)?).map(|()| 0),
        Cmd::Sched { map } => sched_pipe(&map).map(|()| 0),
    }
}

/// 逐行收指令、逐行回答，给差分测试用：拿同一串随机结果喂给别的调度器，逐步比对。
fn sched_pipe(map: &Path) -> Result<()> {
    use flowmap::sched as s;
    let g = spec::load(map)?;
    let mut st = s::init(&g);
    let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>();
    println!(
        "{}",
        json!({"nodes": g.nodes.iter().map(|(k, n)| (k.clone(), json!(n.reject_to))).collect::<Map<_, _>>(), "edges": g.edges})
    );
    for line in std::io::stdin().lines() {
        let q: Value = serde_json::from_str(&line?)?;
        let k = q["k"].as_str().unwrap_or("");
        let mut out = json!({});
        match q["op"].as_str() {
            Some("init") => {
                st = s::init(&g);
                s::skip_dead(&g, &mut st);
            }
            Some("ok") => {
                let docs = q["docs"].clone();
                match s::route(&g, k, &list(&q["routes"]), &|n| docs.get(n).map(|d| d.to_string())) {
                    Ok(d) => s::succeed(&g, &mut st, k, d),
                    Err(e) => out["error"] = json!(e.to_string()),
                }
            }
            Some("rework") => {
                let t = q["t"].as_str().unwrap_or("");
                if s::exhausted(&g, &st, t) {
                    out["limit"] = json!(true);
                } else {
                    let keys = s::plan_rework(&g, k, t)?;
                    s::reset(&g, &mut st, &keys);
                    st.nodes[t].reworks += 1;
                    let mut keys: Vec<_> = keys.into_iter().collect();
                    keys.sort();
                    out["reset"] = json!(keys);
                }
            }
            _ => return refuse("不认识的指令"),
        }
        out["ready"] = json!(s::ready(&g, &st));
        out["nodes"] = st.nodes.iter().map(|(k, n)| (k.clone(), json!(n.status))).collect();
        out["edges"] = json!(st.edges);
        out["verdict"] = json!(s::verdict(&g, &st));
        println!("{out}");
    }
    Ok(())
}

fn main() -> ExitCode {
    match go(Cli::parse().c) {
        Ok(n) => ExitCode::from(n),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
