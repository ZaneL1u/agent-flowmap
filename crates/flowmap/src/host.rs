//! 现在是哪个 Agent 在调用：会话号从哪拿，子 Agent 怎么起，hook 有没有在工作。

use crate::store::{Run, slug};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Claude,
    Codex,
    Cursor,
    Kimi,
    OpenCode,
    Antigravity,
    Gemini,
}

/// 一个 Agent 里再起另一个时，外层的环境变量会传进来，所以特征更明确的排在前面，Claude Code 放最后。
const SIGNS: &[(Host, &[&str])] = &[
    (Host::Codex, &["CODEX_SESSION_ID", "CODEX_THREAD_ID"]),
    (Host::Cursor, &["CURSOR_CONVERSATION_ID", "CURSOR_AGENT"]),
    (Host::Kimi, &["KIMI_CODE_SESSION_ID"]),
    (Host::OpenCode, &["OPENCODE_SESSION_ID", "OPENCODE"]),
    (Host::Antigravity, &["ANTIGRAVITY_CONVERSATION_ID"]),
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

/// 一条命令默认最多等多久（秒）。各家最短 60 秒超时，要赶在它前面返回；
/// Codex 和 Antigravity 过几秒就把命令转到后台，模型常常不回头看，结果就丢了。
/// 没等到也不要紧，引擎在后台接着跑，再运行一次 next 就行。
pub fn patience() -> f64 {
    match detect() {
        Some(Host::Antigravity) => 4.0,
        Some(Host::Codex) => 8.0,
        _ => 50.0,
    }
}

/// 这个宿主能起子 Agent。认不出来的当作不能：那时是主会话自己做，没有谁可等。
pub fn delegates() -> bool {
    !matches!(detect(), None | Some(Host::Gemini))
}

/// 怎么起子 Agent，说到工具名为止：能力弱的模型不用自己去猜。
pub fn subagent() -> &'static str {
    match detect() {
        Some(Host::Claude) => "用 Agent 工具（subagent_type 填 general-purpose）",
        Some(Host::Codex) => "用 spawn_agent（fork_turns 填 none，不然会把这里的对话整段带过去）",
        Some(Host::Cursor) => "用 Task 工具",
        Some(Host::Kimi) => "用 Agent 工具",
        Some(Host::OpenCode) => "用 task 工具",
        Some(Host::Antigravity) => "用 invoke_subagent（TypeName 填 self）",
        _ => "没有子 Agent 工具，就由你自己一份一份读任务书做完并交卷",
    }
}

/// 任务作废了，怎么把还在做它的子 Agent 停掉。
pub fn halt() -> &'static str {
    match detect() {
        Some(Host::Claude) => "用 TaskStop",
        Some(Host::Codex) => "用 close_agent",
        _ => "用你停掉子 Agent 的工具",
    }
}

/// 用哪个工具问用户。有的宿主只在某些模式下给这个工具，所以都要留一条退路。
pub fn asker() -> &'static str {
    match detect() {
        Some(Host::Claude | Host::Kimi) => "用 AskUserQuestion 工具直接问用户",
        Some(Host::Codex) => "用 request_user_input 工具直接问用户",
        Some(Host::Cursor) => "用 AskQuestion 工具直接问用户",
        Some(Host::OpenCode) => "用 question 工具直接问用户",
        Some(Host::Antigravity) => "用 ask_question 工具直接问用户",
        Some(Host::Gemini) => "用 ask_user 工具直接问用户",
        None => "用你的提问工具直接问用户",
    }
}

/// 子 Agent 还在做时怎么等最省事。
pub fn linger() -> &'static str {
    match detect() {
        Some(Host::Codex) => "先用 wait 等它结束，再运行",
        _ => "再运行一次接着等",
    }
}

/// 这个会话的 hook 真的跑起来过。只看配置文件不算数：Codex 的 hook 要用户批准才会执行。
pub fn hooked(run: &Run) -> bool {
    let (Some(s), Some(home)) = (run.session(), run.dir.ancestors().nth(2)) else {
        return false;
    };
    home.join("hooks").join(slug(&s)).is_file()
}
