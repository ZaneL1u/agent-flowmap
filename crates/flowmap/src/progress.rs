//! 终端里的进度图：走过的收起来，手里这一步展开，后面的先列着。
//!
//! 只用左边一条竖线，不画右边框：中文在很多字体里不是正好两格宽，右边框会歪。

use crate::brief::who_works;
use crate::engine::graph_name;
use crate::render::one_line;
use crate::sched;
use crate::spec::{Graph, Node};
use crate::store::{Run, State, Status, epoch};
use indexmap::IndexMap;
use std::collections::HashMap;

/// 走过的步骤一层最多留几行，再早的并成一行；后面没到的也一样。
const PAST: usize = 3;
const AHEAD: usize = 4;
const BAR: usize = 16;

#[derive(Clone, Copy, Default)]
pub struct Style {
    pub color: bool,
    /// 全部展开，一步都不收
    pub full: bool,
}

struct Unit<'a> {
    key: &'a str,
    node: &'a Node,
    status: Status,
    rank: usize,
}

struct View<'a> {
    g: &'a Graph,
    st: &'a State,
    ranks: HashMap<&'a str, usize>,
    style: Style,
}

/// 环节以出口为准：里面都走完、验收过了才算完成。
pub fn status(st: &State, k: &str) -> Status {
    let s = st.nodes[k].status;
    match st.nodes.get(&format!("{k}/$end")).map(|e| e.status) {
        Some(Status::Pending) if s == Status::Ok => {
            let inside = format!("{k}/");
            let of = |x: Status| {
                st.nodes
                    .iter()
                    .any(|(n, v)| n.starts_with(&inside) && v.status == x)
            };
            if of(Status::Failed) {
                Status::Failed
            } else if of(Status::Waiting) && !of(Status::Running) {
                Status::Waiting
            } else {
                Status::Running
            }
        }
        Some(e) if s == Status::Ok => e,
        _ => s,
    }
}

pub fn mark(s: Status) -> &'static str {
    match s {
        Status::Ok => "✓",
        Status::Failed => "✗",
        Status::Running => "▶",
        Status::Waiting => "⏸",
        Status::Skipped => "–",
        _ => "·",
    }
}

/// 没通过、先记着的检查也算走过了，但不能画成通过；还有几项没轮到的也一样。
pub fn sign(st: &State, k: &str, s: Status) -> &'static str {
    let n = &st.nodes[k];
    let part = n.items.iter().flatten().any(|(_, x)| x.parked);
    mark(match s {
        Status::Ok if n.held.is_some() => Status::Failed,
        Status::Ok if part => Status::Waiting,
        s => s,
    })
}

fn live(s: Status) -> bool {
    matches!(s, Status::Running | Status::Waiting | Status::Failed)
}

fn past(s: Status) -> bool {
    matches!(s, Status::Ok | Status::Skipped)
}

/// 走到这一步要先走几步，用来排先后；同一层里数字相同的就是并排的。
fn rank<'a>(g: &'a Graph, k: &'a str, seen: &mut HashMap<&'a str, usize>) -> usize {
    if let Some(r) = seen.get(k) {
        return *r;
    }
    let r = g
        .into(k)
        .map(|e| rank(g, &e.from, seen) + 1)
        .max()
        .unwrap_or(0);
    seen.insert(k, r);
    r
}

pub fn at(s: &str) -> Option<i64> {
    jiff::Timestamp::strptime("%Y-%m-%dT%H:%M:%S%z", s)
        .ok()
        .map(jiff::Timestamp::as_second)
}

pub fn lasted(s: i64) -> String {
    match s.max(0) {
        s if s < 60 => format!("{s} 秒"),
        s if s < 3600 => format!("{} 分", s / 60),
        s => format!("{} 时 {} 分", s / 3600, s % 3600 / 60),
    }
}

fn span(from: &str, to: Option<&str>) -> Option<String> {
    #[expect(clippy::cast_possible_truncation, reason = "秒数远小于 i64 上限")]
    let end = to.map_or(Some(epoch() as i64), at)?;
    Some(lasted(end - at(from)?))
}

pub fn count(g: &Graph, st: &State) -> (usize, usize) {
    let done = g.real().filter(|k| past(st.nodes[*k].status)).count();
    (done, g.real().count())
}

impl<'a> View<'a> {
    fn new(g: &'a Graph, st: &'a State, style: Style) -> Self {
        let mut ranks = HashMap::new();
        for k in g.nodes.keys() {
            rank(g, k, &mut ranks);
        }
        View {
            g,
            st,
            ranks,
            style,
        }
    }

