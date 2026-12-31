---
name: shop
description: 定店名和店铺等级
---

`./ops shop <编号> name=… level=S|A|B|C`

店名是「品牌 + 类目 + 后缀」连着写，中间没有空格：

- 类目用中文：食品、美妆、服饰、数码、家居、母婴、珠宝（主营类目，不是商家自己填的）
- 后缀：flagship 官方旗舰店，company 专营店，individual 小店，overseas 海外店

等级看月流水（换算办法见 pricing 技能）：200 万及以上 S，50 万及以上 A，10 万及以上 B，不到 10 万 C。风险 high 的降一级，C 不再降。
