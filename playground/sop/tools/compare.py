"""对比两遍的结论，不一致的写进 conflicts.json。"""

import json
from pathlib import Path

KEYS = ["lines", "total", "to_gift_card", "approver", "flags", "followups"]
out = []
for p in sorted(Path("tickets").glob("*.md")):
    a, b = (json.loads(Path(d, f"{p.stem}.json").read_text(encoding="utf-8")) for d in ("decisions", "reviews"))
    norm = lambda d, k: sorted(d[k]) if k in ("flags", "followups") else d[k]  # noqa: E731
    diff = {k: {"decisions": a[k], "reviews": b[k]} for k in KEYS if norm(a, k) != norm(b, k)}
    if diff:
        out.append({"id": p.stem, "diff": diff})
Path("conflicts.json").write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")
print(f"{len(out)} 张不一致" + ("：" + "、".join(x["id"] for x in out) if out else ""))
