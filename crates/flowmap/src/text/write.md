# 流程怎么写

一个 YAML 文件就是一条流程，放在 `flows/`。写错的字段名 `flowmap check` 会报出来，并列出能写哪些。
YAML 里以 `*` `{` `[` `!` 开头，或者中间有 `: `、` #` 的字符串要加引号。

## 一个用到大多数写法的例子

```yaml
format: flowmap/v1
id: docs-i18n
name: 翻译文档
# 什么情况下用，走完得到什么。Agent 靠它挑流程
description: 有一批 Markdown 文档要翻成另一种语言时用。得到逐篇译文和一份术语表
goal: 读者不看原文也能照着文档操作

inputs:
  type: object
  required: [dir]
  properties:
    dir: {type: string, description: 原文所在的目录，相对工作目录}
    lang: {type: string, default: 英文, description: 翻成哪种语言}
outputs: [terms]

nodes:
  # 脚本：引擎自己跑。输入从环境变量拿，不要写成 {{inputs.x}}
  - id: scan
    type: script
    name: 列出原文
    run: python3 "$FLOWMAP_FLOW_DIR/docs-i18n/scan.py" "$FLOWMAP_INPUT_DIR" out/files.json
    outputs:
      - {name: files, path: out/files.json, desc: 要翻的文件，每项有 key 和 path}

  # 先定约定，再动手：只读，产物带 schema
  - id: glossary
    type: agent
    name: 定术语表
    readOnly: true
    prompt: |-
      通读 `out/files.json` 里列出的每一篇，定一份术语表，译文语言是{{inputs.lang}}。
      后面每一篇由不同的人同时翻，术语表就是他们之间的约定。
    outputs:
      - name: terms
        path: out/terms.json
        desc: 术语表
        schema:
          type: array
          minItems: 1
          items:
            type: object
            required: [src, dst]
            properties:
              src: {type: string}
              dst: {type: string}
    accept:
      - 在两篇以上出现的专有名词都在表里

  # 环节：里面做完以后，按 引擎 → 评审 → 人 的顺序验收
  - id: work
    type: stage
    name: 翻译环节
    goal: 每一篇都翻完，前后说法一致
    accept:
      - {id: same, text: 术语表里的每个词，在所有译文里都用了表里的译法, fix: translate}
      - {id: ok, text: 译文可以发布, by: human, fix: translate}
    nodes:
      - id: translate
        type: agent
        name: 翻一篇
        # 清单里一项一个任务；item 的 key、id、name 会用来区分各项。
        # 这里一篇就很长，才一篇派一个 Agent。总共不长的，去掉 forEach，让一个 Agent 全翻完
        forEach: {items: 'files#', parallel: 3}
        reads: [files, terms]
        rejectTo: [glossary]
        prompt: |-
          把 `{{item.path}}` 翻成{{inputs.lang}}，写到 `out/{{item.key}}.md`。
          术语照 `out/terms.json`。代码块、命令、链接地址不翻。
        writes: ['out/{{item.key}}.md']
        outputs:
          - {name: page, path: 'out/{{item.key}}.md', desc: 译文}
        accept:
          - 原文的每个标题在译文里都有对应的标题

      # 检查脚本：不过就退回，写清楚是哪一篇、哪里不对
      - id: code
        type: script
        name: 核对代码块
        run: python3 "$FLOWMAP_FLOW_DIR/docs-i18n/check_code.py" out/files.json
        onFail: rework
        rejectTo: [translate]
```

## 每种步骤能写什么

共有：`id` `type` `name` `desc`（只给看图的人看）`outputs` `accept` `forEach` `rejectTo` `maxReworks` `gather`（没通过先记着，见下）`timeout`（秒）`retries` `join`（`all` / `any`）。

| type | 自己的字段 |
|---|---|
| `script` | `run`（一段 shell，或字符串数组）`shell`（bash / python / node）`env` `secrets`（环境变量名）`onFail`（fail / rework）`once`（不能重复执行的） |
| `http` | `request: {url, method, headers, body}` `expect` `secrets` `once` `onFail` |
| `agent` | `prompt` 或 `promptFile`、`role` 或 `roleFile`、`reads`（给它看哪些上游产物）`writes`（只能改哪些路径）`readOnly` `verdict`（把关：替别人验收）`model` `inline`（不另起子 Agent）`maxSubmits` |
| `human` | `ask` `show`（给人看哪些产物）`notify`（只通知，不等） |
| `stage` | `goal` `accept` `nodes` `edges`，或者 `ref: 另一个流程文件` 加 `with: {输入: 值}` |

`outputs` 每项：`name` `path` `desc` `schema` `required`（缺省 true）`allowOld`（允许是旧文件）。路径可以带通配符。

`accept` 每项写一句话，或 `{id, text, by, run, timeout, fix}`。`by`：`check`（写了 `run` 就是它）、`self`（步骤上一句话的缺省）、`review`（环节和整条流程上一句话的缺省）、`human`。`fix` 只用在环节和整条流程上，写该改的那一步。

`schema` 只支持：`type` `required` `properties` `items` `enum` `const` `minItems` `maxItems` `minLength` `maxLength` `pattern` `minimum` `maximum` `additionalProperties` `title` `description` `default` `examples`。

