use clap::{Args, Parser, Subcommand, ValueEnum};
use flowmap::engine::{self, Decision, Start, Submit};
use flowmap::error::{Error, Result, refuse};
use flowmap::install::{self, Agent, Scope};
use flowmap::store::{Issue, Run, Status, all_runs, dump, find, latest};
use flowmap::{driver, hooks, host, library, progress, render, spec, turn};
use serde_json::{Map, Value, json};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// 给 Agent 一张流程图：引擎决定走到哪，Agent 一次只做一步，每一步都有验收标准。
#[derive(Parser)]
#[command(
    name = "flowmap",
    version,
    after_help = "Agent：运行 flowmap guide，几十行说清原理、流程和每种输出该怎么办。"
)]
struct Cli {
    /// 不写时打印给 Agent 看的说明
    #[command(subcommand)]
    c: Option<Cmd>,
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
    /// 工作目录。在现有项目里做事就写它的路径，比如 -w . ；不写时在运行目录里新建一个空的
    #[arg(short, long)]
    workspace: Option<String>,
    #[arg(long)]
    name: Option<String>,
    /// 无人值守：用这条命令做 agent 节点，任务书从标准输入给它
    #[arg(long)]
    agent_cmd: Option<String>,
    #[arg(long, default_value_t = host::patience())]
    wait: f64,
    #[arg(long)]
    no_wait: bool,
    /// 就算同样的运行还没结束，也另开一次
    #[arg(long)]
    new: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Html,
    Mermaid,
    /// 终端里直接看的文字图
    Text,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Topic {
    /// 流程怎么写：字段、脚本怎么交结论、完整例子
    Write,
}

#[derive(Subcommand)]
enum Cmd {
    /// 有哪些流程可以用，各要什么输入
    List,
    /// 从模板新建一个流程（写进 flows/）
    New { name: String },
    /// 检查流程图，一次列出全部问题
    Check {
        /// 文件、目录或流程名，可以写多个；不写就检查全部
        maps: Vec<PathBuf>,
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
    #[command(alias = "continue")]
    Next {
        run: Option<String>,
        #[arg(long, default_value_t = host::patience())]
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
        /// 做完了，但有几项拿不准，先放着，其余的往下走：[{"item": "哪一项", "question": "要用户定什么"}]
        #[arg(long)]
        aside: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    /// 记下用户的决定：Agent 问过用户以后运行，也可以由用户在终端里运行
    Decide {
        run: String,
        code: Option<String>,
        action: Option<String>,
        /// 用户的原话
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
        /// 每一步都列出来，连同结论和验收
        #[arg(long)]
        full: bool,
        #[arg(long)]
        json: bool,
    },
    /// 在终端里一直看着进度，走完自动退出
    Watch { run: Option<String> },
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
    /// JSON 和 YAML 互转，按输出文件的后缀决定写成哪种
    Convert { map: PathBuf, output: PathBuf },
    /// 本机网页，实时看一次运行
    View {
        run: String,
        #[arg(long, default_value_t = 8790)]
        port: u16,
    },
    /// 给 Agent 的完整说明：原理、循环、每种输出该怎么办。`guide write` 是流程怎么写
    Guide { topic: Option<Topic> },
    /// 把技能说明和 hook 装进 Agent（可以重复运行）
    Install {
        /// 装给谁，可以写多个；不写时装给这台机器上有的
        #[arg(value_enum)]
        agents: Vec<Agent>,
        /// 装到全局，所有项目都生效；不写时只装进当前工作区
        #[arg(short, long)]
        global: bool,
        /// 只装技能说明
        #[arg(long)]
        no_hooks: bool,
        /// 在 Claude Code 状态栏显示进度（已经有状态栏时不会替换）
        #[arg(long)]
        statusline: bool,
        /// 另一处已经装了 hook 也照装
        #[arg(long)]
        force: bool,
    },
    /// 去掉装进去的技能说明和 hook
    Uninstall {
        #[arg(value_enum)]
        agents: Vec<Agent>,
        #[arg(short, long)]
        global: bool,
    },
    /// 检查技能说明和 hook 装成什么样了
    Doctor,
    #[command(hide = true)]
    Statusline,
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
        d.insert(
            k.into(),
            serde_json::from_str(v).unwrap_or_else(|_| json!(v)),
        );
    }
    Ok(d)
}

/// `note`：只有 `start` 要多交代的几句。放在状态后面，第一行永远是状态。
fn show(run: &Run, wait: f64, as_json: bool, note: &str) -> Result<u8> {
    let mut t = turn::next(run, wait)?;
    if !note.is_empty() {
        t.body = format!("{note}\n\n{}", t.body);
    }
    if as_json {
        let mut o = render::slim(run)?;
        o.insert("status".into(), json!(t.status));
        o.insert("progress".into(), json!(t.strip));
        o.insert("tasks".into(), json!(t.tasks));
        o.insert("next".into(), json!({"say": t.then.0, "run": t.then.1}));
        o.insert("text".into(), json!(t.text()));
        println!("{}", dump(&o));
    } else {
        println!("{}", t.text());
    }
    Ok(u8::from(t.status == "failed"))
}

const GUIDE: &str = include_str!("text/guide.md");
const WRITE: &str = include_str!("text/write.md");

fn scope(global: bool) -> Result<Scope> {
    if global {
        Ok(Scope::Global)
    } else {
        Scope::project()
    }
}

fn style() -> progress::Style {
    progress::Style {
        color: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none(),
        full: false,
    }
}

/// 原地重画。不是终端时（比如被 Agent 调用）只打印一次，不会一直占着。
fn watch(run: &Run) -> Result<()> {
    let tty = std::io::stdout().is_terminal();
    let mut tall = 0;
    loop {
        let st = run.state()?;
        let text = progress::map(run, &st, style());
        if tall > 0 {
            print!("\x1b[{tall}A\x1b[J");
        }
        println!("{text}");
        std::io::stdout().flush()?;
        if !tty || st.status != Status::Running {
            return Ok(());
        }
        tall = text.lines().count();
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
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

fn check(maps: &[PathBuf], strict: bool) -> Result<u8> {
    let (mut bad, mut warn) = (0, 0);
    for map in maps {
        let g = match spec::load(map) {
            Ok(g) => g,
            Err(e) if maps.len() == 1 => return Err(e),
            Err(e) => {
                println!("✗ {}\n{e}", map.display());
                bad += 1;
                continue;
            }
        };
        let n = g.nodes.values().map(|n| n.accept.len()).sum::<usize>();
        println!(
            "✓ {}：{} 个节点、{} 条边、{n} 条验收标准",
            engine::graph_name(&g),
            g.real().count(),
            g.edges.len()
        );
        for (k, v) in &g.unbound() {
            println!("! {k} 依赖 {v}，运行前要接上");
        }
        for x in spec::notes(&g) {
            println!("! {x}");
        }
        let w = spec::lint(&g);
        for x in &w {
            println!("? {x}");
        }
        warn += usize::from(!w.is_empty());
    }
    if maps.len() > 1 {
        println!("\n共 {} 个：{bad} 个用不了，{warn} 个有提醒", maps.len());
    }
    Ok(if bad > 0 {
        2
    } else {
        u8::from(strict && warn > 0)
    })
}

fn go(c: Cmd) -> Result<u8> {
    match c {
        Cmd::List => {
            println!("{}", library::list());
            Ok(0)
        }
        Cmd::New { name } => {
            let f = library::create(&name)?;
            println!(
                "{}\n改好以后运行：{}",
                f.display(),
                engine::cmd(&["check", &f.display().to_string()])
            );
            Ok(0)
        }
        Cmd::Check { maps, strict } => check(&library::expand(&maps)?, strict),
        Cmd::Schema { map } => {
            println!(
                "{}",
                dump(
                    &spec::load(&library::resolve(&map)?)?
                        .top
                        .inputs
                        .unwrap_or(json!({"type": "object"}))
                )
            );
            Ok(0)
        }
        Cmd::Start(a) => {
            let s = Start {
                inputs: inputs(&a)?,
                workspace: a.workspace.as_deref(),
                name: a.name.as_deref(),
                agent_cmd: a.agent_cmd.clone(),
                anew: a.new,
            };
            let (run, again) = engine::start(&library::resolve(&a.map)?, s)?;
            if a.no_wait {
                println!("{}", run.path());
                return Ok(0);
            }
            let mut note = format!("工作目录：{}", run.work().display());
            if a.workspace.is_none() {
                note += "（没有写 -w，所以新建了一个空的。想在现有项目里做：stop 这次，再用 -w 指定目录重新开始）";
            }
            if again {
                note += "\n同一条流程、同样的输入已经在跑，接着那一次（要另开一次加 --new）。";
            }
            show(&run, a.wait, a.json, &note)
        }
        Cmd::Next { run, wait, json } => {
            show(&run.map_or_else(latest, |r| find(&r))?, wait, json, "")
        }
        Cmd::Submit {
            run,
            task,
            summary,
            outcome,
            route,
            accept,
            issues,
            aside,
            target,
        } => {
            let piped = [&accept, &issues, &aside];
            if piped.iter().filter(|x| x.as_deref() == Some("-")).count() > 1 {
                return refuse("REJECTED：--accept、--issues、--aside 只能有一个从标准输入读");
            }
            let aside = match aside.as_deref().map(slurp).transpose()? {
                None => vec![],
                Some(v) => serde_json::from_value(v).map_err(|e| {
                    Error::Refused(format!(
                        "REJECTED：--aside 要是 [{{\"item\": …, \"question\": …}}]：{e}"
                    ))
                })?,
            };
            let issues: Vec<Issue> = match issues.as_deref().map(slurp).transpose()? {
                None => vec![],
                Some(v) => serde_json::from_value(v).map_err(|e| {
                    Error::Refused(format!(
                        "REJECTED：--issues 要是 [{{\"title\": …, \"detail\": …}}]：{e}"
                    ))
                })?,
            };
            let accept = accept.as_deref().map(slurp).transpose()?;
            say(engine::submit(
                &find(&run)?,
                &task,
                Submit {
                    outcome,
                    summary,
                    routes: route,
                    accept,
                    issues,
                    target,
                    aside,
                },
            ))
        }
        Cmd::Decide {
            run,
            code,
            action,
            text,
            route,
            target,
        } => {
            let run = find(&run)?;
            // 做活的那一个不能替用户拍板，只有带流程的主会话能问
            if std::env::var_os("FLOWMAP_TASK").is_some() || host::worker() == Some(true) {
                return refuse("决定由主会话去问用户。你有要问的，用任务书末尾的提问命令交上来");
            }
            let tty = std::io::stdin().is_terminal();
            let said = text.as_deref().is_some_and(|t| !t.trim().is_empty());
            if !tty && (code.is_none() || action.is_none() || !said) {
                return refuse(
                    "先问用户，再把回答记下来：flowmap decide <运行> <代码> <决定> --text '<用户的原话>'",
                );
            }
            if tty && (code.is_none() || action.is_none()) {
                println!("{}", turn::asks(&run, &run.state()?));
            }
            let code = code.map_or_else(|| ask("代码："), Ok)?;
            let word = action.map_or_else(|| ask("决定（批准/打回/继续/答复/重试/终止）："), Ok)?;
            let Some(action) = hooks::verb(&word) else {
                return refuse(format!("不认识的决定 {word}"));
            };
            let text = text.map_or_else(|| ask("说明（可空）："), Ok)?;
            let done = engine::decide(
                &run,
                &code,
                &Decision {
                    action,
                    text: &text,
                    via: if tty { "terminal" } else { "agent" },
                    route,
                    target,
                },
            )?;
            driver::spawn(&run)?;
            if tty {
                println!("{done}。回到 Agent 的会话里说一声「继续」");
            } else {
                println!("{done}\n\n然后：\n{}", engine::cmd(&["next", &run.path()]));
            }
            Ok(0)
        }
        Cmd::Status { run: None, .. } => {
            for d in all_runs(None) {
                let r = Run::open(&d)?;
                println!(
                    "{:8} {}  {}",
                    r.state()?.status.word(),
                    r.id(),
                    engine::graph_name(r.g())
                );
            }
            Ok(0)
        }
        Cmd::Status {
            run: Some(r),
            full,
            json,
        } => {
            let run = find(&r)?;
            println!(
                "{}",
                if json {
                    dump(&run.state()?)
                } else if full {
                    render::terminal(&run)?
                } else {
                    progress::map(&run, &run.state()?, style())
                }
            );
            Ok(0)
        }
        Cmd::Watch { run } => watch(&run.map_or_else(latest, |r| find(&r))?).map(|()| 0),
        Cmd::Convert { map, output } => {
            let v = spec::parse(&map)?;
            if output.exists() {
                return refuse(format!("{} 已经存在，换个名字", output.display()));
            }
            std::fs::write(&output, spec::write_as(&v, spec::is_yaml(&output))?)?;
            println!("{}", output.display());
            Ok(0)
        }
        Cmd::Report { run } => {
            print!("{}", render::report(&find(&run)?)?);
            Ok(0)
        }
        Cmd::Retry { run, node } => say(engine::retry(&find(&run)?, &node)),
        Cmd::Stop { run } => say(engine::stop(&find(&run)?)),
        Cmd::Resume { run } => say(engine::resume(&find(&run)?)),
        Cmd::Render {
            target,
            output,
            format,
        } => {
            let src = Path::new(&target);
            // 名字既可能是流程，也可能是一次运行；是运行就画运行
            let named = find(&target).is_err().then(|| library::resolve(src));
            let src = named.transpose()?.unwrap_or(src.into());
            let run = if src.is_file() {
                None
            } else {
                Some(find(&target)?)
            };
            let g = if run.is_none() {
                spec::load(&src)?
            } else {
                spec::Graph::default()
            };
            let (id, ext, text) = match (format, &run) {
                (Format::Mermaid, r) => {
                    let g = r.as_ref().map_or(&g, |r| r.g());
                    (g.top.id.clone(), "mmd", render::mermaid(g))
                }
                (Format::Text, r) => {
                    let t = match r {
                        Some(r) => progress::map(
                            r,
                            &r.state()?,
                            progress::Style {
                                full: true,
                                color: false,
                            },
                        ),
                        None => progress::plan(&g),
                    };
                    (g.top.id.clone(), "txt", t)
                }
                (Format::Html, Some(r)) => {
                    (r.id(), "html", render::html(&render::from_run(r)?, false))
                }
                (Format::Html, None) => (
                    g.top.id.clone(),
                    "html",
                    render::html(&render::from_map(&g), false),
                ),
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
        Cmd::Guide { topic } => {
            print!("{}", topic.map_or(GUIDE, |Topic::Write| WRITE));
            Ok(0)
        }
        Cmd::Install {
            agents,
            global,
            no_hooks,
            statusline,
            force,
        } => {
            let o = install::Options {
                hooks: !no_hooks,
                statusline,
                force,
            };
            let agents = if agents.is_empty() {
                install::present()
            } else {
                agents
            };
            say(install::install(&agents, &scope(global)?, &o))
        }
        Cmd::Uninstall { agents, global } => {
            let agents = if agents.is_empty() {
                install::ALL.to_vec()
            } else {
                agents
            };
            say(install::uninstall(&agents, &scope(global)?))
        }
        Cmd::Doctor => {
            let (text, bad) = install::doctor()?;
            println!("{text}");
            Ok(u8::from(bad))
        }
        Cmd::Statusline => {
            // 状态栏里不能冒出报错
            if let Ok(s) = hooks::statusline() {
                println!("{s}");
            }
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
    let list = |v: &Value| {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(String::from))
            .collect::<Vec<_>>()
    };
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
                match s::route(&g, k, &list(&q["routes"]), &|n| {
                    docs.get(n).map(std::string::ToString::to_string)
                }) {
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
        out["nodes"] = st
            .nodes
            .iter()
            .map(|(k, n)| (k.clone(), json!(n.status)))
            .collect();
        out["edges"] = json!(st.edges);
        out["verdict"] = json!(s::verdict(&g, &st));
        println!("{out}");
    }
    Ok(())
}

fn main() -> ExitCode {
    match go(Cli::parse().c.unwrap_or(Cmd::Guide { topic: None })) {
        Ok(n) => ExitCode::from(n),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
