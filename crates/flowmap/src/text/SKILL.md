---
name: run-flowmap-workflow
description: 按流程图一步一步执行多步工作（SOP）。用户说「按流程跑」「跑这个 SOP」「有哪些流程」「继续那个流程」，提到 flowmap，或给出一个写着 format: flowmap/v1 的 YAML / JSON 文件时使用。
allowed-tools: Bash(flowmap next *) Bash(flowmap list) Bash(flowmap schema *) Bash(flowmap status *) Bash(flowmap report *) Bash(flowmap decide *) Bash(flowmap guide)
---

# 按图执行

**你手里是一份任务书（`tasks/…/brief.md`）？** 那你是被派来做一个任务的：照任务书做完并交卷就停下，不要看下面的内容，不要运行 `flowmap next`。

你只需要重复一件事：运行 `flowmap next`，照输出做，再运行 `flowmap next`，直到状态是 DONE。

流程有多少步、下一步是什么、算不算做完，都由引擎判断并存在磁盘上。你不用读流程文件，不用规划，也不用记进度。

## 开始

1. `flowmap list` 看有哪些流程、各要什么输入，按说明挑对得上的那一条。用户给了文件就直接用文件。拿不准是哪条，或者没有合适的，就问用户，不要凑合。用户想新建或改一条流程，用 create-flowmap-workflow 技能。
2. 必填的输入用户没说就问，不要编。
3. `flowmap start <名字或文件> -i 键=值 -w <工作目录>`

终端说找不到 `flowmap` 时，告诉用户运行 `npm install -g @agent-flowmap/cli` 装一下（不需要 Rust），然后停下。不要自己读流程文件照着做：那样没有验收，也没有记录。

用户说「继续」、会话被压缩过、或者你不确定做到哪了：直接运行 `flowmap next`，它随时可以重复运行。

## 照输出做

第一行是状态，最后一段「然后」是你的下一个动作，里面的命令原样复制。

| 状态 | 你要做的 |
|---|---|
| `DO` | 做「现在做」里写的事。写着起新的子 Agent，就用给出的提示词起，一个字都不加；写着由你自己，就自己读任务书做完并交卷 |
| `ASK` | 用你的提问工具直接问用户，得到回答后用输出里的 `flowmap decide` 记下来，再往下走。没有提问工具就在聊天里问。不要让用户去运行命令，也不要替用户选 |
| `WORKING` | 引擎或子 Agent 还在做，照「然后」里写的等。不要把同一个任务再派一遍 |
| `DONE` | 告诉用户结果，结束 |
| `FAILED` | 把原因告诉用户，不要自己绕过去 |
| `STOPPED` | 告诉用户已停止 |

只有 `DONE`、`FAILED`、`STOPPED`，或者在聊天里问了用户、正等回复时，才能结束这一轮。

## 不要做

- 不要替子 Agent 做它的步骤，也不要替它交卷。
- 不要改 `.flowmap/runs` 里的文件。
- 不要编证据。做不到就按任务书里写的方式问用户。

其余的问题运行 `flowmap guide`。
