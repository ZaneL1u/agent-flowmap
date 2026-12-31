---
name: logistics
description: 选物流模板
---

`./ops logistics <编号> template=cold|bulky|insured|bonded|normal`

只看在售的商品（抽检不合格的已经下架了，不算），从上往下先符合哪条就是哪条：

- `cold`：有要冷链的
- `bulky`：有单件超过 20 公斤的（正好 20 不算）
- `insured`：主营类目是珠宝，或者有单价超过 3000 元的
- `bonded`：overseas
- `normal`：其余
