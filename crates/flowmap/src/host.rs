//! 现在是哪个 Agent 在调用：会话号从哪拿，子 Agent 怎么起，hook 有没有在工作。

use crate::store::{Run, slug};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Claude,
    Codex,
    Cursor,
    Kimi,
    OpenCode,
    Gemini,
}

/// 一个 Agent 里再起另一个时，外层的环境变量会传进来，所以特征更明确的排在前面，Claude Code 放最后。
const SIGNS: &[(Host, &[&str])] = &[
    (Host::Codex, &["CODEX_SESSION_ID", "CODEX_THREAD_ID"]),
    (Host::Cursor, &["CURSOR_CONVERSATION_ID", "CURSOR_AGENT"]),
    (Host::Kimi, &["KIMI_CODE_SESSION_ID"]),
    (Host::OpenCode, &["OPENCODE_SESSION_ID", "OPENCODE"]),
    (Host::Gemini, &["GEMINI_CLI"]),
    (Host::Claude, &["CLAUDE_CODE_SESSION_ID", "CLAUDECODE"]),
];

fn var(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

pub fn detect() -> Option<Host> {
    SIGNS
        .iter()
        .find(|(_, v)| v.iter().any(|k| var(k).is_some()))
        .map(|x| x.0)
}

/// 会话号。和这个宿主交给 hook 的那个一致，hook 靠它知道哪条流程归哪个会话。
pub fn session() -> Option<String> {
    let (_, v) = SIGNS.iter().find(|x| Some(x.0) == detect())?;
    v.iter().filter(|k| k.ends_with("_ID")).find_map(|k| var(k))
}

/// 现在这条命令是谁在跑：主会话还是被派出来的子 Agent。
/// Codex 的子 Agent 和主会话共用会话号，线程号不同；别家看不出来，返回 None。
pub fn worker() -> Option<bool> {
    (detect() == Some(Host::Codex))
        .then(|| Some(var("CODEX_THREAD_ID")? != var("CODEX_SESSION_ID")?))
        .flatten()
}

/// 带着流程走的是谁。同一个会话里可能有好几个 Agent，光有会话号不够。
pub fn thread() -> Option<String> {
    var("CODEX_THREAD_ID").or_else(session)
}

/// 怎么起子 Agent，说到工具名为止：能力弱的模型不用自己去猜。
pub fn subagent() -> &'static str {
    match detect() {
        Some(Host::Claude) => "用 Agent 工具（subagent_type 填 general-purpose）",
        Some(Host::Codex) => "用 spawn_agent",
        Some(Host::Cursor) => "用 Task 工具",
        Some(Host::Kimi) => "用 Agent 工具",
        Some(Host::OpenCode) => "用 task 工具",
        _ => "没有子 Agent 工具，就由你自己一份一份读任务书做完并交卷",
    }
}

/// 这个会话的 hook 真的跑起来过。只看配置文件不算数：Codex 的 hook 要用户批准才会执行。
pub fn hooked(run: &Run) -> bool {
    let (Some(s), Some(home)) = (run.session(), run.dir.ancestors().nth(2)) else {
        return false;
    };
    home.join("hooks").join(slug(&s)).is_file()
}
