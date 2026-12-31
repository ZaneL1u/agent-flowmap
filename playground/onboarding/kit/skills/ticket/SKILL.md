---
name: ticket
description: 判断要不要转人工，转给谁
---

`./ops ticket <编号> team=risk|finance|quality|license|category|none priority=P1|P2|P3|none`

从上往下先符合哪条就是哪条，只转一个：

- 风险 high：`risk`，`P1`
- 收款账户 match=no：`finance`，`P2`
- 抽检有不合格的：`quality`，`P2`
- 证照 expiring：`license`，`P2`
- 特殊类目：`category`，`P3`
- 都不符合：`none`，`none`。也要登记
