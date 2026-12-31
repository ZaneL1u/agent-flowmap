# 接进你的 Agent

引擎不挑 Agent。只要它能运行命令行、能读文件，就能照着走。

## 装上

在你的项目里运行：

```bash
flowmap install
```

它会给这台机器上有的 Agent 装两样东西：**技能说明**和 **hook**（由宿主来拦、来转交）。技能说明有两份：`run-flowmap-workflow` 教它反复运行 `flowmap next` 并照做，`create-flowmap-workflow` 教它[把一件事做成流程](/guide/create)。可以重复运行，不会覆盖你原有的配置；[升级](/guide/quickstart#安装)以后再运行一次，技能说明才会跟着更新。

| 想要的 | 命令 |
|---|---|
| 只装给某几家 | `flowmap install claude codex` |
| 所有项目都生效 | `flowmap install --global` |
| 只装技能说明 | `flowmap install --no-hooks` |
| 看装成什么样了 | `flowmap doctor` |
| 去掉 | `flowmap uninstall`，全局的加 `--global` |

然后对 Agent 说“按 `examples/bugfix.yaml` 这个流程修一下……”就行。流程放进 `flows/` 以后，说“跑修缺陷那条流程”它也[找得到](/guide/library)。

## 要不要装 hook

**不装也能用。** hook 不负责触发流程。触发靠的是技能说明，或者你直接说“用 flowmap 跑这个文件”；走到哪一步、收不收卷，由引擎判断，和 hook 无关。

装了会更稳，因为有几件事只有宿主做得到：

| | 不装 hook | 装了 hook |
|---|---|---|
| 触发、按顺序走、验收、打回 | 可以 | 可以 |
| 断了接着走 | 可以，说“继续”或运行 `flowmap next` | 可以，恢复或压缩会话后还会自动提醒 |
| 没走完就想收工 | 输出里写着不要停，靠它听话 | 宿主拦下来，告诉它下一条命令 |
| 子 Agent 没交卷就结束 | 主会话再运行 `next` 时，要自己判断它是不是还在 | 先拦住它，让它交卷；拦不住就重新派一个 |
| 要你拍板 | Agent 用自己的提问工具问你，问完接着跑 | 一样 |
| 看进度 | Agent 每一步的输出里有一行；自己开 `flowmap watch` | 每走一步，进度图自动显示在对话里 |

这样就有三档，越往下越不依赖模型自觉：

1. **只有技能说明。** 任何 Agent 都行。
2. **加上 hook。** 平时用这一档。
3. **[无人值守](#无人值守)。** 引擎自己起 Agent，每步一个新的，没有“主会话”这个角色，也就没有人会提前收工。

## 要你拍板时怎么问

流程走到要你决定的地方，带流程的 Agent 直接问你，再把你的回答记下来接着跑。你不用打开终端。

| | 用什么问 |
|---|---|
| Claude Code | `AskUserQuestion`，弹选择题 |
| Codex | `request_user_input`。目前缺省只在 Plan 模式里有，平时会直接在聊天里问；想平时也弹选择题，用 `codex --enable default_mode_request_user_input` 启动（官方还标着开发中） |
| Cursor、OpenCode、Gemini CLI、Antigravity | 各自的提问工具，叫法见输出 |
| 都没有 | 在聊天里写出来，你回一句话就行 |

Claude Code 和 Codex 以外的工具名来自公开资料，没有逐个实际跑过。名字不对也不要紧，Agent 会退回到在聊天里问。

## 装在工作区还是全局

| | 工作区（缺省） | 全局 `--global` |
|---|---|---|
| 写到哪 | 项目里的 `.claude/`、`.codex/`、`.cursor/`、`.agents/` | 你主目录下的同名目录；Antigravity 是 `~/.gemini/config/` |
| 谁能用 | 提交进仓库，整个团队都有 | 只有你，但每个项目都有 |
| 适合 | 流程文件也放在这个仓库里 | 自己到处用 |

**装一处就够。** 另一处已经装过时，`install` 会跳过并告诉你。真的装了两份也不会出错：同一件事 hook 只做一次。没有流程在跑的时候，hook 什么都不做；没装 `flowmap` 的同事打开项目，hook 会直接跳过，不会报错。

## 各家的情况

| | 技能说明 | hook | 要注意的 |
|---|---|---|---|
| Claude Code | `.claude/skills` | 全部 | 可以加 `--statusline`，在状态栏里一直显示进度 |
| Codex | `.agents/skills` | 全部 | **要先信任这个项目，再在 `/hooks` 里逐条信任**。没做的话 hook 不会运行，它也不会提示。升级后重新 `install`，如果 hook 有变化，要重新信任 |
| Antigravity | `.agents/skills` | 除了进度图 | 工作区的 hook 在 `.agents/hooks.json`，要先信任这个项目才会运行。进度用 `flowmap watch` 看 |
| Cursor | `.agents/skills` | 除了进度图、恢复会话后的提醒 | 没有只显示给用户看的出口，进度用 `flowmap watch` 看。它默认也会读 `.claude/settings.json` 里的 hook，两份都装不会出错 |
| Kimi Code、OpenCode、Gemini CLI 等 | `.agents/skills` | 不装 | 走第一档。hook 机制各不相同，还没有接 |

用 Claude Code 接 Kimi 这类模型时，技能说明和 hook 照样由 Claude Code 执行，装法不变。记得把子 Agent 用的模型也指过去，否则一派子 Agent 就会失败：设 `CLAUDE_CODE_SUBAGENT_MODEL`，再加上 `CLAUDE_CODE_SUBAGENT_MODEL_FORCE=1`，不然它只是缺省值，会被派活时指定的模型盖掉。

哪些实际跑过、哪些还没有，见[验证记录](/reference/verification#真实-agent-走完整流程)。

## hook 做了什么

| 时机 | 做什么 |
|---|---|
| 想结束这一轮 | 流程还没走完就拦下来，告诉它下一条命令。同一处进度最多拦 3 次；在等子 Agent 或等你时不拦 |
| 子 Agent 想结束 | 领的任务还没交卷就拦下来，最多两次。还是走了，就把任务放回去，下次 `next` 重新派，并告诉接手的人可能有半成品。连着三个都这样，停下来问你 |
| 要起子 Agent | 登记“有人接手了”，这样 `next` 知道该等，还是该提醒主会话去派 |
| 你发了一句话 | 是「批准 k7qm」这样带短码的，直接记下来，不用 Agent 转述 |
| 要运行命令、改文件 | 不让子 Agent 记录你的决定，也不让谁手改运行记录 |
| 命令运行完 | 进度有变化，就把进度图显示给你看 |
| 会话恢复或压缩之后 | 提醒还有一条流程没走完 |

只拦带着这条流程走的那个会话，你在别的窗口里聊别的不受影响。hook 自己出错时一律放行。

## 技能说明全文

执行用的这份不含任何具体流程，换流程不用改它：

<<< ../../crates/flowmap/src/text/SKILL.md{md}

想知道得更细，Agent 可以自己运行 `flowmap guide`，里面有原理、每种输出该怎么办和常见疑问。

## 无人值守

不在会话里、想让引擎自己起 Agent：

```bash
flowmap start <流程文件> -w <工作目录> --agent-cmd 'codex exec --sandbox workspace-write -'
```

各家可以这样写。Codex 的实际跑过，另外两条是照官方文档写的，还没有实际跑过：

| | `--agent-cmd` |
|---|---|
| Codex | `codex exec --sandbox workspace-write -` |
| Claude Code | `claude -p --permission-mode acceptEdits --allowedTools "Bash,Read,Edit,Write"` |
| Antigravity | `agy -p "$(cat)" --mode auto`，并在它的 `settings.json` 里允许 `command(flowmap)` |

权限给多大由你定。给得不够，它交不了卷，这一步会算失败，不会当成通过。

每个 `agent` 步骤，引擎都会起一次这条命令，约定如下：

- 任务书从标准输入给它。
- 环境变量里有 `FLOWMAP`（命令本身的路径）、`FLOWMAP_RUN`、`FLOWMAP_TASK`。
- 它要自己运行任务书末尾的交卷命令。进程结束了却没有交卷，算这一步失败。

人工步骤仍然会停下来等人，不会自动放行。某一步因为限流之类的原因失败了，用 `flowmap retry <运行> <步骤>` 从那一步接着走。
