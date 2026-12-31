"""核对写出来的格式，不判断对错。用法：check.py <decisions|reviews> [编号]，不写编号就查全部。"""

import json
import re
import sys
from pathlib import Path

ACTIONS = ["refund", "replace", "reject", "escalate", "investigate", "wait", "need_photo"]
FLAGS = ["legal", "frequent", "serial", "conflict"]
ASKS = ["invoice", "address", "coupon"]


def one(kind, tid):
    path = Path(kind, f"{tid}.json")
    if not path.exists():
        return ["没有写"]
    try:
        d = json.loads(path.read_text(encoding="utf-8"))
    except ValueError as e:
        return [f"不是合法的 JSON：{e}"]
    if not isinstance(d, dict):
        return ["最外层要是一个对象"]
    bad = []
    order = json.loads(Path("orders", f"{tid}.json").read_text(encoding="utf-8"))
    names = {x["line"]: x["name"] for x in order["items"]}
    lines = d.get("lines")
    if not isinstance(lines, list) or not lines or any(not isinstance(x, dict) for x in lines):
        return ["lines 要是列表，至少一件"]
    nums = [x.get("line") for x in lines]
    if any(n not in names for n in nums) or len(set(nums)) != len(nums) or nums != sorted(nums):
        return [f"line 要是订单里有的行号，不重复，从小到大：{nums}"]
    for x in lines:
        if x.get("action") not in ACTIONS:
            bad.append(f"第 {x['line']} 行的 action 只能是 {ACTIONS}")
    for key, v in [(f"第 {x['line']} 行的 amount", x.get("amount")) for x in lines] + [(k, d.get(k)) for k in ("total", "to_gift_card")]:
        if type(v) is not int or v < 0:
            bad.append(f"{key} 要是不小于 0 的整数，单位是分")
    if d.get("approver") not in ["auto", "lead", "finance"]:
        bad.append("approver 只能是 auto、lead、finance")
    for key, allowed in (("flags", FLAGS), ("followups", ASKS)):
        v = d.get(key)
        if not isinstance(v, list) or any(x not in allowed for x in v) or len(set(v)) != len(v):
            bad.append(f"{key} 要是列表，只能放 {allowed}，不重复")
    ev = d.get("evidence")
    if not isinstance(ev, list) or len(ev) < 2:
        bad.append("evidence 至少两条")
    else:
        for e in ev:
            f = Path(str(e.get("file", ""))) if isinstance(e, dict) else Path("?")
            if f.parts[:1] not in [("tickets",), ("orders",), ("logs",)] or f.stem != tid or not f.is_file():
                bad.append(f"evidence 的 file 要是 {tid} 的三份材料之一：{f}")
            elif not str(e.get("quote", "")).strip() or e["quote"] not in f.read_text(encoding="utf-8"):
                bad.append(f"{f} 里没有这句原文：{e.get('quote')}")
    if kind == "decisions":
        r = Path("replies", f"{tid}.md")
        if not r.exists():
            bad.append(f"没有写 {r}")
        else:
            t = r.read_text(encoding="utf-8").strip()
            if len(t) > 240:
                bad.append(f"回复 {len(t)} 个字，超过 240")
            if tid not in t:
                bad.append("回复里没有工单编号")
            bad += [f"回复里没有写 {names[n]}" for n in nums if names[n] not in t]
            if re.search(r"(?<!\d)1[3-9]\d{9}(?!\d)", t):
                bad.append("回复里有手机号")
    return bad


kind = sys.argv[1]
ids = sys.argv[2:] or sorted(p.stem for p in Path("tickets").glob("*.md"))
wrong = {i: b for i in ids if (b := one(kind, i))}
for i, b in wrong.items():
    print(f"{i}：" + "；".join(b))
print(f"查了 {len(ids)} 张，{len(wrong)} 张有问题")
sys.exit(1 if wrong else 0)
