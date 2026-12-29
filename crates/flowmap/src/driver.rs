//! 后台推进进程。只在有确定性工作可做时活着；同一次运行同时只有一个。

use crate::brief::write_brief;
use crate::engine::{
    Done, apply, begin, bin, ctx_of, fail_node, flush, hold, input_var, interrupt, item_value,
    result, run_checks, secret, top_up,
};
use crate::error::{Error, Result, refuse};
use crate::sched;
use crate::spec::{By, Node};
use crate::store::{Issue, Run, Status, Task, Wait, dump, lock, task_slug, write};
use crate::tpl::{deep, render, text};
use crate::work::{self, detach, exec, kill, pid_mark, tail};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

const PARALLEL: usize = 8;

pub fn spawn(run: &Run) -> Result<()> {
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(run.dir.join("driver.log"))?;
    // 不用 FLOWMAP_BIN：那是打印给 Agent 看的写法，这里不一定找得到
    let mut c = Command::new(std::env::current_exe()?);
    c.arg("_drive")
        .arg(&run.dir)
        .current_dir(&run.dir)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    detach(&mut c).spawn()?;
    Ok(())
}

pub fn alive(run: &Run) -> Result<bool> {
    Ok(lock(&run.dir.join("driver.lock"), false)?.is_none())
}

pub struct Driver<'a> {
    run: &'a Run,
    procs: Mutex<HashMap<String, i32>>,
}

/// 引擎自己崩了要让人看见；否则 next 只会一直说"还在跑"。
pub fn drive(run: &Run) -> Result<()> {
    let d = Driver {
        run,
        procs: Mutex::default(),
    };
    let r =
        catch_unwind(AssertUnwindSafe(|| d.run_loop())).unwrap_or_else(|p| refuse(panic_text(&*p)));
    if let Err(e) = &r {
        d.procs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .for_each(|p| kill(*p));
        run.tx(|st| {
            (st.status, st.engine_error) = (Status::Failed, Some(e.to_string()));
            st.event("engine.error", json!({"error": e.to_string()}));
            Ok(())
        })?;
    }
    r
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    let s = p.downcast_ref::<String>().cloned().or(p
        .downcast_ref::<&str>()
        .map(std::string::ToString::to_string));
    format!("内部错误：{}", s.unwrap_or_default())
}

