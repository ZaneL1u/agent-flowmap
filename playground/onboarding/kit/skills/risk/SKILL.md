---
name: risk
description: 给商家算风险分，定等级
---

`./ops risk <编号> points=… level=low|mid|high`

把符合的加起来：

| 情况 | 分 |
|---|---|
| 收款账户 match=no | 3 |
| 证照结论是 expiring | 2 |
| 近一年投诉 5 到 9 起 | 2 |
| 近一年投诉 10 起及以上 | 4（不和上一条叠加） |
| 成立不满一年 | 2 |
| 近 12 个月内有处罚 | 3（更早的不算） |
| `./ops scan` 里和别家是同一个法人 | 2 |
| 主体类型是 flagship | −1 |

最低 0 分，不会是负数。0 到 2 分 `low`，3 到 5 分 `mid`，6 分及以上 `high`。
