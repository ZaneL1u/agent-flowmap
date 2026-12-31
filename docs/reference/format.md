# 流程格式 `flowmap/v1`

流程写成 YAML（推荐）或 JSON，两种写法字段完全一样，按文件后缀认。类型定义是 [`packages/kit/src/index.ts`](https://github.com/ZaneL1u/agent-flowmap/blob/main/packages/kit/src/index.ts)，以引擎的 `flowmap check` 为准：它会一次列出全部问题。写错的字段名会报错，并列出这里可以写哪些。

完整例子：[`bugfix.yaml`](https://github.com/ZaneL1u/agent-flowmap/blob/main/examples/bugfix.yaml)（写代码，<a href="../demo/bugfix.html" target="_blank" rel="noreferrer">看图</a>），[`research.map.ts`](https://github.com/ZaneL1u/agent-flowmap/blob/main/examples/research.map.ts)（不写代码，<a href="../demo/research.html" target="_blank" rel="noreferrer">看图</a>）。

## 用哪种写

| | 适合 | 原因 |
|---|---|---|
| **YAML** | 人写、Agent 写 | 任务说明多半有好几行，YAML 直接换行写，不用转义；能写注释；同一条流程短不少 |
| **JSON** | 程序生成、程序之间传 | 每种语言都能读写，没有缩进问题 |
| **TypeScript** | 流程很大，或者有很多重复 | [有补全和类型检查](#用-typescript-写)，产出 JSON |

没有支持 TOML：它适合平铺的配置，流程是“环节里有步骤、步骤里有标准”的多层列表，写成 TOML 每一层都要重复一长串前缀。

YAML 里的字符串有几处容易写错，拿不准就加引号：以 `*`、`&`、`!`、`{`、`[` 开头的，以及中间有 `: ` 或 ` #` 的。重复的键会报错，不会悄悄用后一个。

两种之间可以互转：

```bash
flowmap convert 流程.json 流程.yaml
```

## 顶层

| 字段 | 说明 |
|---|---|
| `format` `id` `name` `description` | `format` 固定为 `flowmap/v1`。`id` 不写时用文件名。`description` 写什么时候用这条流程、走完得到什么，[Agent 靠它挑流程](/guide/library) |
| `goal` | 这件事要达到什么。会出现在每个 Agent 的任务书里 |
| `accept` | 整条流程的验收标准，在最后一步之后验 |
| `inputs` | 输入的 JSON Schema，启动时校验。每个输入写上 `description`：Agent 照它问用户，也会写进任务书 |
| `outputs` | 哪些产物算这条流程的结果 |
| `nodes` `edges` | 步骤和连线 |
| `rework` | 打回后重来的范围：`downstream`（缺省，目标之后的全部）或 `path`（只有目标到打回者之间的） |

## 步骤的共有字段

| 字段 | 说明 |
|---|---|
| `id` `name` `desc` | `desc` 只给看图的人看，不进任务书 |
| `accept` | 验收标准，见下 |
| `outputs` | `[{name, path, required, schema, desc, allowOld}]`。文件必须是这一轮新写的，除非 `allowOld`；通配出一批的，打回后改过一个就行。`desc` 会出现在下游的任务书里 |
| `join` | 多条入边时 `all`（缺省）还是 `any` |
| `forEach` | `{items: "产物#/指针" 或 "inputs#/指针", parallel}`，按清单逐项展开，每项一个任务，用 `{{item.字段}}` 取值。写在脚本上最划算；写在 `agent` 上是[一项派一个子 Agent](/implementation/decisions#一批同类的活-默认不拆)，多数时候不值得 |
| `rejectTo` `maxReworks` | 能退回哪些上游步骤，本环节里没有就往外层找；这一步最多被打回几次，超过就问人 |
| `gather` | 要和 `rejectTo` 一起写。没通过时先记着，等后面同样写了 `gather` 的检查都查完，问题合成一次打回。没写的步骤要等问题解决了才会跑 |
| `timeout` `retries` | 秒；自动重试次数 |

## 各类步骤

**`script`**：`run`（字符串走 shell，数组直接执行）、`shell`（`bash` / `python` / `node`）、`env`、`secrets`（只写环境变量名）、`onFail`（`fail` 或 `rework`）、`once`（不能重复执行的，中断后问人）。

脚本拿到的环境变量：

| 变量 | 内容 |
|---|---|
| `FLOWMAP_INPUTS` | 输入 JSON 文件的路径 |
| `FLOWMAP_ARTIFACTS` | JSON 文件的路径，产物名 → 存档路径 |
| `FLOWMAP_INPUT_<名字>` | 单个输入 |
| `FLOWMAP_ITEM` `FLOWMAP_ITEM_KEY` | 逐项展开时手里这一项 |
| `FLOWMAP_RESULT_FILE` | 可选：把结论写到这里，`{"outcome": "pass" / "rework" / "human", "summary", "route", "issues", "target", "warnings"}`。`warnings` 是通过了但要让用户知道的事；写 `human` 会停下来把 `summary` 问用户，答复后重跑这个脚本 |
| `FLOWMAP_FLOW_DIR` | 流程文件所在的目录。流程带着自己的脚本时用它来找：`bash "$FLOWMAP_FLOW_DIR/steps/打分.sh"`。验收标准的 `run` 里也能用 |
| `FLOWMAP_ANSWER` | 这个脚本停下来问过用户时，用户的答复。问过几次，按先后用空行隔开 |
| `FLOWMAP_RUN` `FLOWMAP_TASK` `FLOWMAP_WORKSPACE` | |

**`http`**：`request`（`url` `method` `headers` `body`）、`expect`（缺省 2xx）、`secrets`、`once`。第一个 `outputs` 会存下响应。

**`agent`**：`prompt` 或 `promptFile`、`role` 或 `roleFile`、`reads`（只给它看哪些上游产物）、`writes`（只能改哪些路径）、`readOnly`、`tools`、`verdict`（把关：替别人验收，没过就打回 `rejectTo`）、`model`、`inline`、`maxSubmits`。

不把关的步骤也可以写 `rejectTo`：动手后发现那一步给的结论不成立，执行者能带着证据退回去，不用将就着做，也不用打扰你。

**`human`**：`ask`、`show`（给人看哪些产物，不写时列出上一步的产物）、`notify`（只通知，不等答复）。

**`stage`**：`goal`、`accept`，加上 `nodes` + `edges`，或者 `ref` 引用另一个文件、`with` 传输入。

## 几项有疑问时

一批里只有几项拿不准，不用整批停下来等人：

- 整批做的 Agent 步骤，交卷时加 `--aside '[{"item": "哪一项", "question": "要用户定什么"}]'`。写法在任务书里。
- 逐项派的 Agent 步骤，那一项用 `--outcome human` 问，后面有逐项的步骤时效果一样。

后面写了 `forEach` 的步骤先做其余的项。走到要整批一起做的步骤之前，引擎把问题一次问完。答复之后只补做这几项，做过的不重做，写了 `once` 的也不会重复。选「批准」就是照现在做的往下走。

靠 `key` 认是哪一项，前后清单的 `key` 要一致；对不上的那一步整步等着。检查命令能从 `FLOWMAP_ASIDE` 读到放着的是哪几项，一行一个。

## 验收标准

一句话，或者 `{id, text, by, run, timeout, fix}`。

| 写在哪 | 一句话缺省由谁验 | 什么时候验 |
|---|---|---|
| Agent 步骤 | 执行者举证 | 交卷时 |
| `verdict` 步骤 | 这一步本身就是评审 | 交卷时 |
| 环节、整条流程 | 独立评审 | 里面的步骤都做完以后，顺序是引擎 → 评审 → 人 |

环节的标准会变成图上看得见的步骤：`环节/$check`、`环节/$review`、`环节/$human`；步骤上的 `review` / `human` 标准变成 `步骤~review`、`步骤~human`。

`fix` 指明没达到时回到环节里的哪一步。里面只有一个会改东西的 Agent 步骤时可以省略；有好几个又没写，`check` 会列出候选让你选。

## 连线

`"a -> b"`，或者 `{from, to, when, default, label}`：

```yaml
edges:
  - {from: scan, to: ui, when: {artifact: scan, pointer: /kind, equals: ui}}
  - {from: triage, to: fix, when: {route: [bug]}}
  - {from: scan, to: other, default: true}
```

不写 `edges` 时按 `nodes` 的顺序一步接一步；想让它们同时开始，明写 `edges: []`。

## 模板

`prompt`、`ask`、`request`、`path`、`goal`、`accept` 的文字里可以用 `{{inputs.x}}`、`{{item.x}}`、`{{artifacts.名字}}`（上游产物的内容；是 JSON 时可以往里取：`{{artifacts.plan.title}}`）。脚本里请用环境变量，避免引号和注入问题。

## 输入和产物的 schema

支持 JSON Schema 的一个子集：`type`、`required`、`properties`、`items`、`enum`、`const`、`minItems`、`maxItems`、`minLength`、`maxLength`、`pattern`、`minimum`、`maximum`、`additionalProperties`，以及只作说明的 `title`、`description`、`default`、`examples`。用了别的关键字，`check` 会报错。

输入的 `default` 会在启动时填上。

## 用 TypeScript 写

有补全和类型检查，产出的还是普通 JSON。这个包还没有发布到 npm，要先克隆仓库、运行 `bun install`：

```bash
bun packages/kit/src/cli.ts build examples/research.map.ts
```

<<< ../../examples/research.map.ts
