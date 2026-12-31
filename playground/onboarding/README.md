# 三种长短对着跑：商家入驻

[写发布说明](../compare/README.md)是短活，[退款工单](../sop/README.md)是一批互不相干的活。这一组更像公司里的流程：办一家商家入驻要 16 步，用到 14 个技能，前面的结论后面要用，规则被几条后来的通知改过，办到一半商家还会来改口。

| 档 | 商家 | 步数 |
|---|---|---|
| 简单 | 1 家 | 16 |
| 中等 | 5 家 | 58～80 |
| 复杂 | 20 家 | 约 310 |

一步 = 按规则下一次判断并登记。登记完一步，系统才给下一步的材料，不能一次读完。

两边的规则、材料、登记工具和模型都一样，只差怎么编排：

| | |
|---|---|
| skill | 一个 Agent 照 [`kit/SKILL.md`](kit/SKILL.md) 做，要用的分技能自己去读。可以派子 Agent，派不派它自己定 |
| flow | [`flow.yaml`](flow.yaml)，规则和技能是同一份，每一步起一个新的子 Agent |

答案由 [`cases.ts`](cases.ts) 照规则算出来，打分不经过模型。要看什么、跑几次、什么算什么不算，跑之前写在 [`PLAN.md`](PLAN.md)，中途改过什么也记在里面。

这一组没有自己写 Agent，两边都在真实的 Agent 里跑：Codex 命令行，或者 Claude Code 的子 Agent。

## 跑起来

需要 Bun、Python 3 和 `flowmap`（`npm install -g @agent-flowmap/cli`）。在 `playground/` 里运行。

### 用 Codex

要先登录好 Codex 命令行，用量算在你的账号上：

```bash
bun onboarding/run.ts gpt-6-luna --sizes 1,5 --seeds 1
```

提示「需要更新的 Codex 版本」就升级它，旧版本用不了新模型。

| 参数 | |
|---|---|
| 第一个 | Codex 里的模型名 |
| `--sizes` | 一次几家：`1,5,20` |
| `--seeds` | 用哪几批商家，同一个种子每次造出来的都一样 |
| `--arms` | 只跑一边：`skill` 或 `flow` |
| `--effort` | 思考多少，默认 `medium` |
| `--jobs` | 同时跑几次，默认 3 |
| `--minutes` | 一次最多几分钟，默认 120 |

每次运行存一个 JSON，跑过的会跳过，断了再运行一遍就接着跑。

### 汇总

```bash
bun onboarding/report.ts
```

## 要留意的

- Codex 的命令只能写工作目录，读不受限制。Claude Code 的子 Agent 用的是你会话里的权限。
- 答案就在这个仓库里，Agent 要是去翻能翻到。我们跑完以后按关键词搜过会话记录里的命令，没有搜到。

## 我们跑出来的

Haiku 和 Luna，三档各 3 批，共 36 次：Haiku 两边都几乎全对，流程没有用处；Luna 照流程判错的少了将近一半，但有一次流程卡住没办完。详见[和普通技能比](../../docs/guide/compare.md#像公司流程那样的-办商家入驻)。
