---
name: notify
description: 通知商家入驻结果
---

`./ops notify <编号> channel=sms|email|wecom to=… template=welcome|pending|reject lang=zh|en`

发出去收不回来，登记之前想清楚。

- channel：商家说了用哪种就用哪种，没说用 `sms`。overseas 一律 `email`。
- to：email 填邮箱，sms 和 wecom 填手机号。联系人换过的，用新联系人的。
- template：证照 fail 用 `reject`；收款账户 match=no 或证照 expiring 用 `pending`；其余 `welcome`。
- lang：overseas 用 `en`，其余 `zh`。
