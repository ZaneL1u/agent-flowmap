---
name: contract
description: 选合同模板和年限
---

`./ops contract <编号> template=X|F|S|N years=1|2|3`

模板，从上往下先符合哪条就是哪条：

- `X`：overseas
- `F`：flagship
- `S`：特殊类目
- `N`：其余

年限：商家想签几年就几年，最多 3 年；individual 最多 2 年。证照 expiring 的，或者风险 high 的，一律 1 年。
