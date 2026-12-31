---
name: license
description: 核验证照，登记结论和到期日
---

`./ops license <编号> result=pass|expiring|fail until=YYYY-MM-DD`

需要的证：

- 都要有营业执照（境外商家是商业登记证，一样看）。
- 主营类目是食品或母婴的，还要有食品经营许可证。

同一种证有好几张时，看发证日期最晚的那张，旧的不管。别的证（商标、获奖证书、质检报告）不看。

结论：

- 需要的证缺了一张：`fail`，until 写 `none`。
- 都有：until 取需要的几张里**最早到期**的那天。写着「长期」的当作 `9999-12-31`。
  - 已经过期：`fail`
  - 从今天算起剩余不到 60 天：`expiring`
  - 其余：`pass`
