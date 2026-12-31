---
name: category
description: 登记商家的主营类目，以及是不是特殊类目
---

`./ops category <编号> main=… special=yes|no`

- main 从 `food`（食品）`beauty`（美妆）`fashion`（服饰）`digital`（数码）`home`（家居）`baby`（母婴）`jewelry`（珠宝）里选。
- 不看申请里自己填的类目，看商品表：**在售**的商品里哪个类目的件数最多就是哪个。下架的不数。
- special：食品、母婴、珠宝是特殊类目。