`forEach` 的 `items` 写「产物名#JSON 指针」，指到一个数组（数组就在最外层时写 `files#`），也可以是 `inputs#/pages`。每项是对象时要有不重复的 `key`、`id` 或 `name`；是一句文字时用 `{{item.value}}` 取。写在 `script` 上，一项跑一次脚本；写在 `agent` 上，一项派一个子 Agent，只有一项就能占满一个 Agent 时才这样写。

**有几项要问用户时，其余的不停。** 整批做的 Agent 交卷时用 `--aside` 写清哪几项拿不准；逐项派的，那一项用 `--outcome human` 问。后面写了 `forEach` 的步骤先做别的项，走到整批一起做的步骤之前，引擎把问题一次问完，答复后只补做这几项，做过的（包括 `once`）不重做。靠 `key` 对上是哪一项，所以前后清单的 `key` 要一致；对不上的，整步都等。

后面连着几项检查、都退回同一步时，给每项写 `gather: true`：没通过的先记着，把其余几项也查完，问题合在一起退回一次。不写的话，第一项没通过就立刻退回，后面几项的问题要等下一轮才看得到，返工次数也跟着用掉。有问题记着的时候，没写 `gather` 的步骤不会往下跑，所以提交、发布这类步骤不要写。前一项没通过、后一项就没法查的（编译不过就没法跑测试），前一项不要写。

## 连线

不写 `edges` 就按顺序一步接一步。要分叉、并行时写：

```yaml
edges:
  - a -> b
  - {from: b, to: c, when: {artifact: scan, pointer: /kind, equals: ui}}
  - {from: b, to: d, when: {route: [bug]}}
  - {from: b, to: e, default: true}
```

`when` 要么看某个产物里的值，要么看这一步自己选的路线（脚本写 `route`，Agent 交卷时带 `--route`）。

## 脚本怎么交结论

退出码 0 是通过，别的是没通过（`onFail` 决定失败还是退回，输出的末尾会交给做的人看）。要说得更细，就把 JSON 写到 `$FLOWMAP_RESULT_FILE`：

```json
{
  "outcome": "rework",
  "summary": "2 篇的代码块和原文不一致",
  "issues": [{ "title": "install.md 第 3 个代码块", "detail": "原文 npm install，译文 npm 安装", "item": "install" }]
}
```

- `outcome`：`pass`、`rework`、`human`（停下问用户，问题写在 `summary`）、`fail`。
- `issues[].item`：退回到用了 `forEach` 的步骤时，写清是哪一项，只重做那几项。
- `route`：走哪条分支。`target`：退回哪一步，要在 `rejectTo` 里。
- `warnings`：通过了，但有几件事要让用户知道，写成字符串数组，例如 `["端到端测试没跑：缺浏览器"]`。下一次问用户时和流程走完时都会列出来。没做成的检查不要只写进日志。
- 问过用户以后，这个脚本会重跑，答复在 `$FLOWMAP_ANSWER`；问过几次就按先后用空行隔开。

脚本拿得到的环境变量：`FLOWMAP_FLOW_DIR`（流程文件所在目录）、`FLOWMAP_INPUT_<大写名字>`、`FLOWMAP_INPUTS`（全部输入的 JSON 文件）、`FLOWMAP_ARTIFACTS`（JSON 文件：产物名 → 存档路径）、`FLOWMAP_ITEM` `FLOWMAP_ITEM_KEY`（`forEach` 的这一项）、`FLOWMAP_WORKSPACE`、`FLOWMAP_RESULT_FILE`。`accept` 里的 `run` 也能用，另有 `FLOWMAP_ASIDE`：先放一边的几项，一行一个，检查时可以放过它们。

脚本和 `accept` 里的 `run` 都在工作目录（`-w`）里执行。退回后脚本会重跑，所以同样的输入跑两次，结果要一样：先去掉上次写的再写，不要越加越多。

## 人的决定怎么用

`human` 步骤只有两种结果：批准，往下走；打回，带着人写的原因退回 `rejectTo`。批准时说的话会写进后面 Agent 步骤的任务书；脚本步骤读不到，要给脚本用的值照下面第三条做。

- 用户不用打开终端：带流程的 Agent 会用自己的提问工具来问，`ask` 和 `show` 的文件就是它提问的依据。`ask` 里写清楚要定哪几件事，`show` 的文件里每件事写上选项，推荐的标出来。
- 要人从几个选项里挑：前一步先给出推荐，写成一份文件用 `show` 给人看。批准就是按推荐做，要改就打回并写清楚。
- 要人给一个值或逐项表态：用脚本来问。没有 `$FLOWMAP_ANSWER` 时写 `"outcome": "human"`，把问题和回答的格式写在 `summary` 里；有了就解析它，写成产物。看不懂就再问一次。

## 文字里能填什么

`prompt` `ask` `goal` `path` `accept` `writes` 里可以写 `{{inputs.x}}`、`{{item.x}}`、`{{artifacts.名字}}`（上游产物的内容，是 JSON 时可以 `{{artifacts.plan.title}}`）。
脚本的 `run` 里不要用，用上面的环境变量。
