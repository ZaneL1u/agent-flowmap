---
layout: home
title: 给 Agent 一张流程图
hero:
  name: Agent Flowmap
  text: 给 Agent 一张流程图，让它一步一步照着做完
  tagline: 流程写成一个 YAML 文件。引擎决定下一步走哪，Agent 一次只领一步，每一步都写清楚怎样才算做完、由谁来验。
  actions:
    - { theme: brand, text: 快速上手, link: /guide/quickstart }
    - { theme: alt, text: 它是怎么实现的, link: /implementation/overview }
---

<RunViewer page="/demo/run.html" label="一次真实运行的页面：修复环节的检查和独立评审都已通过，正停在人工验收">

一次真实的运行，用的是仓库里的 `examples/bugfix.yaml`。「修复」被打回过一次，现在停下来等人拍板。

</RunViewer>

## 三个关键时刻，引擎怎么说

<div class="moment">
<div>

### 说做完了，但没有证据

交卷时逐条核对：产物在不在、格式对不对、有没有改到不该改的文件、每条标准凭什么算达到。差什么，当场告诉它。

</div>

```text
REJECTED，流程没有前进。改好下面的问题后重新交卷：
- 要用 --accept 逐条交代验收标准，格式见任务书
- 缺少产物 cause：.bugfix/cause.json
```

</div>

<div class="moment">
<div>

### 交了卷，但环节的标准没达到

引擎自己跑命令来验。没过就回到该改的那一步，原因写进下一轮的任务书，不用人转述。

</div>

```text
## 这是返工（「修复环节 · 检查」没通过，第 1 次）

- 没达到：CHANGELOG.md 的「未发布」下面加了一行
  用户能看懂的变化：`git status --porcelain |
  grep -q CHANGELOG.md` 退出码 1
```

</div>

<div class="moment">
<div>

### 该你拍板了

流程停住，Agent 用自己的提问工具来问你，点一下就接着跑。你怎么说的，会记下来。

</div>

```text
[ve4t] 修复环节 · 人工验收
要你判断的：
- 改动可以合并
可以选：
- 批准：就这样，往下走
- 打回：退回去改，写清楚改什么
- 终止：整条流程到此为止
```

</div>

## 每条标准都写明谁来验

| `by` | 谁验 | 适合什么 |
|---|---|---|
| <span class="who check">check</span> | 引擎跑一条命令，退出码 0 才算 | 测试、构建、行数、格式 |
| <span class="who self">self</span> | 执行者逐条给证据 | 只有动手的人才说得清的事 |
| <span class="who review">review</span> | 另起一个没参与的 Agent 逐条核实 | 需要读懂、需要构造边界情况 |
| <span class="who human">human</span> | 你 | 能不能合并、能不能发出去 |

跑完有一张[验收单](/implementation/walkthrough#验收单)，列出每条标准谁验的、凭什么，也会数出有多少条只是执行者自己说的。

## 接着看

- 想先跑起来：[快速上手](/guide/quickstart)，十来行命令。
- 想知道 Agent 是怎么被带着走的：[一次运行的全过程](/implementation/walkthrough)，逐条命令看引擎做了什么。
- 流程越来越多，想管好：[流程库](/guide/library)。
- 想接进 Claude Code、Codex、Antigravity 或 Cursor：[接进你的 Agent](/guide/agents)，一条命令装好。
- 想用便宜的小模型来跑：[让能力弱的模型也走得稳](/implementation/agent-first)。
- 想知道为什么不直接写进提示词：[为什么这样设计](/implementation/decisions)。
- 想避开我们踩过的坑：[遇到的问题](/implementation/pitfalls)。
