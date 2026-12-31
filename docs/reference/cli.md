# 命令行

这些命令主要是给 Agent 用的，每次输出的末尾都会告诉它下一条命令。你平时会用到的只有 `install`、`watch`、`view` 和 `report`。

`<运行>` 可以写运行名，也可以写运行目录的路径。`next` 不写时，取唯一在跑的那条；没有在跑的，取最近开始的一条。`<流程>` 是 [YAML 或 JSON 文件](/reference/format)，也可以是 `flowmap list` 里的名字。

## 装进 Agent

| 命令 | 做什么 |
|---|---|
| `flowmap install [claude] [codex] [cursor] [antigravity] [other]` | 装[两份技能说明和 hook](/guide/agents)。不写装给谁时，装给这台机器上有的。`--global` 装到全局，`--no-hooks` 只装技能说明，`--statusline` 加 Claude Code 状态栏，`--force` 另一处已经装过也照装 |
| `flowmap uninstall` | 去掉，你自己的配置不动。`--global` 去掉全局的 |
| `flowmap doctor` | 看装成什么样了 |
| `flowmap guide` | 给 Agent 看的完整说明。不带任何参数运行 `flowmap` 也是它。`flowmap guide write` 是流程怎么写：字段、脚本怎么交结论、一个完整例子 |

## 写流程时

| 命令 | 做什么 |
|---|---|
| `flowmap list` | 有哪些流程可以用，各要什么输入。[从哪里找](/guide/library#放在哪) |
| `flowmap new <名字>` | 从模板新建一个能直接跑的流程，写进 `flows/` |
| `flowmap check [流程…]` | 检查流程，一次列出全部问题。可以写多个文件或目录，不写就检查全部。`!` 开头的是还没接上的能力，`?` 开头的是提醒。`--strict` 时有提醒也算不通过 |
| `flowmap schema <流程>` | 打印它要什么输入 |
| `flowmap render <流程或运行>` | 画成一个离线可开的网页。`-f mermaid` 输出 mermaid，`-f text` 输出终端里的图，`-o -` 打印到终端 |
| `flowmap convert <流程> <输出文件>` | YAML 和 JSON 互转，按输出文件的后缀决定。YAML 里的注释不会保留 |

## 跑流程时

| 命令 | 做什么 |
|---|---|
| `flowmap start <流程>` | 开始一次运行，跑到需要 Agent、需要人或结束为止。别名 `run`。同样的流程、输入和目录已经在跑时，接着那一次 |
| `flowmap next [运行]` | 现在该做什么。可以反复运行，不会推进流程。别名 `continue` |
| `flowmap submit <运行> <任务>` | Agent 交卷。完整命令印在任务书末尾，不用自己拼 |
| `flowmap decide <运行> <代码> <决定> --text <用户的原话>` | Agent 问过你以后，把你的决定记下来。完整命令印在 `ASK` 的输出里。你也可以自己在终端里运行，不写后面几项会逐个问 |

### 输出的第一行

`start` 和 `next` 的第一行一定是状态，最后一段一定是下一个动作：

| 状态 | 意思 |
|---|---|
| `DO` | 有任务要 Agent 做 |
| `ASK` | 要用户决定，Agent 该去问了 |
| `WORKING` | 引擎或子 Agent 还在做，再运行一次 `next` |
| `DONE` `FAILED` `STOPPED` | 走完、失败、被停止 |

`submit` 的回答以 `ACCEPTED`（收下）、`REJECTED`（不合格，改好再交）或 `STOPPED`（次数用完，已转给用户）开头。

### `start` 的参数

| 参数 | 说明 |
|---|---|
| `-i, --input 键=值` | 一个输入，可以写多次。值能当 JSON 读就按 JSON |
| `--inputs <文件或 ->` | 一个 JSON 对象，`-` 表示标准输入 |
| `-w, --workspace <目录>` | 工作目录。在现有项目里做事就写 `-w .`；不写时在运行目录里新建一个空的 |
| `--name <名字>` | 运行名。不写时用流程 id 加时间 |
| `--new` | 就算同样的运行还没结束，也另开一次 |
| `--agent-cmd <命令>` | [无人值守](/guide/agents#无人值守)：用这条命令做 Agent 步骤 |
| `--wait <秒>` | 最多等多久。缺省 50；在 Codex 里是 8，在 Antigravity 里是 4，因为它们过几秒就把命令转到后台。等不到就先返回，不影响后台继续跑 |
| `--no-wait` | 起了就返回，打印运行目录 |
| `--json` | 输出 JSON |

### `submit` 的参数

| 参数 | 说明 |
|---|---|
| `--summary <文字>` | 必填，一句话说做了什么 |
| `--accept <JSON、文件或 ->` | 逐条结论：`{"标准 id": {"ok": true, "evidence": "…"}}`。评审没达到时可以加 `"items": ["项"]` |
| `--outcome pass / rework / human` | 缺省 `pass`。`human` 表示要问用户。通过还是打回，最后由引擎按逐条结论定 |
| `--route <标签>` | 这一步要选分支时，选哪条 |
| `--issues <JSON、文件或 ->` | `[{"title": "…", "detail": "…"}]`。评审用来写标准以外的问题；执行者配合 `--outcome rework` 用来说明上游哪里不成立 |
| `--target <步骤>` | 评审用：指定打回到哪一步 |

### 决定有哪几种

| 决定 | 什么时候能用 |
|---|---|
| 批准 | 人工验收、返工次数用完（接受现状）、脚本提了问题但不用改、步骤中断但确认已经生效 |
| 打回 + 原因 | 有可打回的步骤时 |
| 继续 | 返工次数用完，再给一次机会，可以补充说明 |
| 答复 + 内容 | Agent 或脚本提了问题 |
| 重试 | 步骤中断，确认可以重跑 |
| 终止 | 都可以 |

## 看进度

| 命令 | 做什么 |
|---|---|
| `flowmap watch [运行]` | 在终端里一直看着，走完自动退出 |
| `flowmap status [运行]` | 看一眼[进度图](/guide/progress)。`--full` 列出每一步的结论和验收。不写运行时列出全部 |
| `flowmap view <运行>` | 在 `http://127.0.0.1:8790/` 实时看，`--port` 换端口 |
| `flowmap report <运行>` | 验收单，Markdown 格式：每条标准谁验的、凭什么，还没解决的事，时间花在哪 |

## 停、续、重来

| 命令 | 做什么 |
|---|---|
| `flowmap stop <运行>` | 停止，正在跑的脚本一起停掉 |
| `flowmap resume <运行>` | 恢复 |
| `flowmap retry <运行> <步骤>` | 从这一步重跑它和全部下游 |

## 其他

退出码：0 正常，等用户决定也算；1 流程失败，或 `check --strict` 有提醒；2 用法不对、流程不合法，或操作被拒绝。

| 环境变量 | 说明 |
|---|---|
| `FLOWMAP_HOME` | 运行记录放哪。不设时用当前目录往上第一个已有的 `.flowmap`，都没有就在当前目录新建 |
| `FLOWMAP_BIN` | 打印给 Agent 的命令里，`flowmap` 写成什么。不设时，PATH 里找得到就写 `flowmap`，找不到才写完整路径。设成 `flowmap` 或以 `/flowmap` 结尾的绝对路径时，`flowmap install` 装的 hook 也用它 |
| `FLOWMAP_FLOWS` | 另外还从哪些目录找流程，多个用冒号隔开 |
