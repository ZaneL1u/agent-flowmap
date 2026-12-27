# Agent Flowmap

**给 Agent 一张流程图，让它一步一步照着做完，每一步都说清楚怎样才算做完。**

*Give your AI agent a flowchart, and it follows it step by step, with acceptance criteria at every step.*

你有一套流程：查资料、写方案、评审、开发、测试、发通知。写成一段长提示词交给 Agent，步骤一多就会漏、会跳、会自己说做完了。Agent Flowmap 把流程写成一个 JSON（命令叫 `flowmap`）：

- **引擎**（一个命令行程序）决定走到哪，自己跑脚本和请求，核对结果。
- **Agent**（Claude Code 等）一次只领一步，拿到的是这一步的任务书：做什么、做到什么程度算完。
- **你**在需要拍板的地方拍板，随时能打开网页看走到了哪。

```
flowmap next ──► 引擎：连续跑脚本 / 请求，直到需要模型或人
                 │
   ┌─────────────┼──────────────────┐
   ▼             ▼                  ▼
 现在做         需要用户决定        完成 / 失败
   │
 新的子 Agent 读任务书 → 做 → 逐条给出验收证据 → 交卷
                                    │ 不合格：当场告诉它差什么
                                    ▼ 合格
                               flowmap next …
```

> 状态：0.1，能用，还没有发布。macOS / Linux。命令行输出目前只有中文。

## 用起来

```bash
cargo install --path crates/flowmap
```

```bash
flowmap check examples/bugfix.json
```

```bash
flowmap start examples/bugfix.json -w <工作目录> -i issue=… -i test='make test'
```

| 命令 | 做什么 |
|---|---|
| `check` / `schema` | 检查流程，一次报出全部问题；看它要什么输入 |
| `start` / `next` | 开始；现在该做什么（随便运行多少次，不会推进流程） |
| `submit` / `decide` | Agent 交卷；人做决定 |
| `status` / `view` / `render` | 终端看进度；浏览器实时看；导出网页或 mermaid |
| `report` | 验收单：每条标准谁验的、凭什么 |
| `stop` / `resume` / `retry` | 停、续、从某一步重来 |

在 Claude Code 里用：把 `skill/agent-flowmap/` 放进技能目录，它只教 Agent 反复运行 `flowmap next` 并照做，不含任何具体流程。`flowmap hooks` 会打印一段可选的 hook 配置：流程没走完时拦住收工，人的决定由宿主直接记录，Agent 不能替你批准。

不在会话里、想无人值守时：`flowmap start <图> --agent-cmd '<任意 Agent 命令行>'`。

## 验收标准

这是 Agent Flowmap 和一般流程引擎最不一样的地方。步骤、环节、整条流程都能写 `accept`，每条标准都要说清楚**谁来验**：

```json
{
  "id": "repair", "type": "stage", "name": "修复环节",
  "goal": "缺陷修好，行为和描述一致",
  "accept": [
    { "id": "tests", "text": "全部测试通过", "run": "make test" },
    { "id": "edge", "text": "刚好等于边界的输入也按描述的结果算" },
    { "id": "ok", "text": "改动可以合并", "by": "human" }
  ],
  "nodes": [
    { "id": "fix", "type": "agent", "prompt": "修复：{{inputs.issue}}", "writes": ["src/**", "tests/**"],
      "accept": ["新加的测试在修复前会失败，修复后通过"] }
  ]
}
```

| `by` | 谁验 | 不写时的缺省 |
|---|---|---|
| `check` | 引擎跑 `run`，退出码 0 才算 | 写了 `run` 就是它 |
| `self` | 执行者逐条给证据，说不出证据交不了卷 | 步骤上的一句话 |
| `review` | 另起一个没参与的 Agent 逐条核实 | 环节、整条流程上的一句话 |
| `human` | 你 | — |

- **开工前就看得到。** 任务书里除了自己的标准，还写着“做完后别人会按这些来验”，不用等被打回才知道。
- **没达到就带着证据回去。** 环节的标准没过，会回到里面该改的那一步（`fix` 可以指定），原因写进它下一轮的任务书。
- **Agent 步骤必须有标准**，否则 `check` 不通过。
- `check` 还会提醒两类写了等于没写的标准：含糊的词（“合理”“完善”），以及全靠执行者自己说的步骤。`--strict` 时当错误处理。

写标准时记住三件事：写结果，不写过程；写到换个人来验也是同一个结论；能用命令验的就写 `run`，而且命令要真的验了那句话——`text` 写“每种情况都有测试”，`run` 只是跑一遍测试，就漏掉了一半。

## 格式

完整例子：[`examples/bugfix.json`](examples/bugfix.json)（写代码），[`examples/research.map.ts`](examples/research.map.ts)（不写代码：拆问题、并行查证、写结论、发 webhook）。字段说明见 [`docs/format.md`](docs/format.md)。

| 节点 | 谁执行 |
|---|---|
| `script` | 引擎跑命令、Bash、Python、Node |
| `http` | 引擎发请求 / webhook |
| `agent` | 一个新的子 Agent（`inline` 时由当前会话自己做） |
| `human` | 你 |
| `stage` | 一个环节：里面是一张子图，可以写在原地，也可以引用另一个文件 |

连线可以带条件（按结论标签，或按产物里的某个字段），可以汇合、并行、按清单逐项展开、打回到前面某一步并限制次数。

用 TypeScript 写有补全和类型检查，产出的还是普通 JSON：

```bash
node packages/kit/src/cli.ts build examples/research.map.ts
```

脚本步骤用什么语言都行：输入、产物、结论都走环境变量和文件。TypeScript 有现成的 `@agent-flowmap/kit/step`；Python 读 `$FLOWMAP_INPUTS`、写 `$FLOWMAP_RESULT_FILE` 即可。

## 仓库里有什么

| 目录 | 语言 | 内容 |
|---|---|---|
| `crates/flowmap` | Rust | 引擎和命令行。单个可执行文件，约 5 MB，运行时不依赖 Node 或 Python |
| `packages/kit` | TypeScript | 流程的类型和编写工具、脚本步骤助手、从 Friday / LoopForge 导入 |
| `packages/viewer` | TypeScript | 可视化页面，构建成一个 HTML 嵌进命令行 |
| `skill/agent-flowmap` | — | 给 Agent 的说明，二十来行 |

```bash
cargo test && npm install && npm test
```

改了 `packages/viewer` 之后运行 `npm run build`，再重新编译 Rust。

## 边界

- **防走偏，不防蓄意作弊。** Agent 和引擎在同一台机器、同一个用户下，挡得住遗漏和自作主张，挡不住存心绕过。
- `self` 的标准只能保证它逐条看过、给了说法，不能保证说法是真的。重要的标准用 `check`、`review` 或 `human`。验收单会数出有多少条没人复核。
- 写入范围检查看不到 git 忽略的文件。
- 一次运行只在一台机器上。

做过哪些验证、还差什么，见 [`docs/verification.md`](docs/verification.md)。
