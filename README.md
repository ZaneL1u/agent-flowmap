<div align="center">

<img src="docs/public/logo.svg" width="72" alt="">

# Agent Flowmap

**给 Agent 一张流程图，让它一步一步照着做完，每一步都说清楚怎样才算做完。**

Give your AI agent a flowchart. It follows it step by step, with acceptance criteria at every step.

[文档](https://zanel1u.github.io/agent-flowmap/) · [快速上手](https://zanel1u.github.io/agent-flowmap/guide/quickstart) · [实现原理](https://zanel1u.github.io/agent-flowmap/implementation/overview) · [流程格式](https://zanel1u.github.io/agent-flowmap/reference/format)

[![许可证 MIT](https://img.shields.io/badge/license-MIT-1f8a4c)](LICENSE)
![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-8a4fc7)
![状态 0.1](https://img.shields.io/badge/status-0.1-c2570c)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/public/img/run-dark.webp">
  <img src="docs/public/img/run-light.webp" width="860" alt="一次真实运行的页面：修复环节的检查和独立评审都已通过，正停在人工验收">
</picture>

</div>

## 为什么

把一套流程写成一段长提示词交给 Agent，步骤一多就会漏、会跳、会自己说做完了。原因是流程由模型保管，它可以忘，也可以自己决定跳过。

Agent Flowmap 把流程写成一个 YAML 文件，交给一个普通程序保管：

- **引擎**（命令行程序 `flowmap`）决定走到哪，自己跑脚本和请求，核对每一步的结果。
- **Agent**（Claude Code、Codex、Antigravity、Cursor 等）一次只领一步，拿到的是这一步的任务书：做什么、做到什么程度算完。
- **你**在需要拍板的地方拍板，随时能看走到了哪。

```mermaid
flowchart LR
  next["flowmap next"] --> engine["引擎连续跑脚本和请求<br/>直到需要模型或人"]
  engine -->|现在做| agent["新的子 Agent<br/>读任务书，做，交卷"]
  engine -->|需要用户决定| you["你"]
  engine -->|走完了| done["验收单"]
  agent -->|不合格，当场告诉它差什么| agent
  agent -->|合格| next
  you --> next
```

## 特点

- **每条标准都写明谁来验。** 引擎跑命令、执行者举证、另起一个 Agent 独立评审，或者你。没达到就带着证据回到该改的那一步。
- **进度在磁盘上。** 会话压缩、关掉重开、进程被杀，再运行一次 `flowmap next` 就能接着走。
- **子 Agent 没交卷就想走，会被拦下。** 拦不住就重新派一个，并告诉它上一个卡在哪；连着几个都这样，就停下来问你。这一条要装 hook。
- **换个弱一点的模型，走法不变。** 每次输出的第一行是状态，最后一行是下一条命令，不靠模型记住流程。我们拿 Haiku 和 Codex 的小模型[实际跑过](docs/reference/verification.md#真实-agent-走完整流程)。
- **进度看得见。** 走过的、手里的、后面的，终端、对话、状态栏、网页里都是同一张图。
- **确定的事不经过模型。** 脚本、HTTP 请求、检查命令由引擎直接执行。
- **要你拍板时，Agent 直接问你。** 在 Claude Code 里弹它的选择题，在 Codex 里用它的提问方式，点一下就接着跑，不用敲命令。你的原话记在验收单里。
- **条件分支、汇合、并行、逐项展开、打回限次**都有，写在图里，开跑前一次检查完。
- **一个可执行文件**，约 5 MB，不用部署服务，运行时不依赖 Node 或 Python。

## 快速上手

需要 [Rust](https://rustup.rs/) 1.85 以上。

```bash
git clone https://github.com/ZaneL1u/agent-flowmap.git
cd agent-flowmap
cargo install --path crates/flowmap
```

到你的项目里，把它装进你的 Agent（两份技能说明和 hook，可以重复运行，不动你原有的配置）：

```bash
flowmap install
```

用 Codex 的话，还要信任这个项目，再在 `/hooks` 里信任刚装的几条。

**做一条流程**，直接对 Agent 说。它会读材料、拆步骤、写验收标准，再试跑一遍（[怎么做的](docs/guide/create.md)）：

```text
把 docs/release-sop.md 转成工作流
```

也可以自己写：`flowmap new weekly` 会生成一条能直接跑的模板。或者先把 [`examples/bugfix.yaml`](examples/bugfix.yaml) 放进 `flows/`。

**跑一条流程**，对 Agent 说要做的事，或者点名“按 bugfix 这个流程修一下……”。流程多了怎么管，见[流程库](docs/guide/library.md)。

想一直看着走到哪了，另开一个终端：

```bash
flowmap watch
```

```text
需求上线  ━━━━━─────────── 5/14  进行中 · 10 分

  ✓ 拉取最新代码
  ✓ 安装依赖
  ✓ 生成接口类型
  ✓ 整理需求清单
  ▶ 开发环节
  │  ✓ 拆任务
  │  ┌ ▶ 写代码  Agent 在做 · 10 分
  │  └ ▶ 写文档  Agent 在做 · 10 分
  │  · 检查
  │  · 独立评审
  · 打包
  · 上传到测试环境
  · 冒烟测试
  · 产品验收
  · 发布
```

不用 Agent 也能先跑一条纯脚本的流程，见[快速上手](https://zanel1u.github.io/agent-flowmap/guide/quickstart)。

## 流程长这样

```yaml
format: flowmap/v1
id: fix
name: 修缺陷
inputs:
  type: object
  required: [issue]
  properties:
    issue: {type: string}
nodes:
  - id: repair
    type: stage
    name: 修复环节
    goal: 缺陷修好，行为和描述一致
    accept:
      - {id: tests, text: 全部测试通过, run: make test} # 引擎跑命令来验
      - {id: edge, text: 刚好等于边界的输入也按描述的结果算} # 另起一个 Agent 来核实
      - {id: ok, text: 改动可以合并, by: human} # 停下来等你
    nodes:
      - id: fix
        type: agent
        prompt: '修复：{{inputs.issue}}'
        writes: [src/**, tests/**]
        accept: [新加的测试在修复前会失败，修复后通过]
```

| 节点 | 谁执行 |
|---|---|
| `script` | 引擎跑命令、Bash、Python、Node |
| `http` | 引擎发请求、webhook |
| `agent` | 一个新的子 Agent，或者当前会话自己（`inline`） |
| `human` | 你 |
| `stage` | 一个环节：里面是一张子图，可以引用另一个文件 |

JSON 也认，字段一样，用 `flowmap convert` 互转。流程很大时可以用 TypeScript 写，有补全和类型检查，见 [`examples/research.map.ts`](examples/research.map.ts)。

## 接进各家 Agent

| | 技能说明 | hook |
|---|---|---|
| Claude Code、Codex | 有 | 拦提前收工和没交卷就走、自动显示进度 |
| Antigravity、Cursor | 有 | 同上，但进度要用 `flowmap watch` 看 |
| Kimi Code、OpenCode、Gemini CLI 等 | 有 | 不装 |

**不装 hook 也能触发、也能走完**，装了更稳。默认装进当前项目，可以提交给团队；`--global` 装给自己的所有项目。两者怎么选、还想更稳怎么办，见[接进你的 Agent](docs/guide/agents.md)。

## 常用命令

| 命令 | 做什么 |
|---|---|
| `install` / `doctor` / `uninstall` | 装进 Agent；看装好没有；去掉 |
| `watch` / `status` / `view` | 终端里一直看进度；看一眼；浏览器里实时看 |
| `list` / `new` | 有哪些流程、什么时候用；建一条新的 |
| `check` / `render` / `convert` | 检查流程，一次报出全部问题，`--strict` 连写得含糊的也算不通过；画成图；YAML 和 JSON 互转 |
| `report` | 验收单：每条标准谁验的、凭什么 |
| `stop` / `resume` / `retry` | 停、续、从某一步重来 |
| `start` / `next` / `submit` / `decide` | 给 Agent 用的：开始；现在该做什么；交卷；记下你的决定 |

## 文档

| 想知道 | 看这里 |
|---|---|
| 它是怎么带着 Agent 跑起来的 | [一次运行的全过程](docs/implementation/walkthrough.md) |
| 代码怎么组织、状态机怎么转 | [整体是怎么实现的](docs/implementation/overview.md) |
| 怎么让便宜的小模型也不走偏、从 GSD 学了什么 | [让能力弱的模型也走得稳](docs/implementation/agent-first.md) |
| 为什么不直接写进提示词、为什么不用现成框架 | [为什么这样设计](docs/implementation/decisions.md) |
| 踩过哪些坑 | [遇到的问题](docs/implementation/pitfalls.md) |
| 怎么写出能核对的标准 | [写好验收标准](docs/guide/acceptance.md) |
| 流程多了怎么放、怎么保证质量 | [流程库](docs/guide/library.md) |

## 现在的状态

0.1 版，能用，还没有发布到包仓库。

- macOS 和 Linux 上通过全部测试，不支持 Windows。
- 命令行输出目前只有中文。
- hook 在 Codex 和 Antigravity 里实际跑通过。**还没实际验证**：Claude Code 里的 hook、Cursor、Kimi。

做过的验证、数字的出处和没验证的部分，都在[验证记录](docs/reference/verification.md)里。

## 边界

- **防走偏，不防蓄意作弊。** Agent 和引擎在同一台机器、同一个用户下，挡得住遗漏和自作主张，挡不住存心绕过。
- 执行者自己举证的标准，只能保证它逐条看过、给了说法，不能保证说法是真的。重要的标准用命令、评审或人来验。
- 一次运行只在一台机器上。

## 参与贡献

欢迎提 issue 和 PR，开始之前请看[贡献指南](CONTRIBUTING.md)。

## 许可证

[MIT](LICENSE)
