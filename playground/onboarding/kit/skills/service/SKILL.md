---
name: service
description: 配客服，排入驻培训
---

## 客服

`./ops service <编号> seats=… hours=24h|9-22|9-18`

- seats：日均订单每 100 单配 1 个，不足 100 的按 100 算，最少 1 个，最多 10 个。flagship 最少 3 个。
- hours，从上往下先符合哪条就是哪条：flagship `24h`；风险 high 或特殊类目 `9-22`；商家自己要求延长的 `9-22`；其余 `9-18`。

## 培训

`./ops training <编号> date=YYYY-MM-DD course=basic|pro|global`

- 只在周二、周四开课。商家说了想从哪天开始，就排那天或那天之后最近的一个开课日；没说的从明天算起。
- course：overseas 上 `global`；做电商满 3 年的上 `pro`；其余 `basic`。
