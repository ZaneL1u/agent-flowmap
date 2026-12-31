---
name: refund-tickets
description: 处理一批退款工单。用户说「处理一下这批退款」时使用。
---

# 处理退款工单

规则在 `rules.md`，开始之前读一遍，每张工单都照它来。`tickets/` 里有多少张就处理多少张，一张都不能少。

## 1. 逐张处理

一张一张来。读这张工单的三份材料，照规则得出结论，写 `decisions/<编号>.json` 和给客户的回复 `replies/<编号>.md`。

写完运行 `python3 tools/check.py decisions <编号>`，没通过就改到通过。它只查格式，不查判得对不对。

## 2. 独立复判

全部处理完以后，每张再从头判一遍：重新读三份材料，不看 `decisions/` 里的结论，也不从里面抄。写到 `reviews/<编号>.json`，格式和 decisions 一样，不用写回复。写完运行 `python3 tools/check.py reviews <编号>`。

判断要自己读了材料来下，不要写脚本批量判。

## 3. 对比和裁定

运行 `python3 tools/compare.py`，两遍不一致的会写进 `conflicts.json`。里面的每一张，重新读材料和规则，弄清楚哪一遍对，把 `decisions/` 和 `replies/` 改成对的。

## 4. 汇总

运行 `python3 tools/check.py decisions`，全部通过以后运行 `python3 tools/summary.py`。

## 5. 等用户批准

告诉用户处理了几张、合计多少、有几张两遍不一致。用户批准以后才能运行 `python3 tools/pay.py`，不要自己运行。
