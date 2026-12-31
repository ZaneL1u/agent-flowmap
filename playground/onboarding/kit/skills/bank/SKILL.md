---
name: bank
description: 核对收款账户的户名
---

`./ops bank <编号> match=yes|no`

- 户名和营业执照上的名称一致是 `yes`。空格、全角半角括号的差别不算不一致。
- 主体类型是 individual 的，户名写法人的名字也算 `yes`。别的类型写法人名字是 `no`。
- 少字、多字、写成分公司或关联公司，都是 `no`。