impl Driver<'_> {
    fn run_loop(&self) -> Result<()> {
        let mut lk = None;
        for _ in 0..30 {
            lk = lock(&self.run.dir.join("driver.lock"), false)?;
            if lk.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if lk.is_none() {
            return Ok(());
        }
        self.recover()?;
        std::thread::scope(|s| {
            let (tx, rx) = channel::<Result<()>>();
            let (mut live, mut queue) = (0, VecDeque::new());
            loop {
                queue.extend(self.advance()?);
                while live < PARALLEL {
                    let Some(tid) = queue.pop_front() else { break };
                    let tx = tx.clone();
                    live += 1;
                    s.spawn(move || {
                        let r = catch_unwind(AssertUnwindSafe(|| self.work(&tid)))
                            .unwrap_or_else(|p| refuse(panic_text(&*p)));
                        let _ = tx.send(r);
                    });
                }
                if live == 0 {
                    return Ok(());
                }
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(r) => {
                        live -= 1;
                        r?;
                    }
                    Err(RecvTimeoutError::Timeout) => self.reap()?,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                }
            }
        })
    }

    /// 上一个推进进程被杀时留下的半截任务：先停掉残留进程，再按能不能重复执行决定重跑还是问人。
    fn recover(&self) -> Result<()> {
        let own = self.run.meta.agent_cmd.is_some();
        self.run.tx(|st| {
            let left: Vec<String> = st
                .tasks
                .iter()
                .filter(|(_, t)| t.open && (t.kind != "agent" || own))
                .map(|(k, _)| k.clone())
                .collect();
            for tid in left {
                let (key, item, ran) = (
                    st.tasks[&tid].node.clone(),
                    st.tasks[&tid].item.clone(),
                    st.tasks[&tid].pid.is_some(),
                );
                interrupt(self.run, st, &tid);
                st.event("task.interrupted", json!({"task": tid}));
                let node = &self.run.g().nodes[&key];
                if (ran || node.kind == "http") && once(node) {
                    let why = format!(
                        "{} 执行到一半被中断，不确定有没有生效；它不能重复执行，请人确认",
                        node.name
                    );
                    hold(
                        self.run,
                        st,
                        &key,
                        item.as_deref(),
                        "attention",
                        why,
                        Wait::default(),
                    );
                }
            }
            Ok(())
        })
    }

    /// 能推进的都推进，返回要由引擎自己执行的任务。
    fn advance(&self) -> Result<Vec<String>> {
        let run = self.run;
        run.tx(|st| {
            if st.status == Status::Stopped || st.engine_error.is_some() {
                return Ok(vec![]);
            }
            let mut jobs = vec![];
            loop {
                sched::skip_dead(run.g(), st);
                if sched::due(run.g(), st) {
                    flush(run, st)?;
                    continue;
                }
                let todo = sched::ready(run.g(), st);
                if todo.is_empty() {
                    break;
                }
                for k in &todo {
                    match begin(run, st, k) {
                        Ok(v) => jobs.extend(v),
                        Err(e) => fail_node(st, k, &e),
                    }
                }
            }
            jobs.extend(top_up(run, st));
            let mut local = vec![];
            for tid in jobs {
                if st.tasks[&tid].kind != "agent" {
                    local.push(tid);
                    continue;
                }
                let text = match write_brief(run, st, &tid) {
                    Ok(t) => t,
                    Err(e) => {
                        apply(run, st, &tid, Done::fatal(e.to_string()), &Value::Null)?;
                        continue;
                    }
                };
                let (d, n) = (run.task_dir(&tid), &run.g().nodes[&st.tasks[&tid].node]);
                if n.read_only || n.writes.is_some() {
                    write(&d.join("before.json"), &dump(&work::snapshot(run.work())))?;
                }
                write(&d.join("brief.md"), &text)?;
                if run.meta.agent_cmd.is_some() {
                    local.push(tid);
                }
            }
            match sched::verdict(run.g(), st) {
                v @ (Status::Ok | Status::Failed) if st.status == Status::Running => {
                    st.status = v;
                    st.event("run.finished", json!({"status": v}));
                    write(&run.dir.join("result.json"), &dump(&result(run, st)))?;
                }
                Status::Running | Status::Waiting => st.status = Status::Running,
                _ => {}
            }
            Ok(local)
        })
    }

    /// 打回或停止时，把已经作废的任务的进程停掉。
    fn reap(&self) -> Result<()> {
        let st = self.run.state()?;
        let dead: Vec<i32> = {
            let p = self
                .procs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            p.iter()
                .filter(|(t, _)| st.tasks.get(*t).is_some_and(|t| t.void))
                .map(|(_, p)| *p)
                .collect()
        };
        dead.into_iter().for_each(kill);
        Ok(())
    }

    fn work(&self, tid: &str) -> Result<()> {
        let run = self.run;
        let t = run.state()?.tasks[tid].clone();
        let node = &run.g().nodes[&t.node];
        let mut ctx = Value::Null;
        let r = (|| {
            ctx = ctx_of(run, node, item_value(run, &t.node, t.item.as_deref())?)?;
            let mut r = match t.kind.as_str() {
                "script" => self.script(tid, &t, node, &ctx)?,
                "http" => self.http(node, &ctx)?,
                "check" => return self.check(tid, &t, node, &ctx).map(Some),
                _ => return self.agent(tid, node),
            };
            if r.outcome == "pass" {
                let bad = work::check_outputs(run, node, &ctx, None)?;
                if !bad.is_empty() {
                    return Ok(Some(Done::new("fail", bad.join("；"))));
                }
                let (proofs, failed) = run_checks(run, tid, node, &ctx, HashMap::new())?;
                r.proofs = proofs;
                if !failed.is_empty() {
                    r.outcome = "fail".into();
                    r.summary = failed
                        .iter()
                        .map(|i| format!("{} {}", i.title, i.detail))
                        .collect::<Vec<_>>()
                        .join("；");
                    r.issues = failed;
                }
            }
            Ok(Some(r))
        })()
        .unwrap_or_else(|e: Error| Some(Done::fatal(e.to_string())));
        match r {
            None => Ok(()),
            Some(r) => run.tx(|st| apply(run, st, tid, r, &ctx)),
        }
    }

    fn env(
        &self,
        node: &Node,
        tid: &str,
        t: &Task,
        ctx: &Value,
    ) -> Result<HashMap<String, String>> {
        let run = self.run;
        let base = run.dir.join("results").join(task_slug(tid));
        let file = |ext: &str| {
            base.with_file_name(format!(
                "{}.{ext}",
                base.file_name().unwrap_or_default().to_string_lossy()
            ))
        };
        let (res, inp, idx) = (file("json"), file("inputs.json"), file("artifacts.json"));
        write(&inp, &dump(&ctx["inputs"]))?;
        let st = run.state()?;
        let arts: serde_json::Map<String, Value> = st
            .artifacts
            .iter()
            .filter_map(|(n, a)| Some((n.clone(), json!(run.dir.join(a.kept.as_ref()?)))))
            .collect();
        write(&idx, &dump(&arts))?;
        let mut e = HashMap::new();
        for (k, v) in &node.env {
            e.insert(k.clone(), render(&text(v), ctx)?);
        }
        let s = |p: &std::path::Path| p.display().to_string();
        e.extend([
            ("FLOWMAP_RUN".into(), run.path()),
            ("FLOWMAP_TASK".into(), tid.into()),
            ("FLOWMAP_WORKSPACE".into(), s(run.work())),
            ("FLOWMAP_FLOW_DIR".into(), run.flow_dir()),
            ("FLOWMAP_INPUTS".into(), s(&inp)),
            ("FLOWMAP_ARTIFACTS".into(), s(&idx)),
            ("FLOWMAP_RESULT_FILE".into(), s(&res)),
            ("FLOWMAP".into(), bin()),
        ]);
        e.extend(run.g().top.result_env.iter().map(|k| (k.clone(), s(&res))));
        e.extend(
            ctx["inputs"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (input_var(k), text(v))),
        );
        let slot = st.nodes.get(&t.node);
        let slot = match &t.item {
            Some(i) => slot.and_then(|n| n.items.as_ref()?.get(i)),
            None => slot,
        };
        if let Some(a) = slot.and_then(|s| s.answer.clone()) {
            e.insert("FLOWMAP_ANSWER".into(), a);
        }
        if let Some(i) = &t.item {
            e.extend([
                ("FLOWMAP_ITEM_KEY".into(), i.clone()),
                ("FLOWMAP_ITEM".into(), ctx["item"].to_string()),
            ]);
        }
        Ok(e)
    }

    fn exec(
        &self,
        tid: &str,
        argv: &[String],
        env: &HashMap<String, String>,
        timeout: f64,
        stdin: Option<&str>,
    ) -> Result<(Option<i32>, String)> {
        let log = self
            .run
            .dir
            .join("logs")
            .join(format!("{}.log", task_slug(tid)));
        let r = exec(argv, self.run.work(), env, stdin, timeout, &log, |pid| {
            self.procs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(tid.into(), pid);
            self.run.tx(|st| {
                let t = &mut st.tasks[tid];
                (t.pid, t.mark) = (Some(pid), Some(pid_mark(pid)));
                Ok(())
            })
        });
        self.procs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(tid);
        let (rc, mut out) = r?;
        let hide: Vec<String> = self
            .run
            .g()
            .secrets()
            .iter()
            .filter_map(|s| secret(s))
            .filter(|v| v.len() >= 6)
            .collect();
        if !hide.is_empty() {
            for h in &hide {
                out = out.replace(h, "***");
            }
            write(&log, &out)?;
        }
        Ok((rc, out))
    }

    fn script(&self, tid: &str, t: &Task, node: &Node, ctx: &Value) -> Result<Done> {
        let miss: Vec<&str> = node
            .secrets
            .iter()
            .filter(|s| secret(s).is_none())
            .map(String::as_str)
            .collect();
        if !miss.is_empty() {
            return refuse(format!("缺少环境变量 {}", miss.join("、")));
        }
        let own = |a: &[&str], s: String| {
            a.iter()
                .map(std::string::ToString::to_string)
                .chain([s])
                .collect::<Vec<_>>()
        };
        let argv = match &node.run {
            Some(Value::Array(a)) if !a.is_empty() => a
                .iter()
                .map(|x| render(&text(x), ctx))
                .collect::<Result<Vec<_>>>()?,
            Some(Value::String(s)) => match node.shell.as_deref() {
                Some("python") => own(&["python3", "-c"], s.clone()),
                Some("node") => own(&["node", "--input-type=module", "-e"], s.clone()),
                _ => own(&["bash", "-c"], s.clone()),
            },
            _ => return refuse("run 要写成一段脚本，或命令和参数的列表"),
        };
        let env = self.env(node, tid, t, ctx)?;
        let limit = node.timeout.unwrap_or(600.0);
        let (rc, log) = self.exec(tid, &argv, &env, limit, None)?;
        let Some(rc) = rc else {
            return Ok(Done::new(
                "fail",
                format!(
                    "超过 {limit} 秒没跑完，已停掉。末尾输出：{}",
                    tail(&log, 600)
                ),
            ));
        };
        let mut r = Done::new("pass", tail(&log, 200));
        let mut said = false;
        if let Ok(raw) = fs::read_to_string(&env["FLOWMAP_RESULT_FILE"]) {
            let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&raw) else {
                return Ok(Done::new("fail", "结果文件不是合法的 JSON 对象"));
            };
            let s = |k: &str| o.get(k).and_then(Value::as_str).map(String::from);
            if let Some(x) = s("outcome") {
                said = matches!(x.as_str(), "rework" | "human" | "fail");
                if !said && x != "pass" {
                    return Ok(Done::new(
                        "fail",
                        format!("结果文件里的 outcome 不认识：{x}"),
                    ));
                }
                r.outcome = x;
            }
            r.summary = s("summary").unwrap_or(r.summary);
            r.target = s("target");
            r.left = o
                .get("warnings")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(text)
                .collect();
            r.routes = match o.get("routes").or(o.get("route")) {
                Some(Value::Array(a)) => a.iter().map(text).collect(),
                Some(Value::Null) | None => vec![],
                Some(v) => vec![text(v)],
            };
            for i in o
                .get("issues")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                r.issues.push(match i {
                    Value::Object(_) => serde_json::from_value(i.clone())
                        .unwrap_or_else(|_| Issue::new(i.to_string(), "")),
                    v => Issue::new(text(v), ""),
                });
            }
        }
        if rc != 0 && !said {
            return Ok(Done::new(
                "fail",
                format!("退出码 {rc}。{}", tail(&log, 1500)),
            ));
        }
        Ok(r)
    }

    /// 环节验收里由引擎跑的那部分。
    fn check(&self, tid: &str, t: &Task, node: &Node, ctx: &Value) -> Result<Done> {
        let (proofs, issues) = run_checks(self.run, tid, node, ctx, self.env(node, tid, t, ctx)?)?;
        let n = node.by(By::Check).count();
        let mut r = Done::new(
            if issues.is_empty() { "pass" } else { "rework" },
            format!("{}/{n} 条达到", n - issues.len()),
        );
        (r.proofs, r.issues) = (proofs, issues);
        Ok(r)
    }

    fn http(&self, node: &Node, ctx: &Value) -> Result<Done> {
        let mut ctx = ctx.clone();
        ctx["secret"] = self
            .run
            .g()
            .secrets()
            .iter()
            .map(|s| (s.clone(), json!(secret(s).unwrap_or_default())))
            .collect();
        let q = deep(node.request.as_ref().unwrap_or(&Value::Null), &ctx)?;
        let url = text(&q["url"]);
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return refuse("request.url 只能是 http 或 https");
        }
        let body = q.get("body").filter(|b| !b.is_null()).map(text);
        let method = q["method"].as_str().map_or(
            if body.is_some() { "POST" } else { "GET" }.into(),
            str::to_uppercase,
        );
        let mut r = ureq::request(&method, &url)
            .timeout(Duration::from_secs_f64(node.timeout.unwrap_or(60.0)));
        let mut typed = false;
        for (k, v) in q
            .get("headers")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            typed |= k.eq_ignore_ascii_case("content-type");
            r = r.set(k, &text(v));
        }
        if body.is_some() && !typed {
            r = r.set("Content-Type", "application/json");
        }
        let sent = match &body {
            Some(b) => r.send_bytes(b.as_bytes()),
            None => r.call(),
        };
        let resp = match sent {
            Ok(x) | Err(ureq::Error::Status(_, x)) => x,
            Err(e) => return Ok(Done::new("fail", format!("请求没发成功：{}", e.kind()))),
        };
        let code = resp.status();
        let mut raw = vec![];
        resp.into_reader().take(50_000_000).read_to_end(&mut raw)?;
        let good = if node.expect.is_empty() {
            (200..300).contains(&code)
        } else {
            node.expect.contains(&code)
        };
        if !good {
            return Ok(Done::new(
                "fail",
                format!("HTTP {code}：{}", tail(&String::from_utf8_lossy(&raw), 400)),
            ));
        }
        if let Some(o) = node.outputs.first() {
            let f = self.run.work().join(render(&o.path, &ctx)?);
            fs::create_dir_all(f.parent().unwrap_or(self.run.work()))?;
            fs::write(f, &raw)?;
        }
        Ok(Done::new(
            "pass",
            format!("HTTP {code}，{} 字节", raw.len()),
        ))
    }

    /// 无人值守时用命令行 Agent 做这个节点；它自己交卷，没交就算失败。
    fn agent(&self, tid: &str, node: &Node) -> Result<Option<Done>> {
        let text = fs::read_to_string(self.run.task_dir(tid).join("brief.md"))?;
        let env = HashMap::from([
            ("FLOWMAP_TASK".to_string(), tid.to_string()),
            ("FLOWMAP_RUN".into(), self.run.path()),
            ("FLOWMAP".into(), bin()),
        ]);
        let argv = [
            "bash".into(),
            "-c".into(),
            self.run.meta.agent_cmd.clone().unwrap_or_default(),
        ];
        let (rc, log) = self.exec(
            tid,
            &argv,
            &env,
            node.timeout.unwrap_or(3600.0),
            Some(&text),
        )?;
        if !self.run.state()?.tasks[tid].open {
            return Ok(None);
        }
        let how = rc.map_or("超时".into(), |c| format!("退出码 {c}"));
        Ok(Some(Done::new(
            "fail",
            format!("Agent 结束了但没有交卷（{how}）。{}", tail(&log, 400)),
        )))
    }
}

/// 不能重复执行的步骤：写了 `once` 的，以及会改东西的 HTTP 请求。
fn once(n: &Node) -> bool {
    let get = n
        .request
        .as_ref()
        .and_then(|r| r.get("method"))
        .and_then(Value::as_str)
        .unwrap_or(
            if n.request.as_ref().is_some_and(|r| r.get("body").is_some()) {
                "POST"
            } else {
                "GET"
            },
        );
    n.once
        .unwrap_or(n.kind == "http" && !get.eq_ignore_ascii_case("GET"))
}
