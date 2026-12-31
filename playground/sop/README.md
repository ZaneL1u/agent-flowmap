# 长任务对着跑：一批退款工单

[写发布说明那组](../compare/README.md)太短，一个 Agent 一口气就能做完。这一组换成长的：10 到 100 张退款工单，每张有客户来信、订单、日志三份材料，规则有几十条，做完要独立复判、对比裁定、汇总，再等人批准打款。

三边的规则、材料、检查脚本和模型都一样，只差怎么编排：

| | |
|---|---|
| solo | 一个 Agent 照 [`SKILL.md`](SKILL.md) 从头做到尾 |
| sub | 同一份技能，可以派全新上下文的子 Agent，派不派它自己定 |
| flow | [`flow.yaml`](flow.yaml)，步骤和技能一样，由引擎派活 |

答案由 [`cases.ts`](cases.ts) 照 [`rules.md`](rules.md) 算出来，打分不经过模型。跑之前先把要看什么、跑几次、什么算什么不算写进了 [`PLAN.md`](PLAN.md)。

## 跑起来

需要 Bun、Python 3 和 `flowmap`（`npm install -g @agent-flowmap/cli`），key 写进 `playground/.env`。在 `playground/` 里运行：

```bash
bun sop/run.ts deepseek deepseek-flash --sizes 10 --seeds 1
```

```bash
bun sop/report.ts
```

第一条跑，第二条把 `results/` 汇总成表。macOS 上还可以运行 `python3 -I sop/reread.py`，数一数独立复判之前有没有真的重读材料。跑过的会跳过，断了再运行一遍就接着跑。要用自己的结果，两条都加上 `--out 目录`、`目录`。

| 参数 | |
|---|---|
| 前两个 | 哪一家、什么模型。`custom` 配合 `--base` 用任何 OpenAI 兼容接口 |
| `--sizes` | 一次几张，可以写几个：`10,40` |
| `--seeds` | 用哪几批工单，同一个种子每次造出来的都一样 |
| `--arms` | 只跑哪几边：`solo,flow` |
| `--jobs` | 同时跑几次，默认 3 |
| `--limit` | 同时最多几个请求，默认 24。你的接口并发低就调小，但那样耗时就不能比了 |
| `--budget` | 按高峰价估算，花到多少美元就停，默认 2。只认得 DeepSeek 的价格 |

安全上和另一组一样：key 只留在本机进程里，模型跑的命令看不到；命令在临时目录里跑，macOS 上写不到别处，Linux 上没有限制，最好放进容器。
