# 整体是怎么实现的

一句话：**引擎是一个状态机，状态在磁盘上；Agent 是它的执行者之一，一次领一个任务，做完交卷，合格了状态机才往前走。**

## 全景

```mermaid
flowchart TD
  map["流程 YAML / JSON"] -->|"check、start：读取、展开、检查"| disk[("运行目录 .flowmap/runs/…")]
  disk <-->|"算下一步，写任务书"| driver["后台推进进程"]
  driver <-->|"执行"| exec["脚本、HTTP、检查命令"]
  disk -->|"flowmap next：现在做什么"| host("宿主 Agent"):::agent
  host -->|"起新的"| sub("子 Agent"):::agent
  sub -->|"flowmap submit：交卷"| judge["收卷核对"]:::check
  host -->|"问你要决定的事"| user{{"你"}}:::human
  user -->|"你的回答，由 Agent 用 decide 记下"| judge
  judge -->|"合格才写入，再起推进进程"| disk
```

有三类角色在动，彼此不直接通信，全部通过运行目录交接：

1. **推进进程**：`flowmap start`、`submit` 之后在后台起的一个进程（内部命令 `_drive`）。它把所有确定性的事情做完，做到没事可做就退出。它不是常驻服务。
2. **宿主 Agent**：你正在用的 Claude Code、Codex 或 Cursor 会话。它运行 `flowmap next`，拿到“现在做什么”，去起子 Agent。它是编排者，但不做决定。
3. **子 Agent**：读一份任务书，做完，运行 `flowmap submit`。

任何一个中途死掉，另外两个都不受影响，因为状态不在它们手里。

## 为什么 Agent 能照着跑

关键在于每个环节都不需要它“记得”或“自觉”：

| 需要的事 | 靠什么做到 |
|---|---|
| 知道下一步 | 每次输出的最后一行就是下一条命令。`flowmap next` 每次都从磁盘算，可以反复运行，不会推进流程，也不会重复派活 |
| 只做这一步 | 没轮到的步骤没有任务，`next` 不会提到它，交卷也会被拒绝 |
| 知道做到什么程度 | 任务书列出全部标准，包括之后别人会拿来验它的 |
| 会交卷 | 任务书末尾印着完整的交卷命令，填上证据就能用 |
| 真的做完了 | 引擎核对产物、格式、改动范围，跑检查命令，核对每条证据 |
| 错了能改对 | 打回的原因写进下一轮任务书，连同历次提过的问题 |
| 上游错了也退得回去 | 执行者带着证据把上游打回，不用将就着往下做 |
| 中途换人不丢东西 | 没交卷就结束的子 Agent，由 hook 拦住；拦不住就重新派，并告诉接手的人之前卡在哪 |
| 该停就停 | 人工节点没有任务可领，`next` 只会告诉它去问用户，问到了再记下来 |

Agent 这一侧要学的，只有一份[四十来行的技能说明](/guide/agents#技能说明全文)。这些设计是怎么照顾弱模型的，见[让能力弱的模型也走得稳](/implementation/agent-first)。

## 代码分布

引擎是 `crates/flowmap`，约 9400 行 Rust（不含测试）：

| 文件 | 职责 |
|---|---|
| `spec.rs` | 流程格式：读取、展开环节、把标准变成节点、检查、提醒 |
| `sched.rs` | 调度规则。纯函数，不碰文件、时间和进程 |
| `engine.rs` | 建任务、收卷核对、把结果落到状态上、打回、等人 |
| `driver.rs` | 后台推进进程：并行跑脚本、HTTP、检查，恢复中断 |
| `brief.rs` | 任务书 |
| `turn.rs` | `next` 的回答：带流程的那个 Agent 现在该做什么 |
| `library.rs` | 项目里有哪些流程：查找、列出、新建 |
| `work.rs` | 和工作目录打交道：起停进程、快照、核对产物、存档 |
| `store.rs` | 落盘：状态、事件流水、锁、原子写 |
| `host.rs` | 现在是哪个 Agent 在调用、会话号、是不是子 Agent、子 Agent 怎么起 |
| `hooks.rs` | 宿主的 hook：拦提前收工、转交批准、显示进度 |
| `install.rs` | 把技能说明和 hook 装进各家 Agent，以及去掉、检查 |
| `progress.rs` | 终端里的进度图和一行进度 |
| `render.rs` | 网页、mermaid、验收单、本机服务 |
| `schema.rs` `tpl.rs` | JSON Schema 校验、`{{…}}` 模板 |
| `text/` | 给 Agent 看的两份技能说明、完整说明和写法说明，编译进可执行文件 |
| `main.rs` | 命令行 |

脚本层是 TypeScript：

| 包 | 职责 |
|---|---|
| `packages/kit` | 流程的类型、`defineMap` / `chain`、脚本步骤助手、从 Friday / LoopForge 导入。还没有发布到 npm，要用就克隆仓库 |
| `packages/cli` | npm 包 `@agent-flowmap/cli`：按平台找到编译好的引擎，把自己换成它。[为什么这样分发](/implementation/decisions#用-npm-分发编译好的引擎) |
| `packages/viewer` | 可视化页面，tsdown 打包后拼成一个 HTML，由 Rust 用 `include_str!` 嵌进可执行文件 |

引擎读 YAML 和 JSON。TypeScript 只是生成 JSON 的一种写法，不用它也完全可以。

## 接着读

- [一次运行的全过程](/implementation/walkthrough)：拿真实的一次运行，逐条命令看。
- [图：展开、调度、打回](/implementation/graph)：下一步是怎么算出来的。
- [任务书与收卷](/implementation/handoff)：和 Agent 交接的那一面。
- [让能力弱的模型也走得稳](/implementation/agent-first)：给 Agent 用的命令行该长什么样。
- [落盘、并发与恢复](/implementation/recovery)：为什么杀掉哪个进程都不要紧。