    fn units(&self, level: &str) -> Vec<Unit<'a>> {
        let mut v: Vec<Unit> = self
            .g
            .nodes
            .iter()
            .filter(|(_, n)| n.level == level && n.kind != "leave")
            .map(|(k, n)| Unit {
                key: k,
                node: n,
                status: status(self.st, k),
                rank: self.ranks[k.as_str()],
            })
            .collect();
        v.sort_by_key(|u| u.rank);
        v
    }

    fn paint(&self, code: &str, s: &str) -> String {
        if self.style.color && !s.is_empty() {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.into()
        }
    }

    /// 环节里自动生成的验收步骤叫「环节名 · 检查」，已经画在环节底下了，前半截不用再说一遍。
    fn name(&self, n: &Node) -> String {
        let stage = self.g.nodes.get(&n.level).map_or("", |s| s.name.as_str());
        n.name
            .strip_prefix(stage)
            .and_then(|x| x.strip_prefix(" · "))
            .filter(|_| n.auto && !stage.is_empty())
            .unwrap_or(&n.name)
            .into()
    }

    fn inside(&self, k: &str) -> usize {
        let p = format!("{k}/");
        self.g.real().filter(|x| x.starts_with(&p)).count()
    }

    fn note(&self, u: &Unit, open: bool) -> String {
        let s = &self.st.nodes[u.key];
        let mut v: Vec<String> = vec![];
        if u.node.kind == "enter" && !open {
            v.push(format!("{} 步", self.inside(u.key)));
        }
        if let Some(i) = &s.items {
            let ok = i.values().filter(|x| x.status == Status::Ok).count();
            v.push(format!("{ok}/{} 项", i.len()));
        }
        let aside = sched::aside(self.st);
        let n = aside.iter().filter(|(k, _)| *k == u.key).count();
        if n > 0 {
            v.push(format!("{n} 项有疑问，先放着"));
        }
        if s.reworks > 0 {
            v.push(format!("第 {} 遍", s.reworks + 1));
        }
        if s.held.is_some() && u.status == Status::Ok {
            v.push("没通过，等其他检查查完一起打回".into());
        }
        match u.status {
            Status::Skipped => v.push("不走这条".into()),
            Status::Waiting if u.node.kind != "enter" => v.push("等你决定".into()),
            Status::Failed if u.node.kind != "enter" => {
                v.extend(s.error.as_ref().map(|e| one_line(e, 60)));
            }
            Status::Running if u.node.kind != "enter" => {
                v.push(who_works(u.node).into());
                v.extend(s.started.as_ref().and_then(|t| span(t, None)));
            }
            _ => {}
        }
        v.join(" · ")
    }

    fn line(&self, u: &Unit, open: bool, pre: &str, lane: &str) -> String {
        let sign = sign(self.st, u.key, u.status);
        let code = match u.status {
            Status::Ok if sign == "✗" => "31",
            Status::Ok => "32",
            Status::Failed => "31",
            Status::Running => "1;36",
            Status::Waiting => "1;33",
            _ => "2",
        };
        let note = self.note(u, open);
        let name = self.name(u.node);
        let text = if live(u.status) {
            self.paint(code, &name)
        } else if u.status == Status::Ok {
            name
        } else {
            self.paint("2", &name)
        };
        let gap = if note.is_empty() { "" } else { "  " };
        format!(
            "{}{} {text}{gap}{}",
            self.paint("2", &format!("{pre}{lane}")),
            self.paint(code, sign),
            self.paint("2", &note)
        )
    }

    fn level(&self, level: &str, pre: &str, out: &mut Vec<String>) {
        let units = self.units(level);
        let mut rows: IndexMap<usize, Vec<&Unit>> = IndexMap::new();
        for u in &units {
            rows.entry(u.rank).or_default().push(u);
        }
        let rows: Vec<Vec<&Unit>> = rows.into_values().collect();
        let first = rows
            .iter()
            .position(|r| r.iter().any(|u| !past(u.status)))
            .unwrap_or(rows.len());
        let last = rows
            .iter()
            .rposition(|r| r.iter().any(|u| u.status != Status::Pending))
            .map_or(0, |i| i + 1);
        let (mut from, mut to) = (0, rows.len());
        // 走完以后不收：那时候看的是全貌
        if !self.style.full && self.st.status == Status::Running {
            // 只多出一行时不收：换成“还有 1 步”并不更短
            if first > PAST + 1 {
                from = first - PAST;
            }
            if rows.len() > last + AHEAD + 1 {
                to = last + AHEAD;
            }
        }
        let steps = |r: &[Vec<&Unit>]| {
            r.iter()
                .flatten()
                .map(|u| {
                    if u.node.kind == "enter" {
                        self.inside(u.key)
                    } else {
                        1
                    }
                })
                .sum::<usize>()
        };
        if from > 0 {
            let t = format!("{pre}✓ 前面 {} 步已走完", steps(&rows[..from]));
            out.push(self.paint("2", &t));
        }
        for row in &rows[from..to] {
            for (i, u) in row.iter().enumerate() {
                let lane = match (row.len(), i) {
                    (1, _) => "",
                    (_, 0) => "┌ ",
                    (n, i) if i + 1 == n => "└ ",
                    _ => "├ ",
                };
                let open = u.node.kind == "enter" && (self.style.full || live(u.status));
                out.push(self.line(u, open, pre, lane));
                if open {
                    let side = if lane.is_empty() {
                        "│  "
                    } else {
                        "│ │  "
                    };
                    self.level(u.key, &format!("{pre}{side}"), out);
                }
            }
        }
        if to < rows.len() {
            let t = format!("{pre}· 后面还有 {} 步", steps(&rows[to..]));
            out.push(self.paint("2", &t));
        }
    }

    fn bar(&self) -> String {
        let (done, all) = count(self.g, self.st);
        let n = (done * BAR).checked_div(all).unwrap_or(0);
        format!(
            "{}{} {done}/{all}",
            self.paint("32", &"━".repeat(n)),
            self.paint("2", &"─".repeat(BAR - n))
        )
    }

    /// 真正在做的步骤（不算环节这层壳），按先后排。
    fn steps(&self, want: impl Fn(Status) -> bool) -> Vec<(&'a String, &'a Node)> {
        let mut v: Vec<(&usize, (&String, &Node))> = self
            .g
            .real()
            .filter(|k| want(self.st.nodes[*k].status))
            .map(|k| (&self.ranks[k.as_str()], (k, &self.g.nodes[k])))
            .collect();
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    }
}

