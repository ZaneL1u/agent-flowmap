---
name: archive
description: 归档，把这一家的结论汇总成一条
---

`./ops archive <编号> status=open|hold|rejected level=… deposit=… rate=… issues=…`

- status：证照 fail 是 `rejected`；风险 high 是 `hold`；其余 `open`。
- level、deposit、rate 照前面登记的抄，不要重新算。`./ops file <编号>` 能看到登记过什么。
- issues：下面这几件事占了几件：收款账户 match=no、证照 expiring、风险 high、和别家是同一个法人、抽检有不合格的。
- rejected 的：level=none deposit=0 rate=0 issues=0。
