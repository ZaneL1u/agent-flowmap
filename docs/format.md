# 流程格式 `flowmap/v1`

类型定义是 [`packages/kit/src/index.ts`](../packages/kit/src/index.ts)，以引擎的 `flowmap check` 为准：它会一次列出全部问题。写错的字段名会报错，不会被悄悄忽略。

## 顶层

| 字段 | 说明 |
|---|---|
| `format` `id` `name` `description` | `format` 固定为 `flowmap/v1` |
| `goal` | 这件事要达到什么。会出现在每个 Agent 的任务书里 |
| `accept` | 整条流程的验收标准，在最后一步之后验 |
| `inputs` | 输入的 JSON Schema，启动时校验 |
| `outputs` | 哪些产物算这条流程的结果 |
| `nodes` `edges` | 步骤和连线 |
| `rework` | 打回后重来的范围：`downstream`（缺省，目标之后的全部）或 `path`（只有目标到打回者之间的） |

## 步骤的共有字段

| 字段 | 说明 |
|---|---|
| `id` `name` `desc` | |
| `accept` | 验收标准，见下 |
| `outputs` | `[{name, path, required, schema, desc, allowOld}]`。文件必须是这一轮新写的，除非 `allowOld` |
| `join` | 多条入边时 `all`（缺省）还是 `any` |
| `forEach` | `{items: "产物#/指针" 或 "inputs#/指针", parallel}`，按清单逐项展开，每项一个任务，用 `{{item.字段}}` 取值 |
| `rejectTo` `maxReworks` | 没通过时能打回哪些步骤；这一步最多被打回几次，超过就问人 |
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
| `FLOWMAP_RESULT_FILE` | 可选：把结论写到这里，`{"outcome": "pass" / "rework" / "human", "summary", "route", "issues", "target"}` |
| `FLOWMAP_RUN` `FLOWMAP_TASK` `FLOWMAP_WORKSPACE` | |

**`http`**：`request`（`url` `method` `headers` `body`）、`expect`（缺省 2xx）、`secrets`、`once`。第一个 `outputs` 会存下响应。

**`agent`**：`prompt` 或 `promptFile`、`role` 或 `roleFile`、`reads`（只给它看哪些上游产物）、`writes`（只能改哪些路径）、`readOnly`、`tools`、`verdict`（把关：替别人验收，没过就打回 `rejectTo`）、`model`、`inline`、`maxSubmits`。

**`human`**：`ask`、`show`（给人看哪些产物）、`notify`（只通知，不等答复）。

**`stage`**：`goal`、`accept`，加上 `nodes` + `edges`，或者 `ref` 引用另一个文件、`with` 传输入。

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

```json
{ "from": "scan", "to": "ui", "when": { "artifact": "scan", "pointer": "/kind", "equals": "ui" } }
{ "from": "triage", "to": "fix", "when": { "route": ["bug"] } }
{ "from": "scan", "to": "other", "default": true }
```

不写 `edges` 时按 `nodes` 的顺序一步接一步；想让它们同时开始，明写 `"edges": []`。

## 模板

`prompt`、`ask`、`request`、`path`、`goal`、`accept` 的文字里可以用 `{{inputs.x}}`、`{{item.x}}`、`{{artifacts.名字}}`（上游产物的内容；是 JSON 时可以往里取：`{{artifacts.plan.title}}`）。脚本里请用环境变量，避免引号和注入问题。