fn headline(run: &Run, st: &State, v: &View) -> String {
    let end = (st.status != Status::Running)
        .then(|| {
            run.events()
                .last()
                .and_then(|e| e["at"].as_str().map(String::from))
        })
        .flatten();
    let word = match st.status {
        Status::Ok => "走完了",
        Status::Failed => "失败",
        Status::Stopped => "已停止",
        _ if sched::asking(st) => "等你决定",
        _ => "进行中",
    };
    let mut l = vec![word.to_string()];
    l.extend(span(&run.meta.created, end.as_deref()));
    format!("{}  {}  {}", graph_name(run.g()), v.bar(), l.join(" · "))
}

/// 一次运行的进度图。
pub fn map(run: &Run, st: &State, style: Style) -> String {
    let v = View::new(run.g(), st, style);
    let mut l = vec![headline(run, st, &v), String::new()];
    v.level("", "  ", &mut l);
    l.join("\n")
}

/// 还没开跑的流程：整张图从头列到尾。
pub fn plan(g: &Graph) -> String {
    let st = crate::sched::init(g);
    let v = View::new(
        g,
        &st,
        Style {
            full: true,
            color: false,
        },
    );
    let mut l = vec![
        format!("{}（{} 步）", graph_name(g), g.real().count()),
        String::new(),
    ];
    v.level("", "  ", &mut l);
    l.join("\n")
}

/// 一行版：刚做完的 → 手里的 → 下一个。放状态栏，也放在 `next` 的开头。
pub fn strip(run: &Run, st: &State, style: Style) -> String {
    let v = View::new(run.g(), st, style);
    let mut parts = vec![];
    if let Some((k, n)) = v.steps(|s| s == Status::Ok).last() {
        let sign = sign(st, k, Status::Ok);
        let code = if sign == "✗" { "31" } else { "32" };
        parts.push(v.paint(code, &format!("{sign} {}", n.name)));
    }
    let now: Vec<String> = run
        .g()
        .real()
        .filter(|k| live(st.nodes[*k].status))
        .map(|k| {
            let s = &st.nodes[k];
            let again = match s.reworks {
                0 => String::new(),
                n => format!("（第 {} 遍）", n + 1),
            };
            format!("{} {}{again}", mark(s.status), run.g().nodes[k].name)
        })
        .collect();
    if !now.is_empty() {
        let more = if now.len() > 2 {
            format!(" 等 {} 步", now.len())
        } else {
            String::new()
        };
        let t = format!(
            "{}{more}",
            now.iter().take(2).cloned().collect::<Vec<_>>().join("、")
        );
        parts.push(v.paint("1;36", &t));
    }
    if let Some((_, n)) = v.steps(|s| s == Status::Pending).first() {
        parts.push(v.paint("2", &format!("· {}", n.name)));
    }
    format!(
        "{}  {}  {}",
        graph_name(run.g()),
        v.bar(),
        parts.join(" → ")
    )
}
